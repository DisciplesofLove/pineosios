//! Joy talking to callers. Android gives an app no way to hear or speak on a
//! phone call, so a call Joy should take is declined and the carrier forwards
//! it to the phone line in JoyCreate's CRM, where Joy answers it.
//!
//! Just before declining, the phone tells the PC who is calling. If the PC
//! can't take it, the caller gets a text, as without this. If the PC could but
//! the call never gets there (forwarding is off, or the PC dropped off), the
//! caller gets that text a little later, so nobody is left with nothing.
use super::*;

/// How long a declined call may take to show up on the PC before the caller is texted.
const ARRIVES_IN: i64 = 25_000;
/// How often to ask how a call is going, once it's there.
const ASK_EVERY: i64 = 8_000;
/// A call whose outcome isn't known after this long is left at that.
const GIVE_UP: i64 = 15 * 60_000;

/// A call on its way to Joy's line, or on it.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Passed {
    /// Its event.
    pub id: u64,
    pub number: String,
    pub name: String,
    pub at: i64,
    /// What to text the caller if it never gets there ("" = nothing).
    pub text: String,
    /// The PC has it.
    pub arrived: bool,
    asked: i64,
}

impl Autopilot {
    /// What the PC is told about a call that is coming its way.
    pub fn handoff(&self, number: &str, name: &str) -> Value {
        json!({ "do": "expect", "from": number, "caller": name, "owner": self.name.trim(), "note": if self.on() { self.note.trim() } else { "" } })
    }

    /// The call was declined, so the carrier is passing it on.
    pub fn pass(&mut self, number: &str, name: &str, text: Option<String>, now: i64) {
        let who = if name.is_empty() { number } else { name }.to_string();
        let id = self.event(now, "call", &who, "", "", "talking", "");
        self.passed.push(Passed { id, number: number.into(), name: name.into(), at: now, text: text.unwrap_or_default(), ..Default::default() });
    }

    /// The question for the PC about calls it was given, when it's time to ask: `{do: calls, since}`.
    pub fn passing(&mut self, now: i64) -> Option<Value> {
        let ask = self.passed.iter().any(|p| !p.arrived || now - p.asked >= ASK_EVERY);
        if !ask { return None }
        for p in &mut self.passed { p.asked = now }
        // Two clocks are never quite the same.
        let since = self.passed.iter().map(|p| p.at).min()? / 1000 - 120;
        Some(json!({ "do": "calls", "since": since }))
    }

    /// What the PC said about those calls (Err: it couldn't be asked). Returns the callers to text now.
    pub fn heard_about(&mut self, calls: Result<&Value, &str>, now: i64) -> Vec<Passed> {
        let mut to_text = Vec::new();
        for mut p in std::mem::take(&mut self.passed) {
            let call = calls.ok().and_then(|v| v["calls"].as_array()).and_then(|l| l.iter().rev().find(|c| tail(c["from"].as_str().unwrap_or("")) == tail(&p.number)));
            if call.is_some() { p.arrived = true; self.voice_works = Some(true) }
            match call.and_then(|c| c["state"].as_str()) {
                Some("done") => {
                    let summary = call.and_then(|c| c["summary"].as_str()).unwrap_or("").to_string();
                    self.talked(&p, &summary);
                }
                Some("missed") => { self.note_call(p.id, "held", "they hung up when Joy answered"); to_text.push(p) }
                None if !p.arrived && now - p.at > ARRIVES_IN => {
                    // The PC says it never came: forwarding isn't set up. No word from the PC says nothing about that.
                    if calls.is_ok() { self.voice_works = Some(false) }
                    self.note_call(p.id, "held", if calls.is_ok() { "the call didn't get to Joy's line" } else { "your PC dropped off, so Joy couldn't take the call" });
                    to_text.push(p)
                }
                _ if now - p.at > GIVE_UP => self.note_call(p.id, "held", "Joy took the call; how it went is in JoyCreate"),
                _ => self.passed.push(p),
            }
        }
        to_text
    }

    fn note_call(&mut self, id: u64, did: &str, why: &str) {
        if let Some(e) = self.events.iter_mut().find(|e| e.id == id) { e.did = did.into(); e.why = why.into() }
    }

    fn talked(&mut self, p: &Passed, summary: &str) {
        let who = if p.name.is_empty() { &p.number } else { &p.name };
        self.note_call(p.id, "talked", "");
        if let Some(e) = self.events.iter_mut().find(|e| e.id == p.id) { e.said = summary.chars().take(300).collect() }
        self.news.push((format!("Joy talked with {who}"), summary.chars().take(300).collect()));
        // If they text later, Joy knows what they talked about.
        for k in Self::call_keys(&p.number, &p.name) { self.people.entry(k).or_default().heard(format!("(You talked on the phone. {summary})")) }
    }

    /// The caller was texted after all (or couldn't be).
    pub fn texted(&mut self, p: &Passed, sent: bool, now: i64) {
        if !sent { return }
        self.wrote_caller(&p.number, &p.name, &p.text, now);
        if let Some(e) = self.events.iter_mut().find(|e| e.id == p.id) { e.did = "replied".into(); e.reply = p.text.clone() }
    }
}

