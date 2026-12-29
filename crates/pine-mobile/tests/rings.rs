//! Alarms and timers are handed to the phone app to ring, so they sound with the
//! screen off too: once per change, and taken back when they are cancelled or paused.
use pine_hal::host::Platform;
use pine_mobile::start;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

struct FakePhone(Mutex<Vec<Value>>);

impl Platform for FakePhone {
    fn name(&self) -> &str { "android" }
    fn call(&self, method: &str, args: Value) -> pine_mobile::Result<Value> {
        if method == "clock.rings" { self.0.lock().unwrap().push(args["items"].clone()) }
        Ok(if method == "phone.state" { json!({ "state": "idle" }) } else { Value::Null })
    }
}

#[test]
fn the_phone_is_told_what_to_ring() {
    let dir = std::env::temp_dir().join(format!("pine-rings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::env::set_var("PINEOS_CHAT_NET", "off");
    let phone = Arc::new(FakePhone(Default::default()));
    let rt = start(Some(phone.clone()), Some(dir));
    let call = |m: &str, p: Value| serde_json::to_value(rt.call("clock", m, p)).unwrap()["result"].clone();
    let told = || std::mem::take(&mut *phone.0.lock().unwrap());
    let now = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;

    call("list", Value::Null);
    assert_eq!(told(), [json!([])], "at start the phone forgets rings Joy no longer has");

    let id = call("timer", json!({ "seconds": 60, "label": "Tea" }))["id"].clone();
    let t = told();
    assert_eq!(t.len(), 1);
    assert_eq!((&t[0][0]["id"], &t[0][0]["kind"], &t[0][0]["title"], &t[0][0]["body"]), (&id, &json!("timer"), &json!("Tea"), &json!("Your 1 min timer is done.")));
    let left = t[0][0]["at"].as_i64().unwrap() - now();
    assert!((55_000..=60_000).contains(&left), "{left}");

    call("list", Value::Null);
    assert!(told().is_empty(), "nothing changed, nothing said");

    call("pause", json!({ "id": id }));
    assert_eq!(told(), [json!([])], "a paused timer doesn't ring");
    call("resume", json!({ "id": id }));
    assert_eq!(told()[0][0]["id"], id);

    let alarm = call("alarm", json!({ "time": "7:30am", "days": "every day" }))["id"].clone();
    let t = told();
    assert_eq!(t[0].as_array().unwrap().len(), 2);
    assert_eq!((&t[0][0]["id"], &t[0][1]["id"]), (&id, &alarm), "soonest first");
    assert_eq!(t[0][1]["body"], "Alarm · 7:30 AM");

    call("toggle", json!({ "id": alarm }));
    assert_eq!(told()[0].as_array().unwrap().len(), 1, "an alarm that is off doesn't ring");
    call("cancel", json!({ "id": id }));
    assert_eq!(told(), [json!([])]);

    // Timers Joy sets herself go the same way.
    rt.ui_action(&json!({ "type": "ask", "text": "set a timer for 5 minutes" }).to_string());
    assert_eq!(told().last().unwrap()[0]["kind"], "timer");

    // A calendar event joins the list, and leaves it when deleted.
    let t = chrono::Local::now() + chrono::Duration::hours(3);
    let ev = serde_json::to_value(rt.call("calendar", "add", json!({ "title": "Dentist", "date": t.format("%Y-%m-%d").to_string(), "time": t.format("%H:%M").to_string() }))).unwrap()["result"]["id"].clone();
    let l = told().pop().unwrap();
    assert!(l.as_array().unwrap().iter().any(|r| r["kind"] == "event" && r["id"] == ev && r["title"] == "Dentist"), "{l}");
    rt.call("calendar", "delete", json!({ "id": ev }));
    assert!(told().pop().unwrap().as_array().unwrap().iter().all(|r| r["kind"] != "event"));
}

/// Calendar events ring ten minutes before, through the phone, like alarms: with Joy closed too.
#[test]
fn calendar_reminders_ring_through_the_phone() {
    let mut c = pine_apps::calendar::Calendar::default();
    let now = chrono::Local::now();
    let at = |mins: i64| { let t = now + chrono::Duration::minutes(mins); json!({ "date": t.format("%Y-%m-%d").to_string(), "time": t.format("%H:%M").to_string() }) };
    let add = |c: &mut pine_apps::calendar::Calendar, title: &str, mins: i64, place: &str| {
        let mut a = at(mins); a["title"] = json!(title); a["place"] = json!(place);
        c.handle("add", &a).unwrap().0["id"].as_u64().unwrap()
    };
    let dentist = add(&mut c, "Dentist", 90, "Main St");
    add(&mut c, "Starting soon", 5, "");
    add(&mut c, "Next month", 40 * 24 * 60, "");
    c.handle("add", &json!({ "title": "Birthday", "date": at(24 * 60)["date"] })).unwrap();
    let r = c.rings(now.timestamp_millis());
    assert_eq!(r.len(), 1, "only a timed event whose reminder is still to come, soon: {r:?}");
    assert_eq!((r[0].id, r[0].kind.as_str(), r[0].title.as_str()), (dentist, "event", "Dentist"));
    assert!(r[0].body.starts_with("Starts at ") && r[0].body.ends_with(" · Main St"), "{}", r[0].body);
    let early = r[0].at - now.timestamp_millis();
    assert!((79 * 60_000..=80 * 60_000).contains(&early), "ten minutes before: {early}");
    // Once Joy has said it herself, the phone isn't asked to.
    c.due(r[0].at + 1_000);
    assert!(c.rings(now.timestamp_millis()).is_empty());
    // Deleted events go from the list.
    let id = add(&mut c, "Call Sam", 120, "");
    assert_eq!(c.rings(now.timestamp_millis()).len(), 1);
    c.handle("delete", &json!({ "id": id })).unwrap();
    assert!(c.rings(now.timestamp_millis()).is_empty());
}
