//! Autopilot end to end on a fake Android phone: off by default, turned on by
//! the owner, a text answered through its notification and marked as Joy's, a
//! message asking for money left for the owner, a call declined and texted
//! back, a call Joy takes on the PC's phone line, and the PC not allowed to
//! switch it on.
use pine_hal::host::Platform;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What JoyCreate's phone line says: whether it can take calls, and the calls it has.
static LINE: Mutex<(bool, Vec<Value>)> = Mutex::new((false, Vec::new()));
static EXPECTED: Mutex<Vec<Value>> = Mutex::new(Vec::new());

/// Answers by what the message says, like the owner's AI following its rules.
fn fake_gateway() -> String {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        for mut s in l.incoming().flatten() {
            let mut r = BufReader::new(s.try_clone().unwrap());
            let (mut first, mut len) = (String::new(), 0usize);
            r.read_line(&mut first).unwrap();
            loop {
                let mut h = String::new();
                r.read_line(&mut h).unwrap();
                if let Some(v) = h.to_ascii_lowercase().strip_prefix("content-length:") { len = v.trim().parse().unwrap() }
                if h.trim().is_empty() { break }
            }
            let mut body = vec![0; len];
            r.read_exact(&mut body).unwrap();
            let body = String::from_utf8_lossy(&body);
            let out = if first.starts_with("GET /v1/models") { json!({ "data": [{ "id": "joy-ai" }] }) }
                else if first.starts_with("POST /v1/chat") {
                    let a = if body.contains("lend me") { r#"{"do":"ask","why":"about money"}"# } else { r#"{"do":"reply","text":"Terry is driving. I'll pass on your question about dinner."}"# };
                    json!({ "choices": [{ "message": { "content": a } }] })
                } else if first.starts_with("POST /v1/phone/autopilot") {
                    let b: Value = serde_json::from_str(&body).unwrap();
                    let line = LINE.lock().unwrap();
                    if b["do"] == "calls" { json!({ "calls": line.1 }) }
                    else if !line.0 { json!({ "ready": false, "why": "Telnyx isn't connected." }) }
                    else { if b["do"] == "expect" { EXPECTED.lock().unwrap().push(b) } json!({ "ready": true, "number": "+15055550100" }) }
                } else { json!({}) }.to_string();
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len());
        }
    });
    addr
}

#[derive(Default)]
struct FakePhone { log: Mutex<Vec<(String, Value)>>, shade: Mutex<Vec<Value>>, ringing: Mutex<bool> }

impl Platform for FakePhone {
    fn name(&self) -> &str { "android" }
    fn call(&self, method: &str, args: Value) -> pine_mobile::Result<Value> {
        if ["notifications.reply", "sms.send", "phone.hangup", "phone.dial", "autopilot.state"].contains(&method) { self.log.lock().unwrap().push((method.into(), args)) }
        Ok(match method {
            "notifications.list" => json!({ "enabled": true, "items": *self.shade.lock().unwrap() }),
            "phone.state" => json!({ "state": if *self.ringing.lock().unwrap() { "ringing" } else { "idle" } }),
            "phone.hangup" => { *self.ringing.lock().unwrap() = false; Value::Null }
            "network.info" => json!({ "operator": "T-Mobile", "registered": true, "roaming": false }),
            "power.battery" => json!({ "percent": 64, "charging": false }),
            _ => Value::Null,
        })
    }
}

