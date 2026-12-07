//! Calls and texts, both ways, and call transcripts: the phone's own record,
//! which the phone link sends to JoyCreate (where calls and texts with CRM
//! contacts land on their timeline). The system service adds to it as
//! calls are made and texts come and go; `log.add` lets the Android/iOS app
//! hand over the OS's call log, and `log.transcript` keeps what was said on
//! a call (from a recorder or the person's own notes).
use crate::{arg_str, arg_u64, store::now_ms};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

const MAX: usize = 5000;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub id: String,
    /// sms, call or transcript.
    pub kind: String,
    /// in, out or missed.
    #[serde(default)] pub direction: String,
    #[serde(default)] pub number: String,
    #[serde(default)] pub name: String,
    #[serde(default)] pub body: String,
    /// Milliseconds since 1970.
    pub at: i64,
    #[serde(default)] pub secs: u64,
    /// For a transcript: the call it belongs to.
    #[serde(default)] pub call: String,
    #[serde(default)] pub summary: String,
    /// A call still going on (or ringing): not shared until it ends.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")] pub live: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Log { pub items: Vec<Entry>, next: u64 }

impl Log {
    /// Adds an entry (or nothing, when one with the same id is there). Returns its id.
    pub fn push(&mut self, mut e: Entry) -> String {
        if e.at == 0 { e.at = now_ms() }
        if e.id.is_empty() { self.next += 1; e.id = format!("{}-{}", e.at, self.next) }
        if self.items.iter().any(|x| x.id == e.id) { return e.id }
        let id = e.id.clone();
        self.items.push(e);
        if self.items.len() > MAX { let cut = self.items.len() - MAX; self.items.drain(..cut); }
        id
    }

    /// A text that arrived, kept once even if the modem shows it again.
    pub fn received_sms(&mut self, from: &str, body: &str, name: &str) -> bool {
        let id = format!("in-{:x}", hash(&format!("{from}\u{1}{body}")));
        if self.items.iter().any(|x| x.id == id) { return false }
        self.push(Entry { id, kind: "sms".into(), direction: "in".into(), number: from.into(), name: name.into(), body: body.into(), ..Default::default() });
        true
    }

    /// Changes one entry in place. False when there is no such entry.
    pub fn update(&mut self, id: &str, f: impl FnOnce(&mut Entry)) -> bool {
        match self.items.iter_mut().find(|x| x.id == id) { Some(e) => { f(e); true } None => false }
    }

    /// A call this phone dialled in the last minute that hasn't been matched yet.
    pub fn recent_out(&self, number: &str) -> Option<String> {
        let digits = |s: &str| -> String { s.chars().filter(char::is_ascii_digit).collect() };
        let n = digits(number);
        self.items.iter().rev().take(20).find(|e| e.kind == "call" && e.direction == "out" && e.secs == 0 && now_ms() - e.at < 60_000 && (n.is_empty() || digits(&e.number).ends_with(&n[n.len().saturating_sub(7)..]))).map(|e| e.id.clone())
    }

    /// The last call still without a length gets one (when it's hung up).
    pub fn call_ended(&mut self) {
        if let Some(c) = self.items.iter_mut().rev().find(|x| x.kind == "call" && x.secs == 0 && x.direction != "missed") {
            c.secs = ((now_ms() - c.at).max(0) / 1000) as u64;
            c.live = false;
        }
    }

    pub fn handle(&mut self, method: &str, a: &Value) -> Result<(Value, bool), String> {
        Ok(match method {
            "list" => {
                let kind = arg_str(a, "kind").unwrap_or("");
                let limit = arg_u64(a, "limit").unwrap_or(500) as usize;
                let finished = a.get("finished").and_then(Value::as_bool).unwrap_or(false);
                let q: String = arg_str(a, "number").unwrap_or("").chars().filter(char::is_ascii_digit).collect();
                let v: Vec<&Entry> = self.items.iter().rev()
                    .filter(|e| kind.is_empty() || e.kind == kind)
                    .filter(|e| !(finished && e.live))
                    .filter(|e| q.is_empty() || e.number.chars().filter(char::is_ascii_digit).collect::<String>().ends_with(&q))
                    .take(limit).collect();
                (json!(v), false)
            }
            "add" => {
                let kind = arg_str(a, "kind").unwrap_or("call");
                if !matches!(kind, "sms" | "call" | "transcript") { return Err("kind is sms, call or transcript".into()) }
                let e = Entry {
                    id: arg_str(a, "id").unwrap_or("").into(), kind: kind.into(), direction: arg_str(a, "direction").unwrap_or("in").into(),
                    number: arg_str(a, "number").unwrap_or("").into(), name: arg_str(a, "name").unwrap_or("").into(), body: arg_str(a, "body").or_else(|| arg_str(a, "text")).unwrap_or("").into(),
                    at: a.get("at").and_then(Value::as_i64).unwrap_or(0), secs: arg_u64(a, "secs").unwrap_or(0), call: arg_str(a, "call").unwrap_or("").into(), summary: arg_str(a, "summary").unwrap_or("").into(), live: false,
                };
                (json!({ "id": self.push(e) }), true)
            }
            "transcript" => {
                let text = arg_str(a, "text").map(str::trim).filter(|t| !t.is_empty()).ok_or("What was said on the call?")?;
                // Without a number: the most recent call.
                let last = self.items.iter().rev().find(|e| e.kind == "call").cloned();
                let number = arg_str(a, "number").map(String::from).or_else(|| last.as_ref().map(|c| c.number.clone())).unwrap_or_default();
                let call = arg_str(a, "call").map(String::from).or_else(|| last.as_ref().filter(|c| c.number == number).map(|c| c.id.clone())).unwrap_or_default();
                let id = self.push(Entry { kind: "transcript".into(), number, body: text.into(), call, summary: arg_str(a, "summary").unwrap_or("").into(), ..Default::default() });
                (json!({ "id": id }), true)
            }
            m => return Err(format!("The call log can't '{m}'")),
        })
    }
}

fn hash(s: &str) -> u64 {
    s.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}
