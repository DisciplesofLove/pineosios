//! Round 3, "one sentence, whole job": the three everyday jobs end to end, with a
//! stand-in for JoyCreate's gateway (scripted answers) and a fake Android phone.
//!
//! * "Tell Mom I'm running late and take me to her house."
//! * "Find a pharmacy that's open, call it, and ask if my order is ready."
//! * "Send the picture I just took to Eli and put lunch with him on Friday."
//!
//! Joy shows each step as it starts, asks before anything is sent or anyone is
//! called, lists what she did under "What Joy did", and Stop ends a job before
//! its next step.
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
struct FakePhone { log: Mutex<Vec<String>>, stop_at_next_step: std::sync::atomic::AtomicBool }

impl Platform for FakePhone {
    fn name(&self) -> &str { "android" }
    fn call(&self, method: &str, args: Value) -> pine_mobile::Result<Value> {
        if ["intent.navigate", "photo.newest", "sms.send_picture", "sms.send", "phone.dial", "phone.about", "joy.step"].contains(&method) {
            self.log.lock().unwrap().push(format!("{method} {args}"));
        }
        // The owner presses Stop while this step is under way.
        if method == "joy.step" && self.stop_at_next_step.swap(false, std::sync::atomic::Ordering::SeqCst) { pine_agent::stream::stop() }
        Ok(match method {
            "photo.newest" => json!({ "path": "/cache/pine-picked/textpic-1.jpg", "taken": "just now" }),
            "power.battery" => json!({ "percent": 64, "charging": false }),
            "phone.state" => json!("idle"),
            _ => Value::Null,
        })
    }
}

