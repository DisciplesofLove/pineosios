//! Routines: things Joy does on her own once the owner has set them up.
//!
//! A routine is "when … do …", where *when* is
//!
//! * a time: "every day 7am", "weekdays at 8:30", "every friday 5pm",
//!   "tomorrow at 9" (once);
//! * a place: "when I get home", "when I leave work" (a place Joy remembers
//!   on the map, see the system's memory);
//! * a message: "when Mom texts";
//! * words the owner will say: "when I say heading home". This is how the
//!   owner teaches Joy a skill: saying the words does the whole job.
//!
//! and *do* is what Joy should do then, in the owner's words, as if they had
//! asked. Joy runs it like any request, so anything that sends, calls, pays
//! or deletes still waits for the owner's OK. This file only decides *when*;
//! the system service runs them (`crates/pineos/src/system.rs`).
use crate::clock;
use crate::when;
use chrono::{Local, NaiveTime, TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Trigger {
    /// `time` is "HH:MM". No days and no date: once, at the next such time.
    Time { time: String, #[serde(default)] days: Vec<u8>, #[serde(default)] date: Option<String> },
    Arrive { place: String },
    Leave { place: String },
    /// A text or message from this person.
    Heard { from: String },
    /// The owner says these words to Joy (a taught skill).
    Said { phrase: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Routine {
    pub id: u64,
    pub name: String,
    pub trigger: Trigger,
    /// What Joy does, as the owner would ask.
    #[serde(rename = "do")]
    pub what: String,
    pub on: bool,
    /// Next time a time routine runs (ms since 1970), else 0.
    #[serde(default)]
    pub next: i64,
    /// When it last ran.
    #[serde(default)]
    pub last: i64,
    /// For place routines: whether the phone was at the place when last checked.
    #[serde(default)]
    pub inside: Option<bool>,
}

/// A routine whose moment came: Joy should now do `what`.
#[derive(Debug, Clone, PartialEq)]
pub struct Run { pub id: u64, pub name: String, pub what: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Routines { pub next: u64, pub items: Vec<Routine> }

const DAY_NAMES: [[&str; 3]; 7] = [
    ["mon", "monday", "mondays"], ["tue", "tuesday", "tuesdays"], ["wed", "wednesday", "wednesdays"],
    ["thu", "thursday", "thursdays"], ["fri", "friday", "fridays"], ["sat", "saturday", "saturdays"], ["sun", "sunday", "sundays"],
];

fn day_of(w: &str) -> Option<u8> {
    match w.trim_end_matches('.') {
        "tues" => Some(1),
        "thurs" => Some(3),
        w => DAY_NAMES.iter().position(|names| names.contains(&w)).map(|i| i as u8),
    }
}

fn clean_words(s: &str) -> Vec<String> {
    s.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric() && c != ':' && c != '\'').to_lowercase()).filter(|w| !w.is_empty()).collect()
}

/// Lower case, no punctuation, single spaces: for matching what the owner said.
pub fn plain(s: &str) -> String {
    s.to_lowercase().chars().map(|c| if c.is_alphanumeric() || c == '\'' || c == ' ' { c } else { ' ' }).collect::<String>()
        .split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_any<'a>(s: &'a str, prefixes: &[&str]) -> Option<&'a str> {
    prefixes.iter().find_map(|p| s.strip_prefix(p)).map(str::trim)
}

fn place_name(s: &str) -> String {
    let s = s.trim().trim_end_matches(['.', '!', ',']).trim();
    let s = strip_any(s, &["the ", "my ", "to ", "at "]).unwrap_or(s);
    let s = strip_any(s, &["the ", "my "]).unwrap_or(s);
    if s.is_empty() { "home".into() } else { s.to_string() }
}

/// Read the "when" of a routine. `now` is ms since 1970.
pub fn parse_when(when: &str, now: i64) -> Result<Trigger, String> {
    let raw = when.trim().trim_end_matches(['.', '!', ',']).trim();
    let w = raw.to_lowercase();
    let w = strip_any(&w, &["whenever ", "every time ", "each time ", "when ", "if ", "once "]).unwrap_or(&w).to_string();
    let w = w.replace("i'm", "i am");
    // Taught words: "I say heading home".
    if let Some(p) = strip_any(&w, &["i say ", "i tell you ", "i tell joy ", "i ask for ", "say "]) {
        let phrase = plain(p.trim_matches(|c: char| c == '"' || c == '\'' || c == '“' || c == '”'));
        if phrase.is_empty() { return Err("What words should start it?".into()) }
        return Ok(Trigger::Said { phrase });
    }
    // Messages: "Mom texts", "I get a text from Sam".
    if let Some(p) = strip_any(&w, &["i get a text from ", "i get a message from ", "a text from ", "a message from ", "i hear from ", "there's a text from ", "there is a text from "]) {
        return Ok(Trigger::Heard { from: name_case(raw, p) });
    }
    // Places.
    if matches!(w.as_str(), "i get home" | "i am home" | "i am back home" | "i arrive home" | "i get back home" | "i come home" | "i reach home" | "home") {
        return Ok(Trigger::Arrive { place: "home".into() });
    }
    if let Some(p) = strip_any(&w, &["i get to ", "i arrive at ", "i arrive to ", "i arrive ", "i reach ", "i get back to ", "i am at ", "i get ", "i come to "]) {
        return Ok(Trigger::Arrive { place: place_name(p) });
    }
    if let Some(p) = strip_any(&w, &["i leave ", "i head out of ", "i head out from ", "i walk out of ", "i get out of "]) {
        return Ok(Trigger::Leave { place: place_name(p) });
    }
    if matches!(w.as_str(), "i leave" | "i head out" | "i go out") { return Ok(Trigger::Leave { place: "home".into() }) }
    for end in [" texts me", " texts", " messages me", " messages", " sends me a message", " sends a message", " writes me", " writes", " texts me back"] {
        if let Some(p) = w.strip_suffix(end).filter(|p| !p.trim().is_empty() && p.split_whitespace().count() <= 4) {
            return Ok(Trigger::Heard { from: name_case(raw, p.trim()) });
        }
    }
    // Times.
    let words = clean_words(&w);
    let today = Local.timestamp_millis_opt(now).single().map(|d| d.date_naive()).unwrap_or_else(|| Local::now().date_naive());
    let every = words.iter().any(|x| matches!(x.as_str(), "every" | "each" | "daily" | "everyday" | "weekdays" | "weekends" | "weekday" | "weekend"))
        || words.iter().any(|x| x.ends_with("days") && day_of(x).is_some());
    let mut days: Vec<u8> = if w.contains("weekday") { vec![0, 1, 2, 3, 4] } else if w.contains("weekend") { vec![5, 6] } else { Vec::new() };
    if days.is_empty() && every {
        days = words.iter().filter_map(|x| day_of(x)).collect();
        days.sort();
        days.dedup();
        if days.is_empty() { days = (0..7).collect() }
    }
    let mut time = None;
    for i in 0..words.len() {
        // A bare number counts as a time only after "at" ("every 2 weeks" isn't 2:00).
        let bare = words[i].chars().all(|c| c.is_ascii_digit()) && words.get(i + 1).is_none_or(|n| !matches!(n.as_str(), "am" | "pm" | "a" | "p"));
        if bare && (i == 0 || words[i - 1] != "at") { continue }
        if let Some((t, _)) = when::time_at(&words[i..]) { time = Some(t); break }
    }
    let time = time.or_else(|| {
        let has = |x: &str| words.iter().any(|w| w == x);
        if has("morning") { NaiveTime::from_hms_opt(7, 0, 0) }
        else if has("lunchtime") || has("lunch") { NaiveTime::from_hms_opt(12, 0, 0) }
        else if has("afternoon") { NaiveTime::from_hms_opt(15, 0, 0) }
        else if has("evening") { NaiveTime::from_hms_opt(18, 0, 0) }
        else if has("night") || has("tonight") { NaiveTime::from_hms_opt(21, 0, 0) }
        else { None }
    }).ok_or("When should I do it? Say a time (\"every day at 7am\", \"weekdays 8:30am\", \"tomorrow at 9\"), a place (\"when I get home\"), a person (\"when Mom texts\") or words (\"when I say heading home\").")?;
    let mut date = None;
    if days.is_empty() {
        for i in 0..words.len() {
            if let Some((d, _)) = when::date_at(&words[i..], today) { date = Some(d); break }
        }
    }
    Ok(Trigger::Time { time: time.format("%H:%M").to_string(), days, date: date.map(|d| d.format("%Y-%m-%d").to_string()) })
}

/// The person's name as the owner wrote it ("Mom", "Aunt Sue"), from the
/// lower-case part `lower` of `raw`.
fn name_case(raw: &str, lower: &str) -> String {
    let lower = lower.trim();
    match raw.to_lowercase().find(lower) {
        Some(i) if raw.is_char_boundary(i) && raw.is_char_boundary(i + lower.len()) => raw[i..i + lower.len()].trim().to_string(),
        _ => lower.to_string(),
    }
}

fn next_time(t: &Trigger, now: i64) -> i64 {
    let Trigger::Time { time, days, date } = t else { return 0 };
    let Ok(at) = NaiveTime::parse_from_str(time, "%H:%M") else { return 0 };
    if let Some(d) = date.as_deref().and_then(|d| chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d").ok()) {
        return Local.from_local_datetime(&d.and_time(at)).earliest().map(|x| x.timestamp_millis()).filter(|x| *x > now).unwrap_or(0);
    }
    clock::next_ring(at, days, now)
}

/// "every day at 7:00 AM", "when you get home", "when Mom texts".
pub fn say_when(t: &Trigger) -> String {
    match t {
        Trigger::Time { time, days, date } => {
            let at = NaiveTime::parse_from_str(time, "%H:%M").map(when::say_time).unwrap_or(time.clone());
            match (days.as_slice(), date) {
                ([], Some(d)) => match chrono::NaiveDate::parse_from_str(d, "%Y-%m-%d") {
                    Ok(d) => format!("{} at {at}", d.format("%a %b %-d")),
                    Err(_) => format!("once at {at}"),
                },
                ([], None) => format!("once at {at}"),
                (d, _) => format!("{} at {at}", match clock::repeat_label(d).as_str() { "Every day" => "every day".to_string(), "Weekdays" => "weekdays".into(), "Weekends" => "weekends".into(), other => format!("every {other}") }),
            }
        }
        Trigger::Arrive { place } => format!("when you get {}", if place == "home" { "home".to_string() } else { format!("to {place}") }),
        Trigger::Leave { place } => format!("when you leave {place}"),
        Trigger::Heard { from } => format!("when {from} texts"),
        Trigger::Said { phrase } => format!("when you say \"{phrase}\""),
    }
}

/// Distance in metres between two spots on the map.
pub fn distance_m(a: (f64, f64), b: (f64, f64)) -> f64 {
    let r = 6_371_000.0f64;
    let (la1, la2) = (a.0.to_radians(), b.0.to_radians());
    let dla = la2 - la1;
    let dlo = (b.1 - a.1).to_radians();
    let h = (dla / 2.0).sin().powi(2) + la1.cos() * la2.cos() * (dlo / 2.0).sin().powi(2);
    2.0 * r * h.sqrt().asin()
}

/// Within this many metres counts as "at" a place.
pub const NEAR_M: f64 = 150.0;
/// Farther than this counts as having left (a gap so GPS drift doesn't flip it).
pub const AWAY_M: f64 = 300.0;

impl Routines {
    fn id(&mut self) -> u64 { self.next += 1; self.next }

    fn row(r: &Routine) -> Value {
        let next = (r.next > 0).then(|| Local.timestamp_millis_opt(r.next).single().map(|d| d.format("%a %-I:%M %p").to_string())).flatten();
        json!({ "id": r.id, "name": r.name, "when": say_when(&r.trigger), "do": r.what, "on": r.on, "next": next, "skill": matches!(r.trigger, Trigger::Said { .. }) })
    }

    pub fn add(&mut self, when: &str, what: &str, name: &str, now: i64) -> Result<Value, String> {
        let what = what.trim();
        if what.is_empty() { return Err("What should I do then?".into()) }
        let trigger = parse_when(when, now)?;
        if let Trigger::Said { phrase } = &trigger {
            if self.items.iter().any(|r| matches!(&r.trigger, Trigger::Said { phrase: p } if p == phrase)) {
                return Err(format!("\"{phrase}\" already starts another skill. Remove that one first, or pick other words."));
            }
        }
        let next = next_time(&trigger, now);
        if matches!(trigger, Trigger::Time { .. }) && next == 0 { return Err("That time has already passed.".into()) }
        let name = match name.trim() { "" => what.chars().take(48).collect::<String>(), n => n.chars().take(48).collect() };
        let id = self.id();
        let r = Routine { id, name, trigger, what: what.chars().take(500).collect(), on: true, next, last: 0, inside: None };
        let row = Self::row(&r);
        self.items.push(r);
        Ok(row)
    }

    fn find(&mut self, id: Option<u64>, name: &str) -> Result<usize, String> {
        let n = plain(name);
        self.items.iter().position(|r| Some(r.id) == id || (!n.is_empty() && (plain(&r.name) == n || plain(&r.what) == n
            || matches!(&r.trigger, Trigger::Said { phrase } if *phrase == n))))
            .or_else(|| (!n.is_empty()).then(|| self.items.iter().position(|r| plain(&r.name).contains(&n) || plain(&r.what).contains(&n))).flatten())
            .ok_or_else(|| format!("I don't have a routine called {}.", if name.trim().is_empty() { "that" } else { name.trim() }))
    }

    pub fn remove(&mut self, id: Option<u64>, name: &str) -> Result<Value, String> {
        let i = self.find(id, name)?;
        let r = self.items.remove(i);
        Ok(json!({ "removed": r.name, "id": r.id }))
    }

    pub fn pause(&mut self, id: Option<u64>, name: &str, on: bool, now: i64) -> Result<Value, String> {
        let i = self.find(id, name)?;
        let r = &mut self.items[i];
        r.on = on;
        if on { r.next = next_time(&r.trigger, now) }
        Ok(Self::row(r))
    }

    pub fn list(&self) -> Value { json!(self.items.iter().map(Self::row).collect::<Vec<_>>()) }

    /// Time routines whose moment came. A moment missed by more than ten
    /// minutes (the phone was off) is skipped, not done late.
    pub fn due(&mut self, now: i64) -> Vec<Run> {
        let mut out = Vec::new();
        for r in self.items.iter_mut().filter(|r| r.on && r.next > 0 && r.next <= now) {
            if now - r.next < 10 * 60_000 {
                out.push(Run { id: r.id, name: r.name.clone(), what: r.what.clone() });
                r.last = now;
            }
            r.next = match &r.trigger { Trigger::Time { days, .. } if !days.is_empty() => next_time(&r.trigger, now), _ => 0 };
        }
        // Once-only routines are done.
        self.items.retain(|r| !(matches!(&r.trigger, Trigger::Time { days, .. } if days.is_empty()) && r.next == 0));
        out
    }

    /// The owner said `text` to Joy: the skill it starts, if any. The words
    /// must be the whole request ("heading home", "Joy, heading home!").
    pub fn said(&mut self, text: &str, now: i64) -> Option<Run> {
        let t = plain(text);
        let t = t.strip_prefix("hey joy ").or_else(|| t.strip_prefix("joy ")).unwrap_or(&t).to_string();
        let r = self.items.iter_mut().find(|r| r.on && matches!(&r.trigger, Trigger::Said { phrase } if *phrase == t))?;
        r.last = now;
        Some(Run { id: r.id, name: r.name.clone(), what: r.what.clone() })
    }

    /// A text or message came in from `who`. Each routine runs at most once
    /// every two minutes, so a burst of texts doesn't start it many times.
    pub fn heard(&mut self, who: &str, text: &str, now: i64) -> Vec<Run> {
        let who_p = plain(who);
        if who_p.is_empty() { return vec![] }
        let mut out = Vec::new();
        for r in self.items.iter_mut().filter(|r| r.on) {
            let Trigger::Heard { from } = &r.trigger else { continue };
            let f = plain(from);
            let hit = f == who_p || who_p.split(' ').collect::<Vec<_>>().windows(f.split(' ').count()).any(|w| w.join(" ") == f);
            if !hit || now - r.last < 120_000 { continue }
            r.last = now;
            let said: String = text.chars().take(300).collect();
            out.push(Run { id: r.id, name: r.name.clone(), what: format!("{}\n({from} just wrote: \"{said}\")", r.what) });
        }
        out
    }

    /// Places that arrive/leave routines watch.
    pub fn places(&self) -> Vec<String> {
        let mut v: Vec<String> = self.items.iter().filter(|r| r.on).filter_map(|r| match &r.trigger {
            Trigger::Arrive { place } | Trigger::Leave { place } => Some(place.to_lowercase()),
            _ => None,
        }).collect();
        v.sort();
        v.dedup();
        v
    }

    /// The phone is `metres` from `place`. Fires arrive/leave routines on a
    /// change; the first reading only notes where the phone is.
    pub fn moved(&mut self, place: &str, metres: f64, now: i64) -> Vec<Run> {
        let mut out = Vec::new();
        for r in self.items.iter_mut().filter(|r| r.on) {
            let (arrive, p) = match &r.trigger { Trigger::Arrive { place } => (true, place), Trigger::Leave { place } => (false, place), _ => continue };
            if !p.eq_ignore_ascii_case(place) { continue }
            let now_in = if metres <= NEAR_M { Some(true) } else if metres >= AWAY_M { Some(false) } else { None };
            let Some(now_in) = now_in else { continue };
            let was = r.inside.replace(now_in);
            if was == Some(!now_in) && now_in == arrive {
                r.last = now;
                out.push(Run { id: r.id, name: r.name.clone(), what: r.what.clone() });
            }
        }
        out
    }

    /// What today's routines will do, for the morning brief.
    pub fn today(&self, now: i64) -> Vec<String> {
        let today = Local.timestamp_millis_opt(now).single().map(|d| d.date_naive());
        self.items.iter().filter(|r| r.on && r.next > now).filter_map(|r| {
            let at = Local.timestamp_millis_opt(r.next).single()?;
            (Some(at.date_naive()) == today).then(|| format!("{}: {}", at.format("%-I:%M %p"), r.name))
        }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 {
        Local.with_ymd_and_hms(y, m, d, h, min, 0).earliest().unwrap().timestamp_millis()
    }

    #[test]
    fn reads_times() {
        let now = at(2026, 12, 16, 10, 0); // a Wednesday
        assert_eq!(parse_when("every day at 7am", now).unwrap(), Trigger::Time { time: "07:00".into(), days: (0..7).collect(), date: None });
        assert_eq!(parse_when("weekdays 8:30am", now).unwrap(), Trigger::Time { time: "08:30".into(), days: vec![0, 1, 2, 3, 4], date: None });
        assert_eq!(parse_when("every Friday at 5pm", now).unwrap(), Trigger::Time { time: "17:00".into(), days: vec![4], date: None });
        assert_eq!(parse_when("mondays and thursdays at 6:15 pm", now).unwrap(), Trigger::Time { time: "18:15".into(), days: vec![0, 3], date: None });
        assert_eq!(parse_when("every morning", now).unwrap(), Trigger::Time { time: "07:00".into(), days: (0..7).collect(), date: None });
        assert_eq!(parse_when("tomorrow at 9", now).unwrap(), Trigger::Time { time: "09:00".into(), days: vec![], date: Some("2026-12-17".into()) });
        // "the" is not Thursday, and "every 2 weeks" has no time in it.
        assert!(parse_when("every 2 weeks", now).is_err());
        assert_eq!(parse_when("when the clock says 3pm", now).unwrap(), Trigger::Time { time: "15:00".into(), days: vec![], date: None });
    }

    #[test]
    fn reads_places_people_and_words() {
        let now = at(2026, 12, 16, 10, 0);
        assert_eq!(parse_when("when I get home", now).unwrap(), Trigger::Arrive { place: "home".into() });
        assert_eq!(parse_when("When I'm home", now).unwrap(), Trigger::Arrive { place: "home".into() });
        assert_eq!(parse_when("when I get to the gym", now).unwrap(), Trigger::Arrive { place: "gym".into() });
        assert_eq!(parse_when("when I leave work", now).unwrap(), Trigger::Leave { place: "work".into() });
        assert_eq!(parse_when("when Mom texts", now).unwrap(), Trigger::Heard { from: "Mom".into() });
        assert_eq!(parse_when("whenever Aunt Sue texts me", now).unwrap(), Trigger::Heard { from: "Aunt Sue".into() });
        assert_eq!(parse_when("I get a text from Sam", now).unwrap(), Trigger::Heard { from: "Sam".into() });
        assert_eq!(parse_when("when I say \"Heading home!\"", now).unwrap(), Trigger::Said { phrase: "heading home".into() });
    }

    #[test]
    fn time_routines_run_once_when_due() {
        let now = at(2026, 12, 16, 10, 0);
        let mut r = Routines::default();
        r.add("every day at 7am", "give me my morning brief", "Morning brief", now).unwrap();
        r.add("today at 11am", "remind me to call the bank", "", now).unwrap();
        assert!(r.due(now).is_empty());
        let runs = r.due(at(2026, 12, 16, 11, 0));
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].what, "remind me to call the bank");
        assert_eq!(r.items.len(), 1, "a once-only routine is done after it runs");
        let next_day = at(2026, 12, 17, 7, 0);
        assert_eq!(r.items[0].next, next_day);
        // The phone was off at 7 and came back at 9: skipped, not done late.
        assert!(r.due(at(2026, 12, 17, 9, 0)).is_empty());
        assert_eq!(r.items[0].next, at(2026, 12, 18, 7, 0));
        assert!(r.add("yesterday at 9am", "x", "", now).is_err());
    }

    #[test]
    fn skills_start_on_the_owner_s_words() {
        let now = at(2026, 12, 16, 10, 0);
        let mut r = Routines::default();
        r.add("when I say heading home", "text Mom I'm on my way and start directions home", "Heading home", now).unwrap();
        assert!(r.add("when I say Heading home", "something else", "", now).is_err(), "the same words can't start two skills");
        assert_eq!(r.said("Joy, heading home!", now).unwrap().name, "Heading home");
        assert!(r.said("I'm heading home later", now).is_none(), "only the whole request");
        r.pause(None, "heading home", false, now).unwrap();
        assert!(r.said("heading home", now).is_none());
    }

    #[test]
    fn messages_from_someone() {
        let now = at(2026, 12, 16, 10, 0);
        let mut r = Routines::default();
        r.add("when Mom texts", "read it to me and draft a reply", "", now).unwrap();
        assert!(r.heard("Sam", "hi", now).is_empty());
        let runs = r.heard("Mom (Linda)", "Call me", now);
        assert_eq!(runs.len(), 1);
        assert!(runs[0].what.contains("Call me"));
        assert!(r.heard("Mom", "again", now + 10_000).is_empty(), "not twice in two minutes");
        assert_eq!(r.heard("Mom", "later", now + 200_000).len(), 1);
    }

    #[test]
    fn arriving_and_leaving() {
        let now = at(2026, 12, 16, 10, 0);
        let mut r = Routines::default();
        r.add("when I get home", "turn on the porch light", "", now).unwrap();
        r.add("when I leave home", "remind me to lock the door", "", now).unwrap();
        assert_eq!(r.places(), vec!["home"]);
        assert!(r.moved("home", 5_000.0, now).is_empty(), "the first reading only notes where the phone is");
        assert!(r.moved("home", 200.0, now).is_empty(), "in between counts as neither");
        let runs = r.moved("home", 40.0, now);
        assert_eq!(runs.iter().map(|x| x.what.as_str()).collect::<Vec<_>>(), ["turn on the porch light"]);
        assert!(r.moved("home", 30.0, now).is_empty(), "still home");
        assert_eq!(r.moved("home", 900.0, now)[0].what, "remind me to lock the door");
        let d = distance_m((32.8795, -111.7574), (32.8795, -111.7474));
        assert!((d - 934.0).abs() < 10.0, "{d}");
    }

    #[test]
    fn removing_by_name_or_words() {
        let now = at(2026, 12, 16, 10, 0);
        let mut r = Routines::default();
        r.add("every friday 5pm", "order pizza", "Pizza Friday", now).unwrap();
        assert!(r.remove(None, "taco tuesday").is_err());
        assert_eq!(r.remove(None, "pizza").unwrap()["removed"], "Pizza Friday");
        assert!(r.items.is_empty());
    }
}
