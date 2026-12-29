//! "What Joy did": every action Joy took on the phone, newest first, with Undo
//! where the action can be taken back (a note, event, alarm or timer Joy made,
//! an app Joy put on the home screen). Kept in `joy-activity.json`.
//!
//! Only Joy's own actions are listed: the agent's tool calls that ran. What the
//! owner did with their own taps isn't. Look-ups (battery, weather, reading a
//! note) change nothing, so they aren't listed either.
use pine_agent::ToolCall;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// The most entries kept; older ones drop off.
const KEEP: usize = 200;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub id: u64,
    /// When, in ms since 1970.
    pub at: i64,
    /// The tool, e.g. "notes.add".
    pub tool: String,
    /// In words: "add a note".
    pub what: String,
    /// The call that takes it back, when there is one.
    #[serde(default)]
    pub undo: Option<ToolCall>,
    #[serde(default)]
    pub undone: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Activity { pub next: u64, pub items: Vec<Entry> }

/// Tools that only read or look: not worth listing.
fn looks_only(tool: &str) -> bool {
    let m = tool.rsplit('.').next().unwrap_or("");
    matches!(m, "list" | "search" | "find" | "read" | "now" | "today" | "upcoming" | "catalog" | "inbox" | "scan"
        | "battery" | "eval" | "calls" | "get" | "plan" | "plans" | "sim" | "network" | "transcript" | "look" | "state"
        | "recall" | "show" | "status" | "setup" | "scroll" | "back")
}

/// The call that takes `call` back, given what it returned.
pub fn undo_for(call: &ToolCall, result: &Value) -> Option<ToolCall> {
    let id = result["id"].as_u64();
    let back = |name: &str, args: Value| Some(ToolCall { name: name.into(), args });
    match call.name.as_str() {
        "notes.add" => back("notes.delete", json!({ "id": id? })),
        "calendar.add" => back("calendar.delete", json!({ "id": id? })),
        "clock.alarm" | "clock.timer" => back("clock.cancel", json!({ "id": id? })),
        "store.install" if result["in_store"] != true && result["already"] != true => back("store.remove", json!({ "app": call.args["app"].as_str()? })),
        "memory.remember" | "memory.here" if result["already"] != true => back("memory.forget", json!({ "id": id? })),
        "routines.add" => back("routines.remove", json!({ "id": id? })),
        "autopilot.on" => back("autopilot.off", json!({})),
        "hands.allow" => back("hands.forbid", json!({ "app": result["package"].as_str()? })),
        // Contacts: "add" may hand back a contact that was already there, so
        // deleting it could take away more than Joy added. No Undo.
        _ => None,
    }
}

/// A short "what Joy did", from the tool name and its main argument.
pub fn say(call: &ToolCall) -> String {
    let a = &call.args;
    let s = |k: &str| a[k].as_str().map(str::trim).filter(|v| !v.is_empty()).map(|v| {
        let v: String = v.chars().take(60).collect();
        v
    });
    let or = |k: &str, alt: &str| s(k).unwrap_or_else(|| alt.to_string());
    match call.name.as_str() {
        "phone.dial" => format!("Called {}", or("number", "someone")),
        "phone.hangup" => "Ended a call".into(),
        "phone.answer" => "Answered a call".into(),
        "sms.send" => format!("Texted {}", or("to", "someone")),
        "notes.add" => format!("Added a note: {}", s("title").or_else(|| s("body")).unwrap_or_default()),
        "notes.append" => format!("Added \"{}\" to {}", or("text", "a line"), or("query", "a note")),
        "notes.delete" => format!("Deleted the note {}", or("query", "")),
        "clock.alarm" => format!("Set an alarm for {}", or("time", "later")),
        "clock.timer" => format!("Started a {} timer", or("duration", "")),
        "clock.cancel" => format!("Cancelled {}", or("what", "a timer or alarm")),
        "calendar.add" => format!("Added {} to the calendar", or("title", "an event")),
        "calendar.delete" => format!("Deleted {} from the calendar", or("title", "an event")),
        "contacts.add" => format!("Saved {} in Contacts", or("name", "a contact")),
        "contacts.delete" => format!("Deleted {} from Contacts", or("name", "a contact")),
        "browser.open" => format!("Opened {}", or("url", "a web page")),
        "store.launch" | "store.run" => format!("Opened {}", or("app", "an app")),
        "store.install" => format!("Put {} on the home screen", or("app", "an app")),
        "store.remove" => format!("Took {} off the home screen", or("app", "an app")),
        "pc.do" => format!("Asked your PC: {}", or("task", "a job")),
        "later.save" => format!("Saved for your PC: {}", or("text", "a job")),
        "later.drop" => "Took saved jobs off the list".into(),
        "weather.place" => format!("Set home for weather to {}", or("name", "")),
        "wifi.connect" => format!("Joined Wi-Fi {}", or("ssid", "")),
        "screen.tap" => format!("Tapped {}", s("text").map(|t| format!("\"{t}\"")).unwrap_or_else(|| format!("item {}", a["item"])) ),
        "screen.type" => format!("Typed \"{}\"", or("text", "")),
        "hands.allow" => format!("Can now use {} for you", or("app", "an app")),
        "hands.forbid" => format!("Stopped using {} for you", or("app", "an app")),
        "memory.remember" => format!("Remembered about {}: {}", or("name", "you"), or("fact", "")),
        "memory.here" => format!("Saved this spot as {}", or("name", "a place")),
        "memory.forget" => format!("Forgot {}", s("query").unwrap_or_else(|| "one thing".into())),
        "routines.add" => format!("Set up: {} {}", or("when", ""), or("do", "")),
        "autopilot.on" => "Turned on autopilot".into(),
        "autopilot.off" => "Turned off autopilot".into(),
        "autopilot.reply" => match a["kind"].as_str() {
            Some("call") => format!("Autopilot texted {} back after a call", or("answered", "someone")),
            Some("email") => format!("Autopilot answered an email from {}", or("answered", "someone")),
            _ => format!("Autopilot answered {}", or("answered", "someone")),
        },
        "routines.remove" => format!("Removed the routine {}", or("name", "")),
        "carrier.topup" => format!("Bought {} GB of extra data", a["gb"]),
        "carrier.change" => format!("Moved Joy Wireless to the {} plan", or("plan", "new")),
        n => {
            let (app, verb) = n.split_once('.').unwrap_or((n, ""));
            let mut app = app.to_string();
            if let Some(c) = app.get_mut(0..1) { c.make_ascii_uppercase() }
            let thing = s("title").or_else(|| s("query")).or_else(|| s("name")).map(|t| format!(": {t}")).unwrap_or_default();
            format!("{app} {}{thing}", verb.replace('_', " "))
        }
    }
}

