//! Phone stages 3 to 5 end to end, with a stand-in for JoyCreate's gateway
//! (scripted answers, like a model using the text tool protocol) and a fake
//! Android phone that has WhatsApp on screen:
//!
//! * Joy remembers what she's told and gets it back with later requests;
//! * a long job shows Joy's plan first and waits for "Yes";
//! * Joy asks once to use WhatsApp, reads its screen and taps in it, and a
//!   tap on "Send" waits for the owner's OK;
//! * a taught skill ("when I say heading home") does its whole job;
//! * a "when Mom texts" routine runs when a text from Mom comes in.
use pine_hal::host::Platform;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::{Arc, Mutex};

/// Text answers only, like the real gateway; keeps every chat request's body.
fn fake_gateway(answers: Vec<&'static str>, seen: Arc<Mutex<Vec<String>>>) -> String {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        let mut answers = answers.into_iter();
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
            let out = if first.starts_with("GET /v1/models") {
                json!({ "data": [{ "id": "joy-ai" }] })
            } else if first.starts_with("POST /v1/chat") {
                seen.lock().unwrap().push(String::from_utf8_lossy(&body).to_string());
                json!({ "choices": [{ "message": { "content": answers.next().unwrap_or("ok") } }] })
            } else {
                json!({})
            };
            let out = out.to_string();
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len());
        }
    });
    addr
}

/// The screen's words, without the page's styles and scripts, for failure messages.
fn tail(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let tag_end = rest[i..].find('>').map(|j| i + j + 1).unwrap_or(rest.len());
        let tag = &rest[i..tag_end];
        rest = &rest[tag_end..];
        for skip in ["<style", "<script"] {
            if tag.starts_with(skip) {
                let close = format!("</{}", &skip[1..]);
                if let Some(e) = rest.find(&close) { rest = &rest[e..] }
            }
        }
        out.push(' ');
    }
    let words: Vec<&str> = out.split_whitespace().collect();
    words[words.len().saturating_sub(300)..].join(" ")
}

#[derive(Default)]
struct FakePhone { log: Mutex<Vec<String>> }

impl Platform for FakePhone {
    fn name(&self) -> &str { "android" }
    fn call(&self, method: &str, args: Value) -> pine_mobile::Result<Value> {
        if method.starts_with("screen.") { self.log.lock().unwrap().push(format!("{method} {args}")) }
        Ok(match method {
            "apps.list" => json!([{ "name": "WhatsApp", "package": "com.whatsapp" }, { "name": "Chase", "package": "com.chase.sig.android" }]),
            "hands.status" => json!({ "enabled": true, "connected": true }),
            "screen.read" => {
                if !args["allow"].as_array().is_some_and(|a| a.iter().any(|p| p == "com.whatsapp")) {
                    return Ok(json!({ "package": "com.whatsapp", "app": "WhatsApp", "allowed": false }));
                }
                json!({ "package": "com.whatsapp", "app": "WhatsApp", "allowed": true, "items": [
                    { "n": 1, "kind": "button", "text": "Mom" }, { "n": 2, "kind": "box", "text": "Message" }, { "n": 3, "kind": "button", "text": "Send" }] })
            }
            "power.battery" => json!({ "percent": 64, "charging": false }),
            _ => Value::Null,
        })
    }
}

