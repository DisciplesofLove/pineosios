//! Settings > Joy · World AI against a stand-in for JoyCreate's gateway.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};

/// Text answers only and a key check, like the real gateway.
fn fake_gateway(answers: Vec<&'static str>) -> String {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    std::thread::spawn(move || {
        let mut answers = answers.into_iter();
        for mut s in l.incoming().flatten() {
            let mut r = BufReader::new(s.try_clone().unwrap());
            let (mut first, mut len, mut auth) = (String::new(), 0usize, false);
            r.read_line(&mut first).unwrap();
            loop {
                let mut h = String::new();
                r.read_line(&mut h).unwrap();
                let low = h.to_ascii_lowercase();
                if let Some(v) = low.strip_prefix("content-length:") { len = v.trim().parse().unwrap() }
                if low.trim() == "authorization: bearer jc_test" { auth = true }
                if h.trim().is_empty() { break }
            }
            let mut body = vec![0; len];
            r.read_exact(&mut body).unwrap();
            let (status, out) = if !auth {
                ("401 Unauthorized", json!({ "error": { "message": "A valid API key is needed." } }))
            } else if first.starts_with("GET /v1/models") {
                ("200 OK", json!({ "data": [{ "id": "joycreate" }, { "id": "joy-ai" }] }))
            } else {
                ("200 OK", json!({ "choices": [{ "message": { "content": answers.next().unwrap_or("ok") } }] }))
            };
            let out = out.to_string();
            write!(s, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len()).unwrap();
        }
    });
    addr
}

#[test]
fn connect_ask_and_turn_off() {
    std::env::set_var("PINEOS_HAL", "sim");
    let dir = std::env::temp_dir().join(format!("pine-mobile-joy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let rt = pine_mobile::start(None, Some(dir.clone()));
    let act = |a: Value| rt.ui_action(&a.to_string());
    let ai = || serde_json::to_value(rt.call("system", "info", Value::Null)).unwrap()["result"]["ai"].clone();

    let html = act(json!({ "type": "open", "app": "settings" }));
    assert!(html.contains("Joy · World AI") && html.contains("Offline assistant"));
    assert_eq!(ai(), "local");

    let addr = fake_gateway(vec![r#"{"tool":"power.battery","args":{}}"#, "You're at 76%."]);
    let html = act(json!({ "type": "joy_connect", "url": addr, "key": "nope" }));
    assert!(html.contains("A valid API key is needed") && html.contains("Offline assistant"));
    assert_eq!(ai(), "local", "a failed connect changes nothing");

    let html = act(json!({ "type": "joy_connect", "url": addr, "key": "jc_test", "model": "joycreate" }));
    assert!(html.contains("Connected · Your main model"), "{html}");
    assert!(!html.contains("jc_test"), "the key is never put back on screen");
    assert_eq!(ai(), "joy-ai");

    act(json!({ "type": "back" }));
    let html = act(json!({ "type": "ask", "text": "battery?" }));
    assert!(html.contains("You&#x27;re at 76%.") || html.contains("You're at 76%.") || html.contains("at 76%"), "{html}");

    // Settings are remembered for the next launch.
    let saved = pine_mobile::joy::JoyConfig::load();
    assert_eq!(saved.url, format!("http://{addr}/v1"));
    assert_eq!(saved.model, "joycreate");

    act(json!({ "type": "open", "app": "settings" }));
    let html = act(json!({ "type": "joy_off" }));
    assert!(html.contains("Offline assistant"));
    assert_eq!(ai(), "local");
    assert!(pine_mobile::joy::JoyConfig::load().key.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
