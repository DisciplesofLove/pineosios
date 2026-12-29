//! The app flow end to end, with a fake phone OS standing in for Kotlin/Swift.
use pine_hal::host::Platform;
use pine_mobile::{start, ui::UiAction};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct FakePhone { log: Mutex<Vec<String>>, in_call: Mutex<bool> }

impl Platform for FakePhone {
    fn name(&self) -> &str { "android" }
    fn call(&self, method: &str, args: Value) -> pine_mobile::Result<Value> {
        self.log.lock().unwrap().push(format!("{method} {args}"));
        Ok(match method {
            "phone.dial" => { *self.in_call.lock().unwrap() = true; Value::Null }
            "phone.hangup" => { *self.in_call.lock().unwrap() = false; Value::Null }
            "phone.state" => json!({ "state": if *self.in_call.lock().unwrap() { "active" } else { "idle" } }),
            "sms.inbox" => return Err("Reading texts needs PineOS to be your default SMS app.".into()),
            "wifi.scan" => json!([{ "ssid": "HomeNet", "signal": 80, "secure": true }]),
            "wifi.current" => json!({ "connected": "HomeNet" }),
            "power.battery" => json!({ "percent": 64, "charging": false }),
            _ => Value::Null,
        })
    }
}

fn act(a: &str) -> String { pine_mobile::runtime().unwrap().ui_action(a) }

#[test]
fn app_flow_on_a_host_phone() {
    let phone = Arc::new(FakePhone::default());
    let rt = start(Some(phone.clone()), Some(std::env::temp_dir().join("pine-mobile-test")));

    // Bus calls reach the phone OS.
    let info = serde_json::to_value(rt.call("system", "info", Value::Null)).unwrap();
    assert_eq!(info["result"]["hardware"], "android");
    let page = rt.ui_page();
    assert!(page.contains("Ask Joy anything") && page.contains("64%") && page.contains("pine.render"));

    // Joy texts with confirmation, through the phone OS.
    act(r#"{"type":"open_joy"}"#);
    let html = act(r#"{"type":"ask","text":"text +15551234 running late"}"#);
    assert!(html.contains("Yes, do it"), "asks before texting");
    assert!(!phone.log.lock().unwrap().iter().any(|l| l.starts_with("sms.send")));
    act(r#"{"type":"confirm","yes":true}"#);
    assert!(phone.log.lock().unwrap().iter().any(|l| l == r#"sms.send {"body":"running late","to":"+15551234"}"#));

    // What Joy did: the text is listed (no Undo for a text); a timer Joy starts can be taken back.
    let list = |rt: &pine_mobile::Runtime| serde_json::to_value(rt.call("activity", "list", Value::Null)).unwrap()["result"].clone();
    assert_eq!(list(rt)[0]["what"], "Texted +15551234");
    assert_eq!(list(rt)[0]["can_undo"], false);
    act(r#"{"type":"ask","text":"set a timer for 5 minutes"}"#);
    let l = list(rt);
    assert_eq!(l[0]["what"], "Started a 5 minutes timer", "{l}");
    assert_eq!(l[0]["can_undo"], true);
    let timers = |rt: &pine_mobile::Runtime| serde_json::to_value(rt.call("clock", "list", Value::Null)).unwrap()["result"]["timers"].as_array().map_or(0, Vec::len);
    let before = timers(rt);
    act(r#"{"type":"open","app":"settings"}"#);
    let html = rt.ui_page();
    assert!(html.contains("What Joy did") && html.contains("joy_undo"), "Settings lists it with Undo");
    act(&format!(r#"{{"type":"joy_undo","id":{}}}"#, l[0]["id"]));
    assert_eq!(timers(rt), before - 1, "Undo cancelled the timer");
    assert_eq!(list(rt)[0]["undone"], true);
    act(r#"{"type":"back"}"#);
    act(r#"{"type":"open_joy"}"#);

    // Dialer.
    act(r#"{"type":"back"}"#);
    let html = act(r#"{"type":"dial","number":"+15550199"}"#);
    assert!(html.contains("End"), "in-call screen");
    let html = act(r#"{"type":"hangup"}"#);
    assert!(html.contains("Enter a number"));

    // Messages opens even when the phone OS won't hand over texts: Joy chats need no SMS.
    act(r#"{"type":"back"}"#);
    let html = act(r#"{"type":"open","app":"messages"}"#);
    assert!(html.contains("running late") && html.contains("My Joy code"), "the text Joy sent is a thread");

    // Settings shows the phone's Wi-Fi.
    let html = act(r#"{"type":"open","app":"settings"}"#);
    assert!(html.contains("HomeNet") && html.contains("Connected"));

    // Notifications: Joy posts a reminder, the user dismisses it.
    act(r#"{"type":"back"}"#);
    act(r#"{"type":"open_joy"}"#);
    act(r#"{"type":"ask","text":"remind me to water the plants"}"#);
    let html = act(r#"{"type":"back"}"#);
    assert!(html.contains("water the plants"));
    let id = html.split("data-id=\"").nth(1).and_then(|h| h.split('"').next()).expect("its card");
    let html = act(&format!(r#"{{"type":"dismiss","id":{id}}}"#));
    assert!(!html.contains("water the plants"));

    // Unknown actions don't crash the shell.
    assert!(act(r#"{"type":"fly"}"#).contains("bad action"));
    let _ = UiAction::Refresh;
}
