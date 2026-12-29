//! Tapping one of the phone's notifications: Android opens the notification itself, and
//! when that has nothing to open, its app.
use pine_hal::host::Platform;
use pine_mobile::start;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

struct FakePhone(Mutex<Vec<(String, Value)>>);

impl Platform for FakePhone {
    fn name(&self) -> &str { "android" }
    fn call(&self, method: &str, args: Value) -> pine_mobile::Result<Value> {
        Ok(match method {
            "notifications.list" => json!({ "enabled": true, "connected": true, "items": [
                { "key": "k-mom", "app": "Messages", "package": "com.chat", "title": "Mom", "text": "Dinner?", "category": "msg" },
                { "key": "k-shop", "app": "Shop", "package": "com.shop", "title": "Sale", "text": "Ends tonight" },
            ] }),
            "notifications.open" | "notifications.dismiss" | "apps.open" => {
                self.0.lock().unwrap().push((method.into(), args.clone()));
                if args["key"] == "k-shop" { return Err("That notification has nothing to open.".into()) }
                Value::Null
            }
            "phone.state" => json!({ "state": "idle" }),
            _ => Value::Null,
        })
    }
}

#[test]
fn a_tap_opens_the_notification_or_else_its_app() {
    let dir = std::env::temp_dir().join(format!("pine-notes-open-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::env::set_var("PINEOS_CHAT_NET", "off");
    let phone = Arc::new(FakePhone(Default::default()));
    let _rt = start(Some(phone.clone()), Some(dir));
    let ui = |v: Value| pine_mobile::runtime().unwrap().ui_action(&v.to_string());
    let did = || std::mem::take(&mut *phone.0.lock().unwrap());

    ui(json!({ "type": "refresh" }));
    ui(json!({ "type": "note_open", "key": "k-mom" }));
    assert_eq!(did(), [("notifications.open".into(), json!({ "key": "k-mom" }))]);
    ui(json!({ "type": "note_open", "key": "k-shop" }));
    assert_eq!(did(), [("notifications.open".into(), json!({ "key": "k-shop" })), ("apps.open".into(), json!({ "package": "com.shop" }))]);
    let html = ui(json!({ "type": "note_open", "key": "k-gone" }));
    assert!(did().is_empty() && html.contains("gone already"), "says so when it has gone");

    // Taken off the home screen: Android is told which one, and its card stays away while Android clears it.
    let card = |html: &str, title: &str| html.contains(&format!("<b>{title}</b><button class=\"p-x\""));
    let html = ui(json!({ "type": "refresh" }));
    assert!(card(&html, "Mom") && card(&html, "Sale"), "both on the home screen");
    let id: u64 = html.split("data-id=\"").nth(1).unwrap().split('"').next().unwrap().parse().unwrap();
    let html = ui(json!({ "type": "dismiss", "id": id }));
    assert_eq!(did(), [("notifications.dismiss".into(), json!({ "key": "k-mom" }))]);
    assert!(!card(&html, "Mom") && card(&html, "Sale"), "only that one goes");
}