/// How the owner sends declined calls to `line` on their carrier.
/// `on`/`off`: codes the phone can dial. Without them it's done in the phone's settings.
pub fn forwarding(carrier: &str, line: &str) -> Value {
    let d = tail(line);
    let c = carrier.to_lowercase();
    let is = |names: &[&str]| names.iter().any(|n| c.contains(n));
    if d.len() < 10 { return Value::Null }
    if is(&["google fi"]) || c.trim() == "fi" {
        return json!({ "carrier": carrier, "can": false, "how": "Google Fi can only forward every call, not just the ones Joy declines. Joy keeps texting callers instead." });
    }
    if is(&["mint"]) { return json!({ "carrier": carrier, "can": true, "on": format!("**67*{d}#"), "off": "##67#" }) }
    if is(&["t-mobile", "tmobile", "metro"]) { return json!({ "carrier": carrier, "can": true, "on": format!("**67*1{d}#"), "off": "##67#" }) }
    if is(&["verizon", "visible", "xfinity", "spectrum"]) { return json!({ "carrier": carrier, "can": true, "on": format!("*71{d}"), "off": "*73" }) }
    json!({ "carrier": carrier, "can": true, "how": "In your phone's Phone app, open Settings, then Supplementary services (or Calling accounts), then Call forwarding. Put Joy's number under \"Forward when busy\"." })
}

/// The number the way people write it: (505) 555-0100.
pub fn pretty(line: &str) -> String {
    let d = tail(line);
    if d.len() == 10 { format!("({}) {}-{}", &d[..3], &d[3..6], &d[6..]) } else { line.into() }
}

/// Asks the PC (`line`) about calls it was given, when there are any. Never called with the system lock held.
#[allow(dead_code)]
pub fn follow(bus: &dyn Fn(&str, &str, Value) -> Result<Value, String>, line: fn(Value) -> Result<Value, String>) {
    let Ok(ask) = bus("autopilot", "passing", Value::Null) else { return };
    if ask.is_null() { return }
    let _ = bus("autopilot", "passed", match line(ask) { Ok(v) => json!({ "calls": v["calls"] }), Err(e) => json!({ "error": e }) });
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000_000;
    fn on() -> Autopilot {
        let mut a = Autopilot::default();
        a.set(&json!({ "name": "Terry", "note": "driving" }));
        a.turn_on(0, NOW - 60_000);
        a
    }
    fn calls(state: &str) -> Value { json!({ "calls": [{ "from": "+16025550100", "state": state, "summary": if state == "done" { "Wants to know about Sunday." } else { "" } }] }) }
    fn last(a: &Autopilot) -> (&str, &str) { let e = a.events.last().unwrap(); (&e.did, &e.why) }

    #[test]
    fn a_call_joy_takes_ends_with_a_summary() {
        let mut a = on();
        assert!(a.passing(NOW).is_none());
        a.pass("602-555-0100", "Mom", Some("Hi".into()), NOW);
        assert_eq!(a.passing(NOW + 2_000).unwrap()["do"], "calls");
        // Not there yet, then talking for longer than an unanswered call would wait.
        assert!(a.heard_about(Ok(&json!({ "calls": [] })), NOW + 4_000).is_empty());
        assert!(a.heard_about(Ok(&calls("talking")), NOW + 6_000).is_empty());
        assert!(a.heard_about(Err("no answer"), NOW + 60_000).is_empty());
        assert_eq!(last(&a).0, "talking");
        assert!(a.heard_about(Ok(&calls("done")), NOW + 90_000).is_empty());
        assert_eq!((last(&a).0, a.events[0].said.as_str(), a.voice_works), ("talked", "Wants to know about Sunday.", Some(true)));
        assert_eq!(a.news[0].0, "Joy talked with Mom");
        assert!(a.report().contains("I talked with 1 caller (Mom)"), "{}", a.report());
        assert!(a.passed.is_empty() && a.people["mom"].chat[0].contains("about Sunday"));
    }

    #[test]
    fn a_call_that_never_gets_there_is_texted() {
        let mut a = on();
        a.pass("6025550100", "", Some("Hi".into()), NOW);
        let t = a.heard_about(Ok(&json!({ "calls": [] })), NOW + ARRIVES_IN + 1);
        assert_eq!((t.len(), a.voice_works), (1, Some(false)));
        a.texted(&t[0], true, NOW + 30_000);
        assert_eq!((last(&a).0, a.events[0].reply.as_str()), ("replied", "Hi"));
        // The PC going off says nothing about forwarding, and the caller still hears back.
        let mut a = on();
        a.pass("6025550100", "", Some("Hi".into()), NOW);
        assert_eq!((a.heard_about(Err("no answer"), NOW + ARRIVES_IN + 1).len(), a.voice_works), (1, None));
        // Someone who hangs up on Joy gets the text too.
        let mut a = on();
        a.pass("6025550100", "", Some("Hi".into()), NOW);
        assert_eq!(a.heard_about(Ok(&calls("missed")), NOW + 9_000).len(), 1);
        // A call that is there but never finishes isn't asked about forever.
        let mut a = on();
        a.pass("6025550100", "", Some("Hi".into()), NOW);
        assert!(a.heard_about(Ok(&calls("talking")), NOW + 6_000).is_empty());
        assert!(a.heard_about(Err("off"), NOW + GIVE_UP + 1).is_empty() && a.passed.is_empty());
    }

    #[test]
    fn each_carrier_has_its_own_way() {
        let f = |c: &str| forwarding(c, "+15055550100");
        assert_eq!((f("T-Mobile")["on"].as_str(), f("T-Mobile")["off"].as_str()), (Some("**67*15055550100#"), Some("##67#")));
        assert_eq!(f("Mint Mobile")["on"], "**67*5055550100#");
        assert_eq!(f("Verizon Wireless")["on"], "*715055550100");
        assert!(f("AT&T")["on"].is_null() && f("AT&T")["how"].as_str().unwrap().contains("Forward when busy") && f("")["can"] == true);
        assert_eq!(f("Google Fi")["can"], false);
        assert_eq!(pretty("+15055550100"), "(505) 555-0100");
    }
}
