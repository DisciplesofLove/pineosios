//! Joy never just says no: what's asked while the PC is out of reach is
//! saved, shown on the rundown, and done once the PC answers.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::{atomic::{AtomicBool, Ordering}, Arc, Mutex};

/// A JoyCreate behind a tunnel that can be switched off (502, as when the PC sleeps).
fn pc(on: Arc<AtomicBool>, seen: Arc<Mutex<Vec<(String, String)>>>) -> String {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap().to_string();
    std::thread::spawn(move || for mut s in l.incoming().flatten() {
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
        let up = on.load(Ordering::SeqCst);
        let out = if !up { "bad gateway".to_string() }
            else if first.starts_with("GET /v1/models") { json!({ "data": [{ "id": "joy-ai" }] }).to_string() }
            else if first.starts_with("POST /v1/chat") { json!({ "choices": [{ "message": { "content": "Roses are red, Mom." } }] }).to_string() }
            else if first.starts_with("POST /v1/atom/tasks") { json!({ "id": "t1" }).to_string() }
            else { json!({ "status": "running" }).to_string() };
        if up && first.starts_with("POST") { seen.lock().unwrap().push((first.split(' ').nth(1).unwrap().to_string(), String::from_utf8_lossy(&body).to_string())) }
        let _ = write!(s, "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}", if up { "200 OK" } else { "502 Bad Gateway" }, out.len());
    });
    addr
}

#[test]
fn saved_while_away_and_done_when_back() {
    std::env::set_var("PINEOS_HAL", "sim");
    let dir = std::env::temp_dir().join(format!("pine-mobile-later-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let rt = pine_mobile::start(None, Some(dir.clone()));
    let act = |a: Value| rt.ui_action(&a.to_string());
    let saved = || serde_json::to_value(rt.call("later", "list", Value::Null)).unwrap()["result"]["jobs"].clone();
    let (on, seen) = (Arc::new(AtomicBool::new(true)), Arc::new(Mutex::new(vec![])));
    let addr = pc(on.clone(), seen.clone());
    act(json!({ "type": "joy_connect", "url": addr, "key": "k" }));

    on.store(false, Ordering::SeqCst);
    let html = act(json!({ "type": "ask", "text": "write a poem for Mom" }));
    assert!(html.contains("so I saved that"), "Joy says it's saved");
    let html = act(json!({ "type": "ask", "text": "ask ATOM to tidy the invoices folder" }));
    assert!(html.contains("so I saved that job"));
    act(json!({ "type": "ask", "text": "write a song for the dog" }));
    assert_eq!(saved().as_array().unwrap().len(), 3);
    // On the rundown, each with a way to take it off.
    act(json!({ "type": "back" }));
    let html = act(json!({ "type": "refresh" }));
    assert!(html.contains("Saved for when your PC is back") && html.contains("tidy the invoices folder") && html.contains("later_drop"));
    act(json!({ "type": "later_drop", "id": saved()[2]["id"] }));

    // Still away: nothing happens, nothing is lost.
    rt.later_tick();
    assert_eq!(saved().as_array().unwrap().len(), 2);
    assert!(seen.lock().unwrap().is_empty());

    // Back: each is done once, and Joy tells the owner.
    on.store(true, Ordering::SeqCst);
    pine_agent::fallback::pc_answered();
    rt.later_tick();
    rt.later_tick();
    assert_eq!(saved(), json!([]));
    let got = seen.lock().unwrap().clone();
    assert_eq!(got.iter().map(|(p, _)| p.as_str()).collect::<Vec<_>>(), ["/v1/chat/completions", "/v1/atom/tasks"], "{got:?}");
    assert!(got[0].1.contains("write a poem for Mom") && got[0].1.contains("The owner asked this"));
    assert!(got[1].1.contains("tidy the invoices folder"));
    act(json!({ "type": "refresh" }));
    let html = act(json!({ "type": "open_joy" }));
    assert!(html.contains("Roses are red, Mom."), "the answer is in Joy's chat");
    assert!(html.contains("Your PC is back, so I"));
    let _ = std::fs::remove_dir_all(&dir);
}