#[test]
fn three_everyday_jobs_from_one_sentence_each() {
    let dir = std::env::temp_dir().join(format!("pine-mobile-jobs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let phone = Arc::new(FakePhone::default());
    let rt = pine_mobile::start(Some(phone.clone()), Some(dir.clone()));
    let unesc = |h: String| h.replace("&#39;", "'").replace("&#x27;", "'").replace("&quot;", "\"").replace("&#34;", "\"").replace("&amp;", "&");
    let act = |a: Value| unesc(rt.ui_action(&a.to_string()));
    let call = |svc: &str, m: &str, p: Value| serde_json::to_value(rt.call(svc, m, p)).unwrap()["result"].clone();
    let did = |what: &str| phone.log.lock().unwrap().iter().filter(|l| l.starts_with(what)).cloned().collect::<Vec<_>>();

    let seen = Arc::new(Mutex::new(Vec::new()));
    let addr = fake_gateway(vec![
        // Job 1: text Mom, then directions to her house.
        r#"{"tool":"sms.send","args":{"to":"Mom","body":"I'm running late"}}"#,
        r#"{"tool":"maps.go","args":{"to":"12 Elm Street, Mesa"}}"#,
        "I told Mom you're running late, and directions to her house are up.",
        // Job 2: an open pharmacy, then the call, with what to ask.
        r#"{"tool":"phone.dial","args":{"number":"+14805550199","name":"Oak Pharmacy","about":"Is my order ready?"}}"#,
        "Calling Oak Pharmacy now. Ask them if your order is ready.",
        // Job 3: the picture to Eli, then lunch on Friday.
        r#"{"tool":"sms.send_photo","args":{"to":"Eli","body":""}}"#,
        r#"{"tool":"calendar.add","args":{"title":"Lunch with Eli","date":"friday","time":"12pm"}}"#,
        "Your picture is on its way to Eli, and lunch with him is on your calendar for Friday at noon.",
        // A job that is stopped after its first step.
        r#"{"tool":"notes.add","args":{"title":"Packing list","body":"socks"}}"#,
        r#"{"tool":"notes.add","args":{"title":"Second note","body":"never written"}}"#,
        "Both notes are written.",
    ], seen.clone());
    act(json!({ "type": "open", "app": "settings" }));
    let html = act(json!({ "type": "joy_connect", "url": addr, "key": "jc_test", "model": "joy-ai" }));
    assert!(html.contains("Connected"), "{}", tail(&html));
    act(json!({ "type": "quick_phone", "on": false }));
    act(json!({ "type": "back" }));
    call("contacts", "add", json!({ "name": "Mom", "phone": "+14805550100" }));
    call("contacts", "add", json!({ "name": "Eli", "phone": "+14805550123" }));
    act(json!({ "type": "open_joy" }));

    // 1. Nothing is sent before Yes; then the text goes and the map opens.
    let html = act(json!({ "type": "ask", "text": "Tell Mom I'm running late and take me to her house." }));
    assert!(html.contains("Should I text Mom (+14805550100) \"I'm running late\"?"), "{}", tail(&html));
    assert!(did("sms.send").is_empty() && did("intent.navigate").is_empty(), "nothing before Yes");
    let html = act(json!({ "type": "confirm", "yes": true }));
    assert!(html.contains("directions to her house are up"), "{}", tail(&html));
    assert_eq!(did("intent.navigate"), [r#"intent.navigate {"to":"12 Elm Street, Mesa"}"#]);
    // Each thing she did was shown as it started.
    assert!(did("joy.step").iter().any(|s| s.contains("Start directions to 12 Elm Street, Mesa")), "{:?}", did("joy.step"));

    // 2. The call names the business and waits for Yes; what to ask is kept for the call screen.
    let html = act(json!({ "type": "ask", "text": "Find a pharmacy that's open, call it, and ask if my order is ready." }));
    assert!(html.contains("Should I call Oak Pharmacy (+14805550199)?"), "{}", tail(&html));
    assert!(did("phone.about").is_empty());
    let html = act(json!({ "type": "confirm", "yes": true }));
    assert!(html.contains("Calling Oak Pharmacy now"), "{}", tail(&html));
    assert!(did("phone.about")[0].contains("Is my order ready?"), "{:?}", did("phone.about"));

    // 3. The newest picture goes to Eli after Yes, and lunch is on the calendar.
    let html = act(json!({ "type": "ask", "text": "Send the picture I just took to Eli and put lunch with him on Friday." }));
    assert!(html.contains("Should I text Eli (+14805550123) the picture you just took?"), "{}", tail(&html));
    assert!(did("photo.newest").is_empty() && did("sms.send_picture").is_empty(), "the photos are not touched before Yes");
    let html = act(json!({ "type": "confirm", "yes": true }));
    assert!(html.contains("lunch with him is on your calendar"), "{}", tail(&html));
    assert!(did("sms.send_picture")[0].contains("+14805550123") && did("sms.send_picture")[0].contains("textpic-1.jpg"), "{:?}", did("sms.send_picture"));
    let events = call("calendar", "upcoming", json!({}));
    assert!(events.to_string().contains("Lunch with Eli"), "{events}");

    // All of it is under "What Joy did", and the calendar entry can be taken back.
    let list = call("activity", "list", json!({ "limit": 12 }));
    let what: Vec<&str> = list.as_array().unwrap().iter().filter_map(|e| e["what"].as_str()).collect();
    for want in ["Texted Mom", "Started directions to 12 Elm Street, Mesa", "Called Oak Pharmacy", "Texted your newest picture to Eli", "Added Lunch with Eli to the calendar"] {
        assert!(what.contains(&want), "{want} is missing from {what:?}");
    }
    let lunch = list.as_array().unwrap().iter().find(|e| e["what"] == "Added Lunch with Eli to the calendar").unwrap();
    assert_eq!(lunch["can_undo"], true);

    // Stop, pressed while the first note is being written: that note is kept, the second is never started.
    phone.stop_at_next_step.store(true, std::sync::atomic::Ordering::SeqCst);
    let html = act(json!({ "type": "ask", "text": "write two notes for my trip" }));
    assert!(html.contains("Stopped. One thing was already done (") && html.contains("nothing else was started"), "{}", tail(&html));
    let notes = call("notes", "search", json!({ "query": "note" })).to_string() + &call("notes", "search", json!({ "query": "Packing" })).to_string();
    assert!(notes.contains("Packing list") && !notes.contains("Second note"), "{notes}");
    // The next request is not stopped by the old press.
    let html = act(json!({ "type": "ask", "text": "and the second one" }));
    assert!(html.contains("Both notes are written"), "{}", tail(&html));
    let _ = std::fs::remove_dir_all(&dir);
}
