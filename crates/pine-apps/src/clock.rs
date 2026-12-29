//! Clock: alarms (one-off or repeating), timers and a stopwatch. `due`
//! reports what went off so the system can post a notification.
use crate::{arg_str, arg_u64, store::now_ms, when, Alert};
use chrono::{Datelike, Local, NaiveTime, TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Alarm { pub id: u64, pub time: String, #[serde(default)] pub label: String, pub enabled: bool, #[serde(default)] pub days: Vec<u8>, #[serde(default)] pub next: i64 }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Timer { pub id: u64, #[serde(default)] pub label: String, pub total: u64, pub ends: i64, #[serde(default)] pub paused_left: Option<i64> }

/// An alarm, timer or calendar reminder ("event") still to come, for the phone app to ring (`clock.rings`): `at` in ms.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ring { pub id: u64, pub kind: String, pub at: i64, pub title: String, pub body: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Stopwatch { pub start: Option<i64>, pub acc: i64, #[serde(default)] pub laps: Vec<i64> }

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Clock {
    pub alarms: Vec<Alarm>,
    pub timers: Vec<Timer>,
    #[serde(default)] pub stopwatch: Stopwatch,
    next: u64,
    #[serde(skip)] tab: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AlarmRow { pub id: u64, pub time: String, pub label: String, pub enabled: bool, pub repeat: String, pub next: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct TimerRow { pub id: u64, pub label: String, pub total: String, pub ends: i64, pub left_ms: i64, pub paused: bool, pub pct: f32 }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct ClockView {
    pub tab: String,
    pub alarms: Vec<AlarmRow>,
    pub timers: Vec<TimerRow>,
    pub running: bool,
    /// Stopwatch time so far, and when it (re)started if running (ms since epoch).
    pub elapsed_ms: i64,
    pub since: Option<i64>,
    pub laps: Vec<String>,
    pub now_ms: i64,
    pub presets: Vec<(u64, String)>,
}

const DAY: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

pub(crate) fn parse_days(a: &Value) -> Vec<u8> {
    if let Some(arr) = a.get("days").and_then(Value::as_array) {
        return arr.iter().filter_map(|d| d.as_u64().map(|x| x as u8).or_else(|| d.as_str().and_then(day_index))).filter(|d| *d < 7).collect();
    }
    let s = arg_str(a, "days").or_else(|| arg_str(a, "repeat")).unwrap_or("").to_lowercase();
    if s.contains("weekday") { return vec![0, 1, 2, 3, 4] }
    if s.contains("weekend") { return vec![5, 6] }
    if s.contains("every day") || s.contains("daily") || s == "everyday" { return (0..7).collect() }
    let mut v: Vec<u8> = s.split(|c: char| !c.is_alphabetic()).filter_map(day_index).collect();
    v.sort(); v.dedup(); v
}

fn day_index(s: &str) -> Option<u8> {
    let s = s.to_lowercase();
    if s.len() < 2 { return None }
    ["mo", "tu", "we", "th", "fr", "sa", "su"].iter().position(|d| s.starts_with(d)).map(|i| i as u8)
}

pub(crate) fn repeat_label(days: &[u8]) -> String {
    match days {
        [] => "Once".into(),
        [0, 1, 2, 3, 4] => "Weekdays".into(),
        [5, 6] => "Weekends".into(),
        d if d.len() == 7 => "Every day".into(),
        d => d.iter().map(|i| DAY[*i as usize]).collect::<Vec<_>>().join(" "),
    }
}

/// Next time (ms) this alarm should ring, after `now_ms`.
pub(crate) fn next_ring(time: NaiveTime, days: &[u8], now_ms: i64) -> i64 {
    let now = Local.timestamp_millis_opt(now_ms).single().unwrap_or_else(Local::now);
    for ahead in 0..8 {
        let date = now.date_naive() + chrono::Duration::days(ahead);
        if !days.is_empty() && !days.contains(&(date.weekday().num_days_from_monday() as u8)) { continue }
        if let Some(t) = Local.from_local_datetime(&date.and_time(time)).earliest() {
            if t.timestamp_millis() > now_ms { return t.timestamp_millis() }
        }
    }
    now_ms + 86_400_000
}

pub fn say_left(ms: i64) -> String {
    let s = (ms.max(0) + 999) / 1000;
    let (h, m, s) = (s / 3600, s % 3600 / 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

fn say_until(ms: i64) -> String {
    let mins = (ms.max(0) + 59_999) / 60_000;
    let (h, m) = (mins / 60, mins % 60);
    match (h, m) { (0, m) => format!("in {m} min"), (h, 0) => format!("in {h} h"), (h, m) => format!("in {h} h {m} min") }
}

fn alarm_title(a: &Alarm) -> String { if a.label.is_empty() { "Alarm".into() } else { a.label.clone() } }
fn alarm_body(a: &Alarm) -> String { format!("Alarm · {}", NaiveTime::parse_from_str(&a.time, "%H:%M").map(when::say_time).unwrap_or(a.time.clone())) }
fn timer_title(t: &Timer) -> String { if t.label.is_empty() { "Timer done".into() } else { t.label.clone() } }
fn timer_body(t: &Timer) -> String { format!("Your {} timer is done.", when::say_duration(t.total)) }

impl Clock {
    fn id(&mut self) -> u64 { self.next += 1; self.next }

    pub fn handle(&mut self, method: &str, a: &Value) -> Result<(Value, bool), String> {
        let now = now_ms();
        Ok(match method {
            "alarm" | "add_alarm" => {
                let raw = arg_str(a, "time").ok_or("What time?")?;
                let t = when::parse_time(raw).ok_or_else(|| format!("I couldn't read '{raw}' as a time"))?;
                let days = parse_days(a);
                let label = arg_str(a, "label").unwrap_or("").trim().to_string();
                let id = self.id();
                let alarm = Alarm { id, time: t.format("%H:%M").to_string(), label, enabled: true, next: next_ring(t, &days, now), days };
                self.tab = "alarms".into();
                let r = json!({ "id": id, "time": when::say_time(t), "repeat": repeat_label(&alarm.days), "rings": say_until(alarm.next - now), "label": alarm.label });
                self.alarms.push(alarm);
                self.alarms.sort_by(|a, b| a.time.cmp(&b.time));
                (r, true)
            }
            "toggle" => {
                let id = arg_u64(a, "id").ok_or("missing 'id'")?;
                let al = self.alarms.iter_mut().find(|x| x.id == id).ok_or("No such alarm")?;
                al.enabled = !al.enabled;
                if al.enabled { if let Ok(t) = NaiveTime::parse_from_str(&al.time, "%H:%M") { al.next = next_ring(t, &al.days, now) } }
                (json!({ "enabled": al.enabled }), true)
            }
            "timer" | "start_timer" => {
                let secs = arg_u64(a, "seconds")
                    .or_else(|| a.get("minutes").and_then(Value::as_f64).map(|m| (m * 60.0) as u64))
                    .or_else(|| arg_str(a, "minutes").and_then(|m| m.parse::<f64>().ok()).map(|m| (m * 60.0) as u64))
                    .or_else(|| arg_str(a, "duration").and_then(when::parse_duration))
                    .or_else(|| arg_str(a, "seconds").and_then(|s| s.parse().ok()))
                    .ok_or("How long?")?;
                if secs == 0 || secs > 7 * 86_400 { return Err("Timers can run from 1 second to 7 days".into()) }
                let id = self.id();
                let label = arg_str(a, "label").unwrap_or("").trim().to_string();
                self.timers.push(Timer { id, label: label.clone(), total: secs, ends: now + secs as i64 * 1000, paused_left: None });
                self.tab = "timers".into();
                (json!({ "id": id, "duration": when::say_duration(secs), "label": label }), true)
            }
            "pause" | "resume" => {
                let id = arg_u64(a, "id").ok_or("missing 'id'")?;
                let t = self.timers.iter_mut().find(|t| t.id == id).ok_or("No such timer")?;
                match (method, t.paused_left) {
                    ("pause", None) => t.paused_left = Some(t.ends - now),
                    ("resume", Some(left)) => { t.ends = now + left; t.paused_left = None }
                    _ => {}
                }
                (json!({ "paused": t.paused_left.is_some() }), true)
            }
            "restart" => {
                let id = arg_u64(a, "id").ok_or("missing 'id'")?;
                let t = self.timers.iter_mut().find(|t| t.id == id).ok_or("No such timer")?;
                t.ends = now + t.total as i64 * 1000; t.paused_left = None;
                (json!({}), true)
            }
            "cancel" | "delete" => {
                let (na, nt) = (self.alarms.len(), self.timers.len());
                let what = arg_str(a, "what").or_else(|| arg_str(a, "label")).unwrap_or("").to_lowercase();
                match arg_u64(a, "id") {
                    Some(id) => { self.alarms.retain(|x| x.id != id); self.timers.retain(|x| x.id != id) }
                    None if what.contains("all") || what.is_empty() && a.get("all") == Some(&json!(true)) => {
                        if !what.contains("alarm") { self.timers.clear() }
                        if !what.contains("timer") { self.alarms.clear() }
                    }
                    None if what.contains("timer") || what.is_empty() => { self.timers.pop(); }
                    None if what.contains("alarm") => { self.alarms.pop(); }
                    None => {
                        self.alarms.retain(|x| !x.label.to_lowercase().contains(&what));
                        self.timers.retain(|x| !x.label.to_lowercase().contains(&what));
                    }
                }
                let removed = na - self.alarms.len() + nt - self.timers.len();
                if removed == 0 { return Err("There was nothing to cancel".into()) }
                (json!({ "cancelled": removed }), true)
            }
            "stopwatch" => {
                let s = &mut self.stopwatch;
                match arg_str(a, "do").or_else(|| arg_str(a, "action")).unwrap_or("toggle") {
                    "start" => { if s.start.is_none() { s.start = Some(now) } }
                    "stop" => { if let Some(st) = s.start.take() { s.acc += now - st } }
                    "toggle" => match s.start.take() { Some(st) => s.acc += now - st, None => s.start = Some(now) },
                    "lap" => { let t = s.acc + s.start.map_or(0, |st| now - st); s.laps.insert(0, t) }
                    "reset" => *s = Stopwatch::default(),
                    o => return Err(format!("The stopwatch can't '{o}'")),
                }
                self.tab = "stopwatch".into();
                let el = s.acc + s.start.map_or(0, |st| now - st);
                (json!({ "running": s.start.is_some(), "elapsed": say_left(el) }), true)
            }
            "list" => {
                let v = self.view();
                (json!({ "alarms": v.alarms, "timers": v.timers.iter().map(|t| json!({ "id": t.id, "label": t.label, "left": say_left(t.left_ms), "paused": t.paused })).collect::<Vec<_>>() }), false)
            }
            "tab" => { self.tab = arg_str(a, "tab").unwrap_or("alarms").into(); (json!({}), false) }
            "back" => (json!({}), false),
            m => return Err(format!("The clock can't '{m}'")),
        })
    }

    pub fn due(&mut self, now: i64) -> Vec<Alert> {
        let mut out = Vec::new();
        for al in self.alarms.iter_mut().filter(|a| a.enabled && a.next > 0 && a.next <= now) {
            // Rang while the phone was off for more than ten minutes: skip it quietly.
            if now - al.next < 10 * 60_000 {
                out.push(Alert { app: "Clock".into(), title: alarm_title(al), body: alarm_body(al) });
            }
            if al.days.is_empty() { al.enabled = false; al.next = 0 } else if let Ok(t) = NaiveTime::parse_from_str(&al.time, "%H:%M") { al.next = next_ring(t, &al.days, now) }
        }
        let (done, left): (Vec<Timer>, Vec<Timer>) = std::mem::take(&mut self.timers).into_iter().partition(|t| t.paused_left.is_none() && t.ends <= now);
        self.timers = left;
        for t in done {
            out.push(Alert { app: "Clock".into(), title: timer_title(&t), body: timer_body(&t) });
        }
        out
    }

    /// What is still to ring, soonest first: alarms that are on and timers that aren't paused.
    pub fn rings(&self) -> Vec<Ring> {
        let alarms = self.alarms.iter().filter(|a| a.enabled && a.next > 0)
            .map(|a| Ring { id: a.id, kind: "alarm".into(), at: a.next, title: alarm_title(a), body: alarm_body(a) });
        let timers = self.timers.iter().filter(|t| t.paused_left.is_none())
            .map(|t| Ring { id: t.id, kind: "timer".into(), at: t.ends, title: timer_title(t), body: timer_body(t) });
        let mut out: Vec<Ring> = alarms.chain(timers).collect();
        out.sort_by_key(|r| (r.at, r.id));
        out
    }

    pub fn next_alarm(&self) -> Option<&Alarm> { self.alarms.iter().filter(|a| a.enabled && a.next > 0).min_by_key(|a| a.next) }

    pub fn view(&self) -> ClockView {
        let now = now_ms();
        let alarms = self.alarms.iter().map(|a| AlarmRow {
            id: a.id, label: a.label.clone(), enabled: a.enabled, repeat: repeat_label(&a.days),
            time: NaiveTime::parse_from_str(&a.time, "%H:%M").map(when::say_time).unwrap_or(a.time.clone()),
            next: if a.enabled && a.next > now { say_until(a.next - now) } else { "Off".into() },
        }).collect();
        let timers = self.timers.iter().map(|t| {
            let left = t.paused_left.unwrap_or(t.ends - now).max(0);
            TimerRow { id: t.id, label: t.label.clone(), total: when::say_duration(t.total), ends: t.ends, left_ms: left, paused: t.paused_left.is_some(),
                pct: 1.0 - left as f32 / (t.total as f32 * 1000.0) }
        }).collect();
        let s = &self.stopwatch;
        let tab = if self.tab.is_empty() { if self.timers.is_empty() { "alarms" } else { "timers" }.to_string() } else { self.tab.clone() };
        ClockView {
            tab, alarms, timers, running: s.start.is_some(), elapsed_ms: s.acc + s.start.map_or(0, |st| now - st), since: s.start.map(|_| now),
            laps: s.laps.iter().enumerate().map(|(i, l)| format!("Lap {} · {}", s.laps.len() - i, say_stopwatch(*l))).collect(),
            now_ms: now,
            presets: [60, 180, 300, 600, 900, 1800, 3600].iter().map(|s| (*s, when::say_duration(*s))).collect(),
        }
    }
}

pub fn say_stopwatch(ms: i64) -> String {
    let cs = ms / 10;
    let (m, s, c) = (cs / 6000, cs / 100 % 60, cs % 100);
    format!("{m:02}:{s:02}.{c:02}")
}