impl Activity {
    /// Note one action Joy took. Look-ups and failures aren't noted.
    pub fn note(&mut self, call: &ToolCall, result: &Result<Value, String>) -> bool {
        let Ok(v) = result else { return false };
        if looks_only(&call.name) || v.get("error").is_some() { return false }
        self.next += 1;
        self.items.insert(0, Entry { id: self.next, at: pine_apps::store::now_ms(), tool: call.name.clone(), what: if v["in_store"] == true { format!("Showed {} in the app store", v["app"].as_str().unwrap_or("an app")) } else { say(call) }, undo: undo_for(call, v), undone: false });
        self.items.truncate(KEEP);
        true
    }

    /// The Undo call for entry `id`, marking it undone. `None` if it can't be undone (or was).
    pub fn take_undo(&mut self, id: u64) -> Result<ToolCall, String> {
        let e = self.items.iter_mut().find(|e| e.id == id).ok_or("That's no longer in the list.")?;
        if e.undone { return Err("That was already undone.".into()) }
        let c = e.undo.clone().ok_or("That can't be undone from here.")?;
        e.undone = true;
        Ok(c)
    }

    /// Undo didn't work: offer it again.
    pub fn put_back(&mut self, id: u64) { if let Some(e) = self.items.iter_mut().find(|e| e.id == id) { e.undone = false } }

    pub fn list(&self, limit: usize) -> Value {
        json!(self.items.iter().take(limit).map(|e| json!({
            "id": e.id, "at": e.at, "tool": e.tool, "what": e.what, "can_undo": e.undo.is_some() && !e.undone, "undone": e.undone,
        })).collect::<Vec<_>>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn c(name: &str, args: Value) -> ToolCall { ToolCall { name: name.into(), args } }

    #[test]
    fn notes_joy_made_can_be_taken_back() {
        let mut a = Activity::default();
        assert!(a.note(&c("notes.add", json!({ "body": "milk" })), &Ok(json!({ "id": 7, "title": "milk" }))));
        let l = a.list(10);
        assert_eq!(l[0]["what"], "Added a note: milk");
        assert_eq!(l[0]["can_undo"], true);
        let id = l[0]["id"].as_u64().unwrap();
        assert_eq!(a.take_undo(id).unwrap(), c("notes.delete", json!({ "id": 7 })));
        assert!(a.take_undo(id).is_err(), "only once");
        assert_eq!(a.list(10)[0]["undone"], true);
    }

    #[test]
    fn look_ups_and_failures_are_not_listed() {
        let mut a = Activity::default();
        assert!(!a.note(&c("power.battery", json!({})), &Ok(json!({ "percent": 80 }))));
        assert!(!a.note(&c("notes.search", json!({ "query": "x" })), &Ok(json!([]))));
        assert!(!a.note(&c("sms.send", json!({ "to": "Sam" })), &Err("no signal".into())));
        assert!(!a.note(&c("sms.send", json!({ "to": "Sam" })), &Ok(json!({ "error": "denied" }))));
        assert!(a.items.is_empty());
    }

    #[test]
    fn calls_and_texts_are_listed_without_undo() {
        let mut a = Activity::default();
        a.note(&c("sms.send", json!({ "to": "Mom", "body": "late" })), &Ok(json!(null)));
        let l = a.list(10);
        assert_eq!(l[0]["what"], "Texted Mom");
        assert_eq!(l[0]["can_undo"], false);
        assert!(a.take_undo(l[0]["id"].as_u64().unwrap()).is_err());
    }

    #[test]
    fn newest_first_and_capped() {
        let mut a = Activity::default();
        for i in 0..(KEEP + 5) { a.note(&c("clock.timer", json!({ "duration": format!("{i} minutes") })), &Ok(json!({ "id": i }))); }
        assert_eq!(a.items.len(), KEEP);
        assert_eq!(a.items[0].what, format!("Started a {} minutes timer", KEEP + 4));
        assert_eq!(a.items[0].undo, Some(c("clock.cancel", json!({ "id": KEEP + 4 }))));
    }

    #[test]
    fn contacts_added_have_no_undo() {
        assert_eq!(undo_for(&c("contacts.add", json!({ "name": "Sam" })), &json!({ "id": 3 })), None);
        assert_eq!(undo_for(&c("store.install", json!({ "app": "Maps" })), &json!({})), Some(c("store.remove", json!({ "app": "Maps" }))));
    }
}
