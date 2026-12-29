//! Tapping an event in the calendar opens it, with what the phone's own calendar knows about it.
use pine_hal::host::Platform;
use serde_json::{json, Value};
use std::sync::Arc;

struct Phone;

impl Platform for Phone {
    fn name(&self) -> &str { "android" }
    fn call(&self, method: &str, args: Value) -> pine_mobile::Result<Value> {
        match method {
            "calendar.event" if args["ext"] == "7|2099-03-02" => Ok(json!({
                "until": "2099-03-02 11:00", "calendar": "Work", "repeats": "FREQ=WEEKLY;BYDAY=MO",
                "notes": "Agenda:<br>1. Budget<br>Join: <a href=\"https://meet.example.com/abc\">video call</a>",
                "guests": [{ "name": "Eli", "status": "going" }, { "name": "dana@example.com", "status": "" }],
            })),
            "calendar.event" => Err("no such event".into()),
            _ => Ok(Value::Null),
        }
    }
}

#[test]
fn a_tapped_event_shows_what_is_in_it() {
    let dir = std::env::temp_dir().join(format!("pine-mobile-calopen-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let rt = pine_mobile::start(Some(Arc::new(Phone)), Some(dir.clone()));
    let act = |a: Value| rt.ui_action(&a.to_string());
    rt.call("calendar", "sync", json!({ "from": "2099-01-01", "to": "2099-12-31", "events": [
        { "ext": "7|2099-03-02", "title": "Team meeting", "date": "2099-03-02", "time": "10:00", "place": "12 Elm Street" },
        { "ext": "8|2099-03-03", "title": "Gone from the phone", "date": "2099-03-03", "time": "" } ] }));
    act(json!({ "type": "open", "app": "calendar" }));
    let html = act(json!({ "type": "app_call", "method": "calendar.open", "args": { "id": 1 } }));
    if let Ok(to) = std::env::var("PINE_TEST_PAGE") { std::fs::write(to, &html).unwrap() }
    for want in ["Team meeting", "Monday, March 2, 2099", "10:00 AM to 11:00 AM", "Repeats every week", "12 Elm Street", "Eli", "going", "dana@example.com", "1. Budget", "https://meet.example.com/abc", "Calendar: Work", "Directions"] {
        assert!(html.contains(want), "missing {want}");
    }
    assert!(!html.contains("<br>1.") && !html.contains("&lt;br"), "the notes are words, not HTML");
    // Nothing of that is kept on disk.
    let kept = std::fs::read_to_string(dir.join("data").join("calendar.json")).unwrap();
    assert!(kept.contains("Team meeting") && !kept.contains("Budget") && !kept.contains("dana@"), "{kept}");
    // Back goes to the month; an event the phone can't tell more about still opens.
    let html = act(json!({ "type": "back" }));
    assert!(html.contains("a-cal-grid"));
    let html = act(json!({ "type": "app_call", "method": "calendar.open", "args": { "id": 2 } }));
    assert!(html.contains("Gone from the phone") && html.contains("All day") && !html.contains("Budget"));
    let _ = std::fs::remove_dir_all(&dir);
}
