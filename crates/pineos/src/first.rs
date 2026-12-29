//! Joy goes first: the few things she brings up without being asked, and the quiet rule
//! that stops a kind of nudge the owner waved off twice in a row.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// The kinds of thing Joy brings up on her own, with the name the owner sees.
pub const KINDS: &[(&str, &str)] = &[("leave", "Leave now"), ("one", "One thing on the lock screen")];

/// Waving the same kind of nudge off this many times in a row stops it.
pub const WAVES: u32 = 2;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Nudge {
    pub id: String, pub kind: String, pub title: String, pub body: String,
    /// Where it leads, for a Directions button: "lat,lon".
    #[serde(default, skip_serializing_if = "String::is_empty")] pub to: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct First {
    /// How many times in a row each kind was waved off.
    #[serde(default)] waved: BTreeMap<String, u32>,
    /// Kinds Joy no longer sends.
    #[serde(default)] quiet: Vec<String>,
    /// Nudges already sent (id, when), so each goes once.
    #[serde(default)] sent: Vec<(String, i64)>,
    /// Whether replies are written ahead: not asked yet, yes or no.
    #[serde(default)] pub ahead: Option<bool>,
    /// Waiting for the phone to show.
    #[serde(skip)] pending: Vec<Nudge>,
}

impl First {
    pub fn is_quiet(&self, kind: &str) -> bool { self.quiet.iter().any(|k| k == kind) }

    /// Queues a nudge unless its kind is quiet or it was sent before. True when it was queued.
    pub fn offer(&mut self, n: Nudge, now: i64) -> bool {
        if self.is_quiet(&n.kind) || self.sent.iter().any(|(id, _)| *id == n.id) { return false }
        self.sent.retain(|(_, at)| now - *at < 3 * 86_400_000);
        self.sent.push((n.id.clone(), now));
        self.pending.push(n);
        true
    }

    /// Back in the queue: a nudge taken but not shown.
    pub fn offer_again(&mut self, n: Nudge) { self.pending.push(n) }

    pub fn take(&mut self) -> Vec<Nudge> { std::mem::take(&mut self.pending) }

    /// The owner swiped a nudge away without using it. The second time in a row, that kind
    /// stops, and what to tell the owner (once) comes back.
    pub fn wave(&mut self, kind: &str) -> Option<String> {
        let name = KINDS.iter().find(|(k, _)| *k == kind)?.1;
        if self.is_quiet(kind) { return None }
        let n = self.waved.entry(kind.to_string()).or_insert(0);
        *n += 1;
        if *n < WAVES { return None }
        self.waved.remove(kind);
        self.quiet.push(kind.to_string());
        Some(format!("You waved off \"{name}\" twice, so I'll stop sending it. You can turn it back on in Settings, under Joy goes first."))
    }

    /// The owner used a nudge: it was welcome, so the count starts over.
    pub fn took(&mut self, kind: &str) { self.waved.remove(kind); }

    pub fn set_quiet(&mut self, kind: &str, quiet: bool) {
        self.waved.remove(kind);
        self.quiet.retain(|k| k != kind);
        if quiet && KINDS.iter().any(|(k, _)| *k == kind) { self.quiet.push(kind.to_string()) }
    }

    pub fn status(&self) -> Value {
        json!({
            "ahead": self.ahead,
            "kinds": KINDS.iter().map(|(k, name)| json!({ "kind": k, "name": name, "on": !self.is_quiet(k) })).collect::<Vec<_>>(),
        })
    }
}

/// Roughly how long the drive is, in minutes, from the straight-line distance: roads are
/// longer than the line, town is slower than the highway, and getting out the door takes a
/// few minutes. A guess to leave by, not a traffic report.
pub fn drive_minutes(straight_m: f64) -> i64 {
    let km = straight_m.max(0.0) / 1000.0 * 1.3;
    let kmh = if km < 8.0 { 30.0 } else if km < 40.0 { 50.0 } else { 85.0 };
    (km / kmh * 60.0).ceil() as i64 + 3
}

/// The "Leave now" nudge for an event, once it's time to go: `start` and `now` in ms.
pub fn leave_nudge(id: u64, date: &str, title: &str, time: &str, place: &str, start: i64, now: i64, straight_m: f64) -> Option<Nudge> {
    // Already there (or next door): nothing to say.
    if straight_m < 400.0 { return None }
    let drive = drive_minutes(straight_m);
    // Five minutes of slack; nothing once it has started, and nothing for a trip of many hours.
    let go = start - (drive + 5) * 60_000;
    if now < go || now >= start || drive > 240 { return None }
    let left = (start - now) / 60_000;
    let body = if left < drive { format!("It starts at {time} at {place}, about {drive} minutes away. You may be a little late.") } else { format!("It starts at {time} at {place}, about {drive} minutes away.") };
    Some(Nudge { id: format!("leave:{id}:{date}"), kind: "leave".into(), title: format!("Leave now for {title}"), body, to: String::new() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(id: &str) -> Nudge { Nudge { id: id.into(), kind: "leave".into(), title: "Leave now".into(), body: String::new(), to: String::new() } }

    #[test]
    fn two_waves_in_a_row_stop_a_kind_of_nudge() {
        let mut f = First::default();
        assert!(f.offer(n("a"), 0));
        assert!(!f.offer(n("a"), 1), "each nudge goes once");
        assert_eq!(f.wave("leave"), None);
        f.took("leave");
        assert_eq!(f.wave("leave"), None, "using one in between starts the count over");
        let said = f.wave("leave").expect("the second wave in a row stops it");
        assert!(said.contains("Leave now") && said.contains("Settings"));
        assert!(!f.offer(n("b"), 2) && f.take().len() == 1, "a quiet kind sends nothing more");
        assert_eq!(f.wave("leave"), None, "and is not announced twice");
        f.set_quiet("leave", false);
        assert!(f.offer(n("c"), 3), "turned back on in Settings");
        assert_eq!(f.wave("nonsense"), None);
    }

    #[test]
    fn leave_now_comes_when_the_drive_says_so() {
        let start = 10 * 3_600_000;
        let m = 20_000.0; // 26 km of road at 50 km/h: 32 min + 3
        assert_eq!(drive_minutes(m), 35);
        let at = |min_before: i64| leave_nudge(7, "2027-01-08", "Lunch with Eli", "12:00 PM", "Mom's house", start, start - min_before * 60_000, m);
        assert!(at(60).is_none(), "too early");
        let now = at(40).expect("time to go");
        assert_eq!(now.title, "Leave now for Lunch with Eli");
        assert!(now.body.contains("about 35 minutes away") && !now.body.contains("late"));
        assert!(at(20).unwrap().body.contains("a little late"));
        assert!(at(0).is_none(), "not after it started");
        assert!(leave_nudge(7, "d", "t", "12", "p", start, start - 60_000, 100.0).is_none(), "already there");
    }
}
