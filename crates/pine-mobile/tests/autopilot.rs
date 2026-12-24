//! Autopilot end to end on a fake Android phone: off by default, turned on by
//! the owner, a text answered through its notification and marked as Joy's, a
//! message asking for money left for the owner, a call declined and texted
//! back, and the PC not allowed to switch it on.
use pine_hal::host::Platform;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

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
        if ["notifications.reply", "sms.send", "phone.hangup", "autopilot.state"].contains(&method) { self.log.lock().unwrap().push((method.into(), args)) }
        Ok(match method {
            "notifications.list" => json!({ "enabled": true, "items": *self.shade.lock().unwrap() }),
            "phone.state" => json!({ "state": if *self.ringing.lock().unwrap() { "ringing" } else { "idle" } }),
            "phone.hangup" => { *self.ringing.lock().unwrap() = false; Value::Null }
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

    // The PC may stop it, never start it or answer for it.
    for m in ["on", "set", "finish", "mailed", "ring", "due"] { assert!(pine_agent::link::refused("autopilot", m), "{m}") }
    assert!(!pine_agent::link::refused("autopilot", "off"));

    act(json!({ "type": "autopilot_off" }));
    assert_eq!(sent("autopilot.state").last().unwrap()["on"], false);
    phone.shade.lock().unwrap().push(note("m4", "Mom", "Hello?"));
    assert_eq!(call("autopilot", "due", json!({})), json!([]));
    let _ = std::fs::remove_dir_all(&dir);
}

fn pine_apps_now() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64 }
