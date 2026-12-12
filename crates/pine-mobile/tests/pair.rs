//! One-scan pairing: JoyCreate's "Connect your phone" QR code (joy://pair),
//! a PC and a cloud workspace both paired, and Joy following the one that answers.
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

fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[test]
fn scan_pc_then_cloud_then_forget() {
    std::env::set_var("PINEOS_HAL", "sim");
    let dir = std::env::temp_dir().join(format!("pine-mobile-pair-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let rt = pine_mobile::start(None, Some(dir.clone()));
    let act = |a: Value| rt.ui_action(&a.to_string());

    let html = act(json!({ "type": "open", "app": "settings" }));
    assert!(html.contains("Sync with JoyCreate") && html.contains("pm-scan") && html.contains("Connect by hand"), "{html}");
    act(json!({ "type": "back" }));

    // A code whose PC can't be reached says so and changes nothing.
    let html = act(json!({ "type": "ask", "text": format!("joy://pair?v=1&w=pc&k=jc_test&h={}", enc("http://127.0.0.1:9/v1")) }));
    assert!(html.contains("couldn") && html.contains("reach your PC"), "{html}");
    assert!(!pine_mobile::joy::JoyConfig::load().connected());

    // An incomplete code never lands in the chat with its key.
    let html = act(json!({ "type": "ask", "text": "joy://pair?k=jc_secret" }));
    assert!(html.contains("incomplete") && !html.contains("jc_secret"), "{html}");

    // The PC: its home address is dead here, so its second (from anywhere) one is used.
    let pc = fake_gateway(vec![]);
    let code = format!("joy://pair?v=1&w=pc&n={}&k=jc_test&h={}&h={}", enc("Desk PC"), enc("http://127.0.0.1:9/v1"), enc(&format!("http://{pc}/v1")));
    let html = act(json!({ "type": "ask", "text": code }));
    assert!(html.contains("Connected to Your PC · Desk PC"), "{html}");
    let c = pine_mobile::joy::JoyConfig::load();
    assert_eq!(c.url, format!("http://{pc}/v1"));
    assert_eq!(c.key, "jc_test");
    assert_eq!(c.places.len(), 1);

    // The cloud: now both are paired.
    let cloud = fake_gateway(vec![]);
    let html = act(json!({ "type": "ask", "text": format!("joy://pair?w=cloud&k=jc_test&h={}", enc(&format!("http://{cloud}/v1"))) }));
    assert!(html.contains("Connected to Cloud") && html.contains("both paired"), "{html}");
    let c = pine_mobile::joy::JoyConfig::load();
    assert_eq!(c.places.len(), 2);
    assert_eq!(c.url, format!("http://{cloud}/v1"));

    // Every connection change counts, so a follow that began earlier can't commit.
    let r = pine_mobile::joy_revision();
    act(json!({ "type": "ask", "text": format!("joy://pair?w=cloud&k=jc_test&h={}", enc(&format!("http://{cloud}/v1"))) }));
    assert!(pine_mobile::joy_revision() > r, "a pairing bumps the revision even when nothing ends up different");

    // The PC answers, so Joy goes back to it by herself.
    rt.joy_follow();
    assert_eq!(pine_mobile::joy::JoyConfig::load().url, format!("http://{pc}/v1"));

    let html = act(json!({ "type": "open", "app": "settings" }));
    assert!(html.contains("Connected to Your PC · Desk PC") && html.contains("In use") && html.contains("data-kind=\"cloud\""), "{html}");
    assert!(!html.contains("jc_test"), "the key is never put on screen");

    // A key typed by hand for the paired PC replaces that place's key.
    act(json!({ "type": "joy_connect", "url": format!("http://{pc}/v1"), "key": "jc_test" }));
    let c = pine_mobile::joy::JoyConfig::load();
    assert_eq!(c.places.len(), 2, "by hand to a paired address keeps the pairings");
    assert!(c.places.iter().all(|p| p.key == "jc_test"));

    // The current place's model list is refreshed when it was empty.
    let mut c = pine_mobile::joy::JoyConfig::load();
    c.models.clear();
    c.model = "gone-model".into();
    c.save().unwrap();
    rt.joy_follow();
    let c = pine_mobile::joy::JoyConfig::load();
    assert!(!c.models.is_empty(), "models come back on the next check");
    assert!(c.models.contains(&c.model), "a model the key no longer offers is swapped for one it does: {}", c.model);

    // Forget the PC: Joy moves to the cloud.
    let html = act(json!({ "type": "joy_forget", "kind": "pc" }));
    assert!(html.contains("Joy uses Cloud now"), "{html}");
    let c = pine_mobile::joy::JoyConfig::load();
    assert_eq!(c.places.len(), 1);
    assert_eq!(c.url, format!("http://{cloud}/v1"));

    // Forget the last one: back to the offline assistant.
    let html = act(json!({ "type": "joy_forget", "kind": "cloud" }));
    assert!(html.contains("Offline assistant"), "{html}");
    assert!(!pine_mobile::joy::JoyConfig::load().connected());
    let _ = std::fs::remove_dir_all(&dir);
}