#[test]
fn joy_answers_while_autopilot_is_on_and_only_then() {
    let dir = std::env::temp_dir().join(format!("pine-mobile-autopilot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::env::set_var("PINEOS_DATA", dir.join("data"));
    let phone = Arc::new(FakePhone::default());
    let rt = pine_mobile::start(Some(phone.clone()), Some(dir.clone()));
    let act = |a: Value| rt.ui_action(&a.to_string());
    let call = |svc: &str, m: &str, p: Value| serde_json::to_value(rt.call(svc, m, p)).unwrap()["result"].clone();
    let sent = |what: &str| phone.log.lock().unwrap().iter().filter(|(m, _)| m == what).map(|(_, a)| a.clone()).collect::<Vec<_>>();
    let note = |key: &str, from: &str, text: &str| json!({ "key": key, "app": "Messages", "package": "com.google.android.apps.messaging", "category": "msg",
        "title": from, "text": text, "reply": true, "time": pine_apps_now() - 9_000 });
    let wait = |what: &str, ok: &dyn Fn() -> bool| { let t = Instant::now(); while !ok() { assert!(t.elapsed() < Duration::from_secs(30), "waited too long: {what}"); std::thread::sleep(Duration::from_millis(200)) } };

    act(json!({ "type": "joy_connect", "url": fake_gateway(), "key": "jc_test", "model": "joy-ai" }));
    call("contacts", "add", json!({ "name": "Mom", "phone": "+1 602 555 0100" }));
    call("contacts", "add", json!({ "name": "Sam", "phone": "+1 602 555 0177" }));

    // Off: calls ring and nothing is answered.
    assert_eq!(call("autopilot", "status", json!({}))["on"], false);
    *phone.ringing.lock().unwrap() = true;
    assert_eq!(call("autopilot", "ring", json!({ "number": "+16025550100" }))["did"], "rang");
    phone.shade.lock().unwrap().push(note("old", "Mom", "Sent while it was off"));
    assert_eq!(call("autopilot", "due", json!({})), json!([]));
    assert!(phone.log.lock().unwrap().is_empty());

    // Asked for in words, it needs the owner's yes first.
    act(json!({ "type": "open_joy" }));
    let html = act(json!({ "type": "ask", "text": "autopilot on for 2 hours, I'm driving" }));
    assert!(html.contains("turn on autopilot for 2 hours") && html.contains("Yes, do it") || call("autopilot", "status", json!({}))["on"] == false);
    act(json!({ "type": "confirm", "yes": false }));
    assert_eq!(call("autopilot", "status", json!({}))["on"], false);

    // On, from Settings.
    act(json!({ "type": "autopilot_on", "until": "1 hour", "name": "Terry", "note": "driving" }));
    let st = call("autopilot", "status", json!({}));
    assert!(st["on"] == true && st["until_text"].as_str().unwrap().contains("at"), "{st}");
    assert_eq!(sent("autopilot.state")[0]["on"], true, "Android shows its notice");

    // Sam and Mom write just after: Mom is answered, Sam's request for money waits.
    std::thread::sleep(Duration::from_millis(50));
    { let mut s = phone.shade.lock().unwrap(); for (k, w, t) in [("m1", "Mom", "Dinner Sunday?"), ("m2", "Sam", "Can you lend me money?"), ("m3", "+16025550199", "Is this Terry?")] { let mut n = note(k, w, t); n["time"] = json!(pine_apps_now()); s.push(n) } }
    wait("both are dealt with", &|| { let s = call("autopilot", "status", json!({})); s["replied"] == 1 && s["held"] == 2 });
    let out = sent("notifications.reply");
    assert_eq!(out.len(), 2, "the stranger isn't answered");
    let to = |k: &str| out.iter().find(|o| o["key"] == k).unwrap()["text"].as_str().unwrap().to_string();
    assert_eq!(to("m2"), "This is Joy, Terry's AI assistant. That one is for Terry to answer. I'll make sure they see it.");
    assert!(to("m1").starts_with("This is Joy, Terry's AI assistant. Terry is driving."), "{out:?}");

    // Mom calls: declined, with a text. She calls again right away: it rings.
    assert_eq!(call("autopilot", "ring", json!({ "number": "+16025550100" }))["did"], "declined");
    assert_eq!(sent("phone.hangup").len(), 1);
    assert!(sent("sms.send")[0]["body"].as_str().unwrap().contains("call again and it will ring"));
    *phone.ringing.lock().unwrap() = true;
    assert_eq!(call("autopilot", "ring", json!({ "number": "+16025550100" }))["did"], "rang");
    assert_eq!(sent("phone.hangup").len(), 1);
    let did = call("activity", "list", Value::Null).to_string();
    assert!(did.contains("Autopilot answered Mom") && did.contains("Autopilot texted Mom back"), "{did}");

    // Joy talks to callers once the PC's line can, and forwarding is dialed when the owner taps it.
    assert!(act(json!({ "type": "autopilot_voice", "on": true })).contains("take calls yet: Telnyx"));
    assert_eq!(call("autopilot", "status", json!({}))["voice"], false);
    LINE.lock().unwrap().0 = true;
    act(json!({ "type": "autopilot_voice", "on": true, "note": "driving" }));
    let st = call("autopilot", "status", json!({}));
    assert!(st["voice"] == true && st["line"] == "(505) 555-0100", "{st}");
    act(json!({ "type": "autopilot_forward", "on": true }));
    assert_eq!(sent("phone.dial")[0]["number"], "**67*15055550100#");

    // Sam calls: the PC is told, the call is declined without a text, and what they said comes back.
    let texts = sent("sms.send").len();
    *phone.ringing.lock().unwrap() = true;
    assert_eq!(call("autopilot", "ring", json!({ "number": "+16025550177" }))["did"], "passed");
    assert_eq!(sent("phone.hangup").len(), 2);
    { let e = EXPECTED.lock().unwrap(); assert!(e.len() == 1 && e[0]["from"] == "+16025550177" && e[0]["caller"] == "Sam" && e[0]["owner"] == "Terry" && e[0]["note"] == "driving", "{e:?}"); }
    LINE.lock().unwrap().1 = vec![json!({ "id": 1, "from": "+16025550177", "state": "done", "summary": "Sam wants to borrow the ladder." })];
    wait("the summary comes back", &|| call("autopilot", "status", json!({}))["events"][0]["did"] == "talked");
    let st = call("autopilot", "status", json!({}));
    assert!(st["events"][0]["said"] == "Sam wants to borrow the ladder." && st["voice_works"] == true, "{st}");
    assert_eq!(sent("sms.send").len(), texts, "Joy talked with Sam, so there's no text");

    // The line is busy or the PC is off: the next caller gets a text, as before.
    LINE.lock().unwrap().0 = false;
    call("contacts", "add", json!({ "name": "Ana", "phone": "+1 602 555 0188" }));
    *phone.ringing.lock().unwrap() = true;
    assert_eq!(call("autopilot", "ring", json!({ "number": "+16025550188" }))["did"], "declined");
    assert_eq!(sent("sms.send").len(), texts + 1);

    // The PC could take it, but the call never gets there: a text goes out after a while.
    LINE.lock().unwrap().0 = true;
    call("contacts", "add", json!({ "name": "Bo", "phone": "+1 602 555 0166" }));
    *phone.ringing.lock().unwrap() = true;
    assert_eq!(call("autopilot", "ring", json!({ "number": "+16025550166" }))["did"], "passed");
    let t = Instant::now();
    while sent("sms.send").len() < texts + 2 { assert!(t.elapsed() < Duration::from_secs(45), "Bo never heard back"); std::thread::sleep(Duration::from_millis(500)) }
    assert_eq!(sent("sms.send").last().unwrap()["to"], "+16025550166");
    assert_eq!(call("autopilot", "status", json!({}))["voice_works"], false);

    // The PC may stop it, never start it or answer for it.
    for m in ["on", "set", "finish", "mailed", "ring", "due", "voice", "forward", "passed", "offer", "take_call"] { assert!(pine_agent::link::refused("autopilot", m), "{m}") }
    assert!(!pine_agent::link::refused("autopilot", "off"));

    act(json!({ "type": "autopilot_off" }));
    assert_eq!(sent("autopilot.state").last().unwrap()["on"], false);
    phone.shade.lock().unwrap().push(note("m4", "Mom", "Hello?"));
    assert_eq!(call("autopilot", "due", json!({})), json!([]));

    // Autopilot is off, and Joy's call screen still has a button to hand her this one call.
    // Her phone line can take it: declined, and she talks. The note from before isn't passed on.
    assert_eq!(call("autopilot", "offer", json!({ "number": "+16025550100" }))["label"], "Let Joy answer");
    assert_eq!(call("autopilot", "offer", json!({ "number": "" }))["label"], Value::Null, "a hidden number can't be reached");
    let (texts, hung) = (sent("sms.send").len(), sent("phone.hangup").len());
    *phone.ringing.lock().unwrap() = true;
    let r = call("autopilot", "take_call", json!({ "number": "+16025550100" }));
    assert!(r["did"] == "passed" && r["say"] == "Joy is talking to Mom. You'll hear how it went.", "{r}");
    assert_eq!((sent("phone.hangup").len(), sent("sms.send").len()), (hung + 1, texts));
    assert_eq!(EXPECTED.lock().unwrap().last().unwrap()["note"], "");
    // Her line can't: the caller gets a text that doesn't promise a chat with Joy.
    LINE.lock().unwrap().0 = false;
    *phone.ringing.lock().unwrap() = true;
    let r = call("autopilot", "take_call", json!({ "number": "+16025550188" }));
    assert!(r["did"] == "declined" && r["say"] == "Joy texted Ana that you can't answer.", "{r}");
    let t = sent("sms.send").last().unwrap().clone();
    assert_eq!((t["to"].as_str(), t["body"].as_str()), (Some("+16025550188"), Some("This is Joy, Terry's AI assistant. Terry can't answer right now. Please text what it's about and they'll see it.")));
    // They hung up first: nothing is declined or sent.
    let r = call("autopilot", "take_call", json!({ "number": "+16025550188" }));
    assert!(r["did"] == "rang" && sent("phone.hangup").len() == hung + 2, "{r}");
    assert_eq!(call("autopilot", "status", json!({}))["on"], false, "and autopilot stays off");
    act(json!({ "type": "autopilot_voice", "on": false }));
    assert_eq!(call("autopilot", "offer", json!({ "number": "+16025550100" }))["label"], "Let Joy text them back");
    assert_eq!(call("autopilot", "offer", json!({ "number": "+18005550100" }))["label"], Value::Null, "a free line takes no texts");
    let _ = std::fs::remove_dir_all(&dir);
}

fn pine_apps_now() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64 }
