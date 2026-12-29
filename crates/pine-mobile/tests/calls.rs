//! The Phone screen shows the phone's own call history and contacts, and a tap calls.
//! A fake phone stands in for Android's call log (AndroidPlatform.kt recentCalls).
use pine_hal::host::Platform;
use pine_mobile::start;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

struct FakePhone { phone_app: Mutex<Option<bool>>, calls: Mutex<Result<Vec<Value>, String>>, asked: Mutex<Vec<i64>>, did: Mutex<Vec<(String, Value)>>, in_call: Mutex<bool> }

impl Platform for FakePhone {
    fn name(&self) -> &str { "android" }
    fn call(&self, method: &str, args: Value) -> pine_mobile::Result<Value> {
        Ok(match method {
            "calllog.recent" => {
                let since = args["since"].as_i64().unwrap();
                self.asked.lock().unwrap().push(since);
                json!(self.calls.lock().unwrap().clone()?.into_iter().filter(|c| c["at"].as_i64().unwrap() > since).collect::<Vec<_>>())
            }
            "phone.dial" | "phone.hangup" => { *self.in_call.lock().unwrap() = method == "phone.dial"; self.did.lock().unwrap().push((method.into(), args)); Value::Null }
            "phone.app" => match *self.phone_app.lock().unwrap() { Some(joy) => json!({ "joy": joy, "can": true }), None => json!({ "joy": false, "can": false }) },
            "settings.open" | "phone.show" | "phone.app.ask" => { self.did.lock().unwrap().push((method.into(), args)); Value::Null }
            "phone.state" => if *self.in_call.lock().unwrap() { json!({ "state": "active", "number": "+15550100077", "incoming": true, "since": 1_700_000_000_000i64 }) } else { json!({ "state": "idle" }) },
            _ => Value::Null,
        })
    }
}

/// The open page's part of the screen; empty on the home screen.
fn page(html: &str) -> &str { html.find("<section class=\"p-page\"").map_or("", |i| &html[i..]) }