#[test]
fn joy_remembers_plans_uses_other_apps_and_acts_on_her_own() {
    let dir = std::env::temp_dir().join(format!("pine-mobile-stages-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let phone = Arc::new(FakePhone::default());
    let rt = pine_mobile::start(Some(phone.clone()), Some(dir.clone()));
    let unesc = |h: String| h.replace("&#39;", "'").replace("&#x27;", "'").replace("&quot;", "\"").replace("&amp;", "&");
    let act = |a: Value| unesc(rt.ui_action(&a.to_string()));
    let call = |svc: &str, m: &str, p: Value| serde_json::to_value(rt.call(svc, m, p)).unwrap()["result"].clone();
    let taps = || phone.log.lock().unwrap().iter().filter(|l| l.starts_with("screen.tap")).count();

    let seen = Arc::new(Mutex::new(Vec::new()));
    let addr = fake_gateway(vec![
        // Remember.
        r#"{"tool":"memory.remember","args":{"kind":"person","name":"Mom","fact":"Mom's name is Linda"}}"#,
        "Got it, I'll remember that.",
        // The WhatsApp job: plan, ask to use the app, read, tap, type, tap Send.
        r#"{"tool":"plan.show","args":{"title":"a WhatsApp to Mom","steps":"1. Open Mom's chat\n2. Type hi\n3. Send it"}}"#,
        r#"{"tool":"hands.allow","args":{"app":"WhatsApp"}}"#,
        r#"{"tool":"screen.read","args":{}}"#,
        r#"{"tool":"screen.tap","args":{"item":1}}"#,
        r#"{"tool":"screen.type","args":{"text":"hi"}}"#,
        r#"{"tool":"screen.tap","args":{"item":3}}"#,
        "Sent hi to Mom on WhatsApp.",
        // Teach a skill, then use it.
        r#"{"tool":"routines.add","args":{"when":"when I say heading home","do":"set a timer for 5 minutes","name":"Heading home"}}"#,
        "Done. Say heading home any time.",
        r#"{"tool":"clock.timer","args":{"duration":"5 minutes"}}"#,
        "Your 5 minute timer is going.",
        // A text from Mom starts her routine.
        "Mom wrote: call me. Want me to call her?",
    ], seen.clone());
    act(json!({ "type": "open", "app": "settings" }));
    let html = act(json!({ "type": "joy_connect", "url": addr, "key": "jc_test", "model": "joy-ai" }));
    assert!(html.contains("Connected"), "{}", tail(&html));
    // Settings > Where Joy thinks: this test follows what JoyCreate answers, so
    // quick jobs on the phone are switched off (and the switch itself is checked).
    let html = act(json!({ "type": "quick_phone", "on": false }));
    assert!(html.contains("Where Joy thinks") && html.contains("Do quick things on the phone"), "{}", tail(&html));
    act(json!({ "type": "back" }));
    act(json!({ "type": "open_joy" }));

    // Stage 4: Joy remembers, and gets it back with a later request.
    let html = act(json!({ "type": "ask", "text": "remember that Mom's name is Linda" }));
    assert!(html.contains("I'll remember that"), "{}", tail(&html));
    assert_eq!(call("memory", "recall", json!({ "query": "mom" }))[0]["fact"], "Mom's name is Linda");

    // Stage 3: the plan comes first.
    let html = act(json!({ "type": "ask", "text": "send Mom a hi on WhatsApp" }));
    assert!(seen.lock().unwrap().last().unwrap().contains("Linda"), "what Joy remembers about Mom goes with the request");
    assert!(html.contains("my plan for a WhatsApp to Mom") && html.contains("1. Open Mom") && html.contains("3. Send it") && html.contains("Yes, do it"), "{}", tail(&html));
    assert!(phone.log.lock().unwrap().is_empty(), "nothing done before Go");
    // Go: Joy asks once to use WhatsApp.
    let html = act(json!({ "type": "confirm", "yes": true }));
    assert!(html.contains("let Joy read and tap in WhatsApp") && html.contains("Yes, do it"), "{}", tail(&html));
    // Yes: she reads it and taps Mom's chat and types, but "Send" waits for the owner.
    let html = act(json!({ "type": "confirm", "yes": true }));
    assert!(html.contains("tap") && html.contains("Send") && html.contains("in WhatsApp") && html.contains("Yes, do it"), "{}", tail(&html));
    assert_eq!(taps(), 1, "only the tap on Mom's chat so far");
    assert!(phone.log.lock().unwrap().iter().any(|l| l.starts_with("screen.type") && l.contains("\"hi\"")));
    let html = act(json!({ "type": "confirm", "yes": true }));
    assert!(html.contains("Sent hi to Mom"), "{}", tail(&html));
    assert_eq!(taps(), 2);
    assert!(phone.log.lock().unwrap().iter().filter(|l| l.starts_with("screen.")).all(|l| l.contains("com.whatsapp")), "every call carries the allowed apps");

    // Banking apps are off limits, whatever is asked.
    let e = serde_json::to_value(rt.call("hands", "allow", json!({ "app": "Chase" }))).unwrap();
    assert!(e["error"].as_str().unwrap_or("").contains("off limits") || e.to_string().contains("off limits"), "{e}");

    // What Joy did lists it all; letting Joy use WhatsApp can be undone.
    let did = call("activity", "list", Value::Null);
    let whats: Vec<&str> = did.as_array().unwrap().iter().filter_map(|e| e["what"].as_str()).collect();
    assert!(whats.contains(&"Can now use WhatsApp for you") && whats.iter().any(|w| w.starts_with("Tapped")) && whats.contains(&"Typed \"hi\""), "{whats:?}");

    // Stage 5: a taught skill.
    act(json!({ "type": "ask", "text": "when I say heading home, set a timer for 5 minutes" }));
    assert_eq!(call("routines", "list", Value::Null)[0]["when"], "when you say \"heading home\"");
    let timers = || call("clock", "list", Value::Null)["timers"].as_array().map_or(0, Vec::len);
    let before = timers();
    let html = act(json!({ "type": "ask", "text": "Heading home!" }));
    assert!(html.contains("5 minute timer is going"), "{}", tail(&html));
    assert!(seen.lock().unwrap().last().unwrap().contains("set a timer for 5 minutes"), "the skill's job is what Joy is asked");
    assert_eq!(timers(), before + 1);

    // Stage 4: "when Mom texts".
    call("routines", "add", json!({ "when": "when Mom texts", "do": "tell me what she said", "name": "Mom's texts" }));
    assert_eq!(call("routines", "heard", json!({ "from": "Sam", "text": "yo" }))["ran"], 0);
    assert_eq!(call("routines", "heard", json!({ "from": "Mom", "text": "call me" }))["ran"], 1);
    assert!(seen.lock().unwrap().last().unwrap().contains("call me"));
    let html = act(json!({ "type": "refresh" }));
    assert!(html.contains("Mom wrote: call me"), "the routine's answer is in Joy's chat: {html}");
    assert_eq!(call("routines", "news", Value::Null), json!([]), "said once");

    // Settings shows what Joy remembers, her routines and skills, and the apps she may use.
    act(json!({ "type": "open", "app": "settings" }));
    let html = unesc(rt.ui_page());
    assert!(html.contains("What Joy remembers") && html.contains("Linda"), "memory panel");
    assert!(html.contains("Routines and skills") && html.contains("Heading home") && html.contains("Mom's texts"), "routines panel");
    assert!(html.contains("Joy in other apps") && html.contains("WhatsApp"), "hands panel");
    let _ = std::fs::remove_dir_all(&dir);
}
