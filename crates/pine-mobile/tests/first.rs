//! Round 4, "Joy goes first": a "Leave now" nudge from the next event and the drive, the
//! one thing for the lock screen, notifications sorted without being asked, replies
//! written ahead once the owner says yes, and the quiet rule (wave the same kind of
//! nudge off twice in a row and Joy stops sending it).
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

struct FakePhone { at: Mutex<(f64, f64)>, notes: Mutex<Value> }

impl Platform for FakePhone {
    fn name(&self) -> &str { "android" }
    fn call(&self, method: &str, _args: Value) -> pine_mobile::Result<Value> {
        Ok(match method {
            "location.get" => { let (lat, lon) = *self.at.lock().unwrap(); json!({ "lat": lat, "lon": lon, "accuracy": 8.0, "source": "gps" }) }
            "notifications.list" => self.notes.lock().unwrap().clone(),
            "power.battery" => json!({ "percent": 64, "charging": false }),
            "phone.state" => json!("idle"),
            _ => Value::Null,
        })
    }
}

#[test]
fn joy_goes_first() {
    let dir = std::env::temp_dir().join(format!("pine-mobile-first-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let phone = Arc::new(FakePhone { at: Mutex::new((33.40, -111.80)), notes: Mutex::new(json!({ "enabled": true, "items": [] })) });
    let rt = pine_mobile::start(Some(phone.clone()), Some(dir.clone()));
    let unesc = |h: String| h.replace("&#39;", "'").replace("&#x27;", "'").replace("&quot;", "\"").replace("&#34;", "\"").replace("&amp;", "&");
    let act = |a: Value| unesc(rt.ui_action(&a.to_string()));
    let call = |svc: &str, m: &str, p: Value| serde_json::to_value(rt.call(svc, m, p)).unwrap()["result"].clone();

    // Lunch starts in 25 minutes, at a place Joy knows, about half an hour's drive away.
    let start = chrono::Local::now() + chrono::Duration::minutes(25);
    let (date, time) = (start.format("%Y-%m-%d").to_string(), start.format("%H:%M").to_string());
    let lunch: &'static str = Box::leak(json!({ "tool": "calendar.add", "args": { "title": "Lunch with Eli", "date": date, "time": time, "place": "Mom's house" } }).to_string().into_boxed_str());
    let later = chrono::Local::now() + chrono::Duration::minutes(28);
    let coffee: &'static str = Box::leak(json!({ "tool": "calendar.add", "args": { "title": "Coffee", "date": later.format("%Y-%m-%d").to_string(), "time": later.format("%H:%M").to_string(), "place": "Mom's house" } }).to_string().into_boxed_str());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let addr = fake_gateway(vec![
        r#"{"tool":"memory.here","args":{"name":"Mom's house"}}"#, "Saved.",
        lunch, "Lunch is on your calendar.",
        "Yes, Sunday works. See you then!",
        coffee, "Coffee is on your calendar.",
    ], seen.clone());
    act(json!({ "type": "open", "app": "settings" }));
    let html = act(json!({ "type": "joy_connect", "url": addr, "key": "jc_test", "model": "joy-ai" }));
    assert!(html.contains("Connected"), "{}", tail(&html));
    act(json!({ "type": "quick_phone", "on": false }));
    act(json!({ "type": "back" }));
    act(json!({ "type": "open_joy" }));
    let html = act(json!({ "type": "ask", "text": "Remember this place as Mom's house." }));
    assert!(html.contains("Saved."), "{}", tail(&html));

    // Nothing to bring up yet: no event, nothing waiting.
    let look = call("joy_ui", "first_look", json!({}));
    assert!(look["one"].is_null() && look["nudges"].as_array().unwrap().is_empty(), "{look}");

    // The owner drives off; lunch goes on the calendar.
    *phone.at.lock().unwrap() = (33.25, -111.80);
    let html = act(json!({ "type": "ask", "text": "Put lunch with Eli at Mom's house on my calendar." }));
    assert!(html.contains("Lunch is on your calendar."), "{}", tail(&html));
    let look = call("joy_ui", "first_look", json!({}));
    let n = &look["nudges"][0];
    assert_eq!(n["title"], "Leave now for Lunch with Eli", "{look}");
    assert!(n["body"].as_str().unwrap().contains("at Mom's house, about 30 minutes away. You may be a little late."), "{look}");
    assert_eq!((n["kind"].as_str(), n["to"].as_str()), (Some("leave"), Some("33.4,-111.8")));
    // With nothing waiting, the lock screen's one thing is what's next.
    assert_eq!(look["one"]["title"], "Next: Lunch with Eli", "{look}");
    assert!(look["one"]["body"].as_str().unwrap().contains("Mom's house"), "{look}");
    // Each nudge comes once.
    assert!(call("joy_ui", "first_look", json!({}))["nudges"].as_array().unwrap().is_empty());

    // Notifications are sorted without being asked: what needs the owner on top, the rest in one line.
    let note = |key: &str, app: &str, title: &str, text: &str, category: &str, reply: bool| json!({ "key": key, "app": app, "package": "x", "title": title, "text": text, "category": category, "reply": reply });
    *phone.notes.lock().unwrap() = json!({ "enabled": true, "items": [
        note("s1", "Messages", "Mom", "Dinner Sunday?", "msg", true),
        note("p1", "Shop", "50% off today", "Sale ends tonight", "promo", false),
        note("n1", "News", "Morning briefing", "Five stories to start your day", "recommendation", false),
        note("n2", "Shop", "Your weekly deals", "Limited time only", "", false),
    ] });
    let html = act(json!({ "type": "back" }));
    assert!(html.contains("1 needs you, 3 can wait"), "{}", tail(&html));
    let (needs, rest) = (html.find("<h4>Needs you</h4>").expect("a Needs you group"), html.find("<b>3 can wait</b>: 2 from Shop, 1 from News.").expect("one line for the rest"));
    let folded = "<div class=\"pm-tcard p-glass\" data-note=\"n1\">";
    assert!(needs < rest && !html.contains(folded), "the rest stays folded");
    let html = act(json!({ "type": "rest_show" }));
    assert!(html.contains(folded) && html.contains("Hide them"));
    // The lock screen's one thing is now who is waiting.
    assert_eq!(call("joy_ui", "first_look", json!({}))["one"]["title"], "Mom needs you");

    // Replies are written ahead only after the owner says yes; nothing went to the PC before.
    assert!(html.contains("Want replies ready and waiting?") && !seen.lock().unwrap().iter().any(|b| b.contains("Dinner Sunday?")));
    act(json!({ "type": "ahead", "on": true }));
    let mut html = String::new();
    for _ in 0..100 {
        html = act(json!({ "type": "rest_show" }));
        if html.contains("Yes, Sunday works. See you then!") { break }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(html.contains("Joy's reply to Mom. Change it if you like.") && html.contains("Yes, Sunday works. See you then!") && html.contains(">Send</button>"), "{}", tail(&html));
    assert!(!seen.lock().unwrap().iter().any(|b| b.contains("Sale ends tonight") || b.contains("Five stories")), "only what needs a reply goes to the PC");
    let look = call("joy_ui", "first_look", json!({}));
    assert!(look["one"]["body"].as_str().unwrap().contains("A reply is written and ready to send."), "{look}");

    // The quiet rule: wave "Leave now" off twice in a row and it stops, said once.
    assert!(call("joy_ui", "first_wave", json!({ "kind": "leave" }))["said"].is_null());
    let said = call("joy_ui", "first_wave", json!({ "kind": "leave" }));
    assert!(said["said"].as_str().unwrap().contains("I'll stop sending it"), "{said}");
    act(json!({ "type": "open_joy" }));
    let html = act(json!({ "type": "ask", "text": "Put coffee at Mom's house on my calendar." }));
    assert!(html.contains("Coffee is on your calendar.") && html.contains("You waved off \"Leave now\" twice"), "{}", tail(&html));
    assert!(call("joy_ui", "first_look", json!({}))["nudges"].as_array().unwrap().is_empty(), "a quiet kind sends nothing");
    // Settings shows it off, and turns it back on.
    act(json!({ "type": "back" }));
    let html = act(json!({ "type": "open", "app": "settings" }));
    assert!(html.contains("<b>Joy goes first</b>") && html.contains("<span>Leave now</span><button data-send=\"{\"kind\":\"leave\",\"quiet\":false,\"type\":\"first_quiet\"}\">Off. Turn on</button>"), "{}", tail(&html));
    act(json!({ "type": "first_quiet", "kind": "leave", "quiet": false }));
    let look = call("joy_ui", "first_look", json!({}));
    assert_eq!(look["nudges"][0]["title"], "Leave now for Coffee", "{look}");
    let _ = std::fs::remove_dir_all(&dir);
}