#[test]
fn recent_calls_and_contacts_show_and_a_tap_calls() {
    let dir = std::env::temp_dir().join(format!("pine-calls-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::env::set_var("PINEOS_CHAT_NET", "off");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let day = 24 * 3_600_000;
    let call = |id: u32, number: &str, name: &str, dir: &str, at: i64, secs: u32| json!({ "id": format!("android-{id}"), "number": number, "name": name, "direction": dir, "at": at, "secs": secs });
    let phone = Arc::new(FakePhone { calls: Mutex::new(Err("no permission".into())), asked: Default::default(), did: Default::default(), in_call: Default::default(), phone_app: Default::default() });
    let rt = start(Some(phone.clone()), Some(dir));
    let bus = |s: &str, m: &str, a: Value| serde_json::to_value(rt.call(s, m, a)).unwrap()["result"].clone();
    let ui = |v: Value| pine_mobile::runtime().unwrap().ui_action(&v.to_string());
    let tap = |m: &str, a: Value| ui(json!({ "type": "app_call", "method": m, "args": a }));
    let calls = |rt: &pine_mobile::Runtime| serde_json::to_value(rt.call("log", "list", json!({ "kind": "call" }))).unwrap()["result"].as_array().unwrap().len();

    // Not allowed to see calls yet: it says so, with the way to allow it.
    let html = ui(json!({ "type": "open", "app": "phone" }));
    assert!(html.contains("allow Call logs"), "says why there are no calls: {}", &html[html.find("p-page-body").unwrap_or(0)..]);
    tap("phone.allow", json!({}));
    assert_eq!(phone.did.lock().unwrap().pop().unwrap(), ("settings.open".into(), json!({ "page": "joy" })));

    // Allowed: weeks of calls come in, with names from Contacts.
    *phone.calls.lock().unwrap() = Ok(vec![
        call(1, "+15550100001", "", "in", now - 40 * day, 125),
        call(2, "+15550100002", "Dentist", "out", now - 2 * day, 0),
        call(3, "+15550100001", "", "missed", now - 60_000, 0),
    ]);
    bus("contacts", "add", json!({ "name": "Mom", "phone": "(555) 010-0001" }));
    ui(json!({ "type": "back" }));
    let html = ui(json!({ "type": "open", "app": "phone" }));
    assert!(!html.contains("allow Call logs"));
    let (missed, dentist, old) = (html.find("Missed").unwrap(), html.find("Dentist").unwrap(), html.find("2 min").unwrap());
    assert!(missed < dentist && dentist < old, "newest first");
    assert!(html.contains("Call Mom") && html.contains("Text Dentist"));
    assert_eq!(calls(&rt), 3);

    // The next look starts a little before the newest call, and adds nothing twice.
    ui(json!({ "type": "open", "app": "phone" }));
    assert_eq!(*phone.asked.lock().unwrap().last().unwrap(), now - 60_000 - 6 * 3_600_000);
    assert_eq!(calls(&rt), 3);

    // Contacts: find someone, tap, and the call starts. Hanging up goes back there.
    bus("contacts", "add", json!({ "name": "Zed", "phone": "555-010-0077" }));
    assert!(tap("phone.tab", json!({ "tab": "contacts" })).contains("Call Zed"));
    let html = tap("phone.find", json!({ "query": "ze", "ui": true }));
    assert!(html.contains("Call Zed") && !html.contains("Call Mom"));
    let html = tap("phone.dial", json!({ "number": "555-010-0077" }));
    assert_eq!(phone.did.lock().unwrap().last().unwrap(), &("phone.dial".into(), json!({ "number": "555-010-0077" })));
    assert!(html.contains("In call") && html.contains(">End<"));
    let html = ui(json!({ "type": "hangup" }));
    assert!(html.contains("Call Zed") && !html.contains(">End<"));

    // A call on, wherever the owner is in Joy: a bar says who with, goes to it, and ends it.
    std::thread::sleep(std::time::Duration::from_millis(2_600));
    ui(json!({ "type": "home" }));
    *phone.in_call.lock().unwrap() = true;
    for at in ["notes", "messages"] {
        let html = ui(json!({ "type": "open", "app": at }));
        assert!(page(&html).contains("class=\"p-callbar") && html.contains("<b>Zed</b>") && html.contains("data-since=\"1700000000000\""), "the call shows in {at}");
    }
    let html = ui(json!({ "type": "open", "app": "phone" }));
    assert!(html.contains("p-oncall") && html.contains("<h3>Zed</h3>") && !page(&html).contains("class=\"p-callbar"), "Phone is the call itself");
    tap("phone.show", json!({}));
    assert_eq!(phone.did.lock().unwrap().last().unwrap().0, "phone.show");
    // The phone's Home button closes it all; the bar stays, and End there leaves you where you were.
    let html = ui(json!({ "type": "home" }));
    assert!(page(&html).is_empty() && html.contains("class=\"p-callbar"));
    // The call log has it a moment later, without opening Phone again.
    phone.calls.lock().unwrap().as_mut().unwrap().push(call(4, "+15550100077", "", "in", now, 61));
    let html = tap("phone.hangup", json!({}));
    assert!(!html.contains("class=\"p-callbar") && page(&html).is_empty());
    assert_eq!(calls(&rt), 4, "and the ended call is in Recents at once");

    // A call ended from the other side: End goes away by itself.
    tap("phone.dial", json!({ "number": "555-010-0077" }));
    *phone.in_call.lock().unwrap() = false;
    assert!(!ui(json!({ "type": "refresh" })).contains(">End<"));

    // Joy can be the phone app and isn't: the Phone screen offers it, Android asks, and then it's gone.
    assert!(!ui(json!({ "type": "open", "app": "phone" })).contains("Make Joy my phone app"), "a tablet has no phone app to be");
    *phone.phone_app.lock().unwrap() = Some(false);
    assert!(ui(json!({ "type": "refresh" })).contains("Make Joy my phone app") || ui(json!({ "type": "open", "app": "phone" })).contains("Make Joy my phone app"));
    tap("phone.setup", json!({}));
    assert_eq!(phone.did.lock().unwrap().last().unwrap().0, "phone.app.ask");
    *phone.phone_app.lock().unwrap() = Some(true);
    assert!(!ui(json!({ "type": "open", "app": "phone" })).contains("Make Joy my phone app"));
    // "Not now" is remembered.
    *phone.phone_app.lock().unwrap() = Some(false);
    assert!(!tap("phone.later", json!({})).contains("Make Joy my phone app"));
    ui(json!({ "type": "back" }));
    assert!(!ui(json!({ "type": "open", "app": "phone" })).contains("Make Joy my phone app"));
    for m in ["setup", "later"] { assert!(pine_agent::link::refused("phone", m), "the PC can't {m}") }

    // Text from the Phone screen opens that conversation; + adds a contact.
    let html = tap("phone.text", json!({ "to": "555-010-0077" }));
    assert!(html.contains("Zed") && html.contains("<h2>Messages"), "the text to Zed is open");
    ui(json!({ "type": "back" }));
    ui(json!({ "type": "back" }));
    ui(json!({ "type": "open", "app": "phone" }));
    assert!(tap("phone.new", json!({})).contains("ct-name"));
}
