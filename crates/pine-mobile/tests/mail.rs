//! Joy sends an email through the owner's PC after a tap on the phone,
//! against stand-ins for JoyCreate's gateway and for the phone.
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Pc { allowed: bool, prepared: Vec<Value>, sent: Vec<Value> }

/// The gateway: writes email bodies, and sends mail in two steps when the key may act for the owner.
fn fake_gateway(pc: Arc<Mutex<Pc>>) -> String {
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
            let body: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
            let mut pc = pc.lock().unwrap();
            let (status, out) = if first.starts_with("GET /v1/models") {
                ("200 OK", json!({ "data": [{ "id": "joy-ai" }] }))
            } else if first.starts_with("POST /v1/mail/send") {
                if !pc.allowed {
                    ("403 Forbidden", json!({ "error": { "message": "This key can't send email for you. Turn that on for it on the API Gateway page." } }))
                } else if let Some(c) = body["confirm"].as_str() {
                    let i: usize = c.trim_start_matches("tok").parse().unwrap();
                    let m = pc.prepared[i].clone();
                    pc.sent.push(m.clone());
                    ("200 OK", json!({ "sent": true, "from": "owner@example.com", "to": m["to"] }))
                } else {
                    pc.prepared.push(body.clone());
                    ("200 OK", json!({ "confirm": format!("tok{}", pc.prepared.len() - 1), "from": "owner@example.com", "to": body["to"], "subject": body["subject"], "expires_in": 120 }))
                }
            } else {
                ("200 OK", json!({ "choices": [{ "message": { "content": "Hi Sam, the flower order is ready for pickup. Thanks!" } }] }))
            };
            let out = out.to_string();
            write!(s, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len()).unwrap();
        }
    });
    addr
}

/// The phone: remembers what it was asked to open.
struct Phone(Mutex<Vec<(String, Value)>>);
impl pine_hal::host::Platform for Phone {
    fn name(&self) -> &str { "test phone" }
    fn call(&self, method: &str, args: Value) -> pine_hal::Result<Value> {
        self.0.lock().unwrap().push((method.to_string(), args));
        Ok(json!({ "opened": true, "items": [], "enabled": false }))
    }
}

/// The end of the page, where Joy's chat is.
fn tail(html: &str) -> String { html.chars().rev().take(1500).collect::<Vec<_>>().into_iter().rev().collect() }

#[test]
fn joy_sends_an_email_after_a_tap() {
    std::env::set_var("PINEOS_HAL", "sim");
    let dir = std::env::temp_dir().join(format!("pine-mobile-mail-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let rt = pine_mobile::start(None, Some(dir.clone()));
    let act = |a: Value| rt.ui_action(&a.to_string());
    let pc = Arc::new(Mutex::new(Pc::default()));
    let addr = fake_gateway(pc.clone());
    act(json!({ "type": "joy_connect", "url": addr, "key": "jc_test", "model": "joy-ai" }));
    assert!(pine_mobile::joy::JoyConfig::load().connected());
    let phone = Arc::new(Phone(Mutex::new(vec![])));
    pine_hal::host::install(phone.clone());
    let emails = || phone.0.lock().unwrap().iter().filter(|(m, _)| m == "intent.email").map(|(_, a)| a.clone()).collect::<Vec<_>>();
    act(json!({ "type": "open_joy" }));

    // The key may not send for the owner: the mail app opens, as before.
    let html = act(json!({ "type": "ask", "text": "email sam@example.com about the flower order" }));
    assert_eq!(emails().len(), 1, "{}", tail(&html));
    assert!(html.contains("ready in your mail app") && !html.contains("Send it"), "{}", tail(&html));
    assert!(html.contains("I could send it for you myself") && html.contains("API Gateway page"), "Joy says which switch is off: {}", tail(&html));
    assert!(pc.lock().unwrap().sent.is_empty());

    // The owner turned it on for this phone: Joy shows the email, and nothing goes out yet.
    pc.lock().unwrap().allowed = true;
    let html = act(json!({ "type": "ask", "text": "email sam@example.com about the flower order" }));
    assert!(html.contains("Email to sam@example.com") && html.contains("From owner@example.com") && html.contains("Send it") && html.contains("Open in mail app") && html.contains("Not now"), "{}", tail(&html));
    assert!(html.contains("the flower order is ready for pickup"), "{}", tail(&html));
    assert_eq!(emails().len(), 1, "the mail app is not opened when Joy can send it");
    assert!(pc.lock().unwrap().sent.is_empty(), "nothing is sent before the tap");

    // Not now: the card goes and nothing is sent.
    let mail = json!({ "to": "sam@example.com", "subject": "The flower order", "body": "Hi Sam, the flower order is ready for pickup. Thanks!" });
    let with = |kind: &str| { let mut m = mail.clone(); m["type"] = json!(kind); m };
    let html = act(with("mail_drop"));
    assert!(!html.contains("Send it") && html.contains("didn&#x27;t send it") || html.contains("didn't send it") || html.contains("didn&#39;t send it"), "{}", tail(&html));
    assert!(pc.lock().unwrap().sent.is_empty());

    // Send it: the PC sends exactly what was on the card, once.
    act(json!({ "type": "ask", "text": "email sam@example.com about the flower order" }));
    let html = act(with("mail_send"));
    let sent = pc.lock().unwrap().sent.clone();
    assert_eq!(sent.len(), 1, "{}", tail(&html));
    assert_eq!((sent[0]["to"].as_str(), sent[0]["subject"].as_str(), sent[0]["body"].as_str()), (mail["to"].as_str(), mail["subject"].as_str(), mail["body"].as_str()));
    assert!(html.contains("Sent to sam@example.com.") && !html.contains("Send it"), "{}", tail(&html));

    // Open in mail app: hands the same email to the phone's mail app instead.
    act(json!({ "type": "ask", "text": "email sam@example.com about the flower order" }));
    let html = act(with("mail_open"));
    assert_eq!(emails().len(), 2);
    assert_eq!(emails()[1]["to"], "sam@example.com");
    assert!(!html.contains("Send it"), "{}", tail(&html));
    assert_eq!(pc.lock().unwrap().sent.len(), 1);

    // The PC takes the switch away again: a tap on an old card sends nothing and says why.
    act(json!({ "type": "ask", "text": "email sam@example.com about the flower order" }));
    pc.lock().unwrap().allowed = false;
    let html = act(with("mail_send"));
    assert!(html.contains("That didn") && html.contains("API Gateway page") && html.contains("Send it"), "{}", tail(&html));
    assert_eq!(pc.lock().unwrap().sent.len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}
