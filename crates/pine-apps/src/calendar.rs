//! Calendar: a month grid, the selected day's events, and what's coming up.
//! Events with a time get a reminder ten minutes before.
use crate::{arg_str, arg_u64, store::now_ms, when, Alert};
use chrono::{Datelike, Duration, Local, NaiveDate, NaiveTime, TimeZone};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Event {
    pub id: u64,
    pub title: String,
    /// YYYY-MM-DD
    pub date: String,
    /// HH:MM, or none for all day.
    #[serde(default)] pub time: Option<String>,
    #[serde(default)] pub place: String,
    #[serde(default)] pub notified: bool,
    /// The same event in the phone's own calendar (iPhone Calendar), if linked.
    #[serde(default, skip_serializing_if = "String::is_empty")] pub ext: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Calendar {
    pub events: Vec<Event>,
    next: u64,
    /// Linked events deleted here, to delete from the phone's calendar at the next sync.
    #[serde(default, skip_serializing_if = "Vec::is_empty")] gone: Vec<String>,
    #[serde(skip)] month: Option<(i32, u32)>,
    #[serde(skip)] selected: Option<NaiveDate>,
    #[serde(skip)] adding: bool,
    /// The event being looked at, and what only the phone's own calendar knows about it.
    #[serde(skip)] open: Option<u64>,
    #[serde(skip)] more: More,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct DayCell { pub day: u32, pub date: String, pub in_month: bool, pub today: bool, pub selected: bool, pub busy: u8 }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct EventRow { pub id: u64, pub title: String, pub day: String, pub time: String, pub place: String, pub date: String }

/// What the phone's own calendar adds to an event. Asked for when the event is
/// opened and never stored: Joy keeps only the title, day, time and place.
#[derive(Debug, Clone, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct More {
    /// When it ends: "YYYY-MM-DD HH:MM", or the last day of an all-day event.
    pub until: String,
    /// The description as the calendar has it, which may be HTML.
    pub notes: String,
    pub calendar: String,
    /// The repeat rule, like "FREQ=WEEKLY;BYDAY=MO".
    pub repeats: String,
    pub guests: Vec<Guest>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Guest { pub name: String, /** "going", "maybe", "not going" or nothing. */ pub status: String }

/// One event, opened.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct EventPage {
    pub id: u64,
    pub title: String,
    pub day: String,
    pub time: String,
    pub place: String,
    pub repeats: String,
    pub guests: Vec<Guest>,
    pub notes: String,
    pub calendar: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct CalendarView {
    pub month: String,
    pub weeks: Vec<Vec<DayCell>>,
    pub selected: String,
    pub selected_label: String,
    pub events: Vec<EventRow>,
    pub upcoming: Vec<EventRow>,
    pub adding: bool,
    #[serde(default)] pub open: Option<EventPage>,
}

/// How long before an event its reminder comes.
const REMIND_MS: i64 = 10 * 60_000;

fn today() -> NaiveDate { Local::now().date_naive() }

pub fn day_label(d: NaiveDate) -> String {
    let t = today();
    if d == t { "Today".into() } else if d == t + Duration::days(1) { "Tomorrow".into() } else if d == t - Duration::days(1) { "Yesterday".into() }
    else if d.year() == t.year() { d.format("%a, %b %-d").to_string() } else { d.format("%a, %b %-d %Y").to_string() }
}

fn row(e: &Event) -> EventRow {
    let d = NaiveDate::parse_from_str(&e.date, "%Y-%m-%d").unwrap_or_else(|_| today());
    EventRow {
        id: e.id, title: e.title.clone(), place: e.place.clone(), date: e.date.clone(), day: day_label(d),
        time: e.time.as_deref().and_then(|t| NaiveTime::parse_from_str(t, "%H:%M").ok()).map(when::say_time).unwrap_or_else(|| "All day".into()),
    }
}

fn say_repeats(rule: &str) -> String {
    let part = |k: &str| rule.split(';').find_map(|p| p.trim().strip_prefix(k)?.strip_prefix('='));
    let unit = match part("FREQ") { Some("DAILY") => "day", Some("WEEKLY") => "week", Some("MONTHLY") => "month", Some("YEARLY") => "year", _ => return String::new() };
    match part("INTERVAL").and_then(|n| n.parse::<u32>().ok()).unwrap_or(1) { 0 | 1 => format!("Repeats every {unit}"), n => format!("Repeats every {n} {unit}s") }
}

/// Calendar descriptions are often HTML (Google Calendar's are): the words, with
/// line breaks kept and the address of each link written out so it can be tapped.
fn plain(s: &str) -> String {
    let (mut out, mut rest, mut href) = (String::new(), s, None::<(String, usize)>);
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let name: String = rest[1..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '/').collect::<String>().to_ascii_lowercase();
        // "<https://...>" and "a < b" are words, not tags.
        let tag = !name.trim_matches('/').is_empty() && rest[1 + name.len()..].starts_with(|c: char| c == '>' || c.is_whitespace());
        let Some(end) = rest.find('>').filter(|_| tag) else { out.push('<'); rest = &rest[1..]; continue };
        match name.as_str() {
            "br" | "br/" | "/p" | "/div" | "/ul" | "/ol" | "/h1" | "/h2" | "/h3" | "/tr" => out.push('\n'),
            "li" => out.push_str("\n• "),
            "a" => href = rest[..end].split_once("href=").and_then(|(_, h)| {
                let q = h.chars().next().filter(|c| matches!(c, '"' | '\''))?;
                Some((h[1..].split(q).next()?.to_string(), out.len()))
            }),
            "/a" => if let Some((h, from)) = href.take() {
                if h.starts_with("http") && !out[from..].contains(h.trim_end_matches('/')) { out.push(' '); out.push_str(&h) }
            },
            _ => {}
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    for (a, b) in [("&nbsp;", " "), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&#39;", "'"), ("&amp;", "&")] { out = out.replace(a, b) }
    // At most one empty line in a row.
    let mut lines: Vec<&str> = Vec::new();
    for l in out.lines().map(str::trim) { if !l.is_empty() || lines.last().is_some_and(|p| !p.is_empty()) { lines.push(l) } }
    lines.join("\n").trim().chars().take(8000).collect()
}

fn page(e: &Event, m: &More) -> EventPage {
    let long = |d: NaiveDate| if d.year() == today().year() { d.format("%A, %B %-d").to_string() } else { d.format("%A, %B %-d, %Y").to_string() };
    let r = row(e);
    let (end_day, end_time) = m.until.split_once(' ').unwrap_or((&m.until, ""));
    let end_time = NaiveTime::parse_from_str(end_time, "%H:%M").ok().map(when::say_time);
    let time = match (NaiveDate::parse_from_str(end_day, "%Y-%m-%d"), end_time) {
        (Ok(_), Some(t)) if end_day == e.date => if t == r.time { t } else { format!("{} to {t}", r.time) },
        (Ok(d), Some(t)) if end_day > e.date.as_str() => format!("{} until {t}, {}", r.time, long(d)),
        (Ok(d), None) if end_day > e.date.as_str() => format!("{} until {}", r.time, long(d)),
        _ => r.time,
    };
    EventPage {
        id: e.id, title: r.title, time, place: r.place,
        day: NaiveDate::parse_from_str(&e.date, "%Y-%m-%d").map(long).unwrap_or(r.day),
        repeats: say_repeats(&m.repeats), guests: m.guests.clone(), notes: plain(&m.notes), calendar: m.calendar.clone(),
    }
}

fn start_ms(e: &Event) -> Option<i64> {
    let d = NaiveDate::parse_from_str(&e.date, "%Y-%m-%d").ok()?;
    let t = NaiveTime::parse_from_str(e.time.as_deref()?, "%H:%M").ok()?;
    Local.from_local_datetime(&d.and_time(t)).earliest().map(|x| x.timestamp_millis())
}

impl Calendar {
    fn sorted(&self) -> Vec<&Event> {
        let mut v: Vec<&Event> = self.events.iter().collect();
        v.sort_by(|a, b| (&a.date, &a.time).cmp(&(&b.date, &b.time)));
        v
    }

    pub fn inner(&self) -> bool { self.adding || self.open.is_some() }

    /// What the phone's own calendar says about the open event.
    pub fn set_more(&mut self, id: u64, more: More) { if self.open == Some(id) { self.more = more } }

    /// Two-way sync with the phone's own calendar. `events` is everything
    /// there between `from` and `to` (YYYY-MM-DD): `[{ext, title, date, time, place}]`.
    /// Answers what the phone still needs: `push` (new here, in the window:
    /// add them, then `link` each) and `gone` (deleted here).
    fn sync(&mut self, a: &Value) -> (Value, bool) {
        let (from, to) = (arg_str(a, "from").unwrap_or("0000").to_string(), arg_str(a, "to").unwrap_or("9999").to_string());
        let in_window = |d: &str| d >= from.as_str() && d <= to.as_str();
        let mut changed = false;
        let mut seen = std::collections::HashSet::new();
        for it in a.get("events").and_then(Value::as_array).cloned().unwrap_or_default() {
            let s = |k: &str| it.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
            let (ext, title, date, place) = (s("ext"), s("title"), s("date"), s("place"));
            let time = Some(s("time")).filter(|t| !t.is_empty());
            if ext.is_empty() || date.len() != 10 || self.gone.contains(&ext) { continue }
            let title = if title.is_empty() { "Event".to_string() } else { title };
            seen.insert(ext.clone());
            if let Some(e) = self.events.iter_mut().find(|e| e.ext == ext) {
                if e.title != title || e.date != date || e.time != time || e.place != place {
                    if e.date != date || e.time != time { e.notified = false }
                    e.title = title; e.date = date; e.time = time; e.place = place; changed = true;
                }
            } else if let Some(e) = self.events.iter_mut().find(|e| e.ext.is_empty() && e.date == date && e.time == time && e.title.eq_ignore_ascii_case(&title)) {
                e.ext = ext; changed = true;
            } else {
                self.next += 1;
                // Past ones don't ring.
                let notified = date < today().format("%Y-%m-%d").to_string();
                self.events.push(Event { id: self.next, title, date, time, place, notified, ext });
                changed = true;
            }
        }
        let before = self.events.len();
        self.events.retain(|e| e.ext.is_empty() || !in_window(&e.date) || seen.contains(&e.ext));
        changed |= self.events.len() != before;
        let push: Vec<&Event> = self.events.iter().filter(|e| e.ext.is_empty() && in_window(&e.date)).collect();
        let out = json!({ "push": push, "gone": self.gone });
        changed |= !self.gone.is_empty();
        self.gone.clear();
        (out, changed)
    }

    pub fn handle(&mut self, method: &str, a: &Value) -> Result<(Value, bool), String> {
        let t0 = today();
        Ok(match method {
            "add" => {
                // Either fields, or free text like "dentist tomorrow at 3pm".
                let text = arg_str(a, "text").or_else(|| arg_str(a, "when")).unwrap_or("");
                let (mut date, mut time, rest) = when::split_when(text, t0);
                let title = arg_str(a, "title").map(str::trim).filter(|t| !t.is_empty()).map(String::from)
                    .or_else(|| (!rest.is_empty() && arg_str(a, "text").is_some()).then(|| rest.clone()))
                    .ok_or("What's the event called?")?;
                let mut cs = title.chars();
                let title = cs.next().map(|c| c.to_uppercase().collect::<String>() + cs.as_str()).unwrap_or_default();
                if let Some(d) = arg_str(a, "date").filter(|d| !d.trim().is_empty()) {
                    date = Some(when::parse_date(d, t0).ok_or_else(|| format!("I couldn't read '{d}' as a date"))?);
                }
                if let Some(t) = arg_str(a, "time").filter(|t| !t.trim().is_empty()) {
                    time = Some(when::parse_time(t).ok_or_else(|| format!("I couldn't read '{t}' as a time"))?);
                }
                let date = date.or(self.selected.filter(|_| a.get("ui").is_some())).unwrap_or(t0);
                self.next += 1;
                let e = Event { id: self.next, title, date: date.format("%Y-%m-%d").to_string(), time: time.map(|t| t.format("%H:%M").to_string()),
                    place: arg_str(a, "place").unwrap_or("").trim().to_string(), ..Default::default() };
                let r = json!(row(&e));
                self.events.push(e);
                self.adding = false;
                self.selected = Some(date);
                self.month = Some((date.year(), date.month()));
                (r, true)
            }
            "delete" => {
                let id = arg_u64(a, "id").or_else(|| {
                    let q = arg_str(a, "title")?.to_lowercase();
                    self.events.iter().find(|e| e.title.to_lowercase().contains(&q)).map(|e| e.id)
                }).ok_or("Which event?")?;
                let i = self.events.iter().position(|e| e.id == id).ok_or("No such event")?;
                let e = self.events.remove(i);
                if self.open == Some(id) { self.open = None }
                if !e.ext.is_empty() { self.gone.push(e.ext.clone()) }
                (json!({ "deleted": e.title }), true)
            }
            "list" | "day" => {
                let d = match arg_str(a, "date") { Some(d) => when::parse_date(d, t0).ok_or_else(|| format!("I couldn't read '{d}' as a date"))?, None => t0 };
                let ds = d.format("%Y-%m-%d").to_string();
                let v: Vec<EventRow> = self.sorted().into_iter().filter(|e| e.date == ds).map(row).collect();
                (json!({ "date": day_label(d), "events": v }), false)
            }
            // Look at one event: by id, or by title (the next one called that).
            "open" => {
                let e = match (arg_u64(a, "id"), arg_str(a, "title")) {
                    (Some(id), _) => self.events.iter().find(|e| e.id == id),
                    (_, Some(t)) => {
                        let ds = t0.format("%Y-%m-%d").to_string();
                        self.sorted().into_iter().find(|e| e.date >= ds && e.title.eq_ignore_ascii_case(t.trim()))
                    }
                    _ => return Err("Which event?".into()),
                }.ok_or("That event isn't on your calendar any more.")?;
                let (id, ext) = (e.id, e.ext.clone());
                if let Ok(d) = NaiveDate::parse_from_str(&e.date, "%Y-%m-%d") {
                    self.selected = Some(d);
                    self.month = Some((d.year(), d.month()));
                }
                (self.adding, self.open, self.more) = (false, Some(id), More::default());
                (json!({ "id": id, "ext": ext }), false)
            }
            "sync" => self.sync(a),
            "link" => {
                let id = arg_u64(a, "id").ok_or("missing 'id'")?;
                let ext = arg_str(a, "ext").ok_or("missing 'ext'")?;
                let e = self.events.iter_mut().find(|e| e.id == id).ok_or("No such event")?;
                e.ext = ext.to_string();
                (json!({}), true)
            }
            "all" => (json!(self.sorted().into_iter().map(row).collect::<Vec<_>>()), false),
            "upcoming" => {
                let days = arg_u64(a, "days").unwrap_or(7) as i64;
                let (from, to) = (t0.format("%Y-%m-%d").to_string(), (t0 + Duration::days(days)).format("%Y-%m-%d").to_string());
                let v: Vec<EventRow> = self.sorted().into_iter().filter(|e| e.date >= from && e.date <= to).take(20).map(row).collect();
                (json!({ "days": days, "events": v }), false)
            }
            "month" => {
                let (y, m) = self.month.unwrap_or((t0.year(), t0.month()));
                let delta = a.get("delta").and_then(Value::as_i64).unwrap_or(0) as i32;
                let idx = y * 12 + m as i32 - 1 + delta;
                self.month = Some((idx.div_euclid(12), idx.rem_euclid(12) as u32 + 1));
                (json!({}), false)
            }
            "select" => {
                let d = arg_str(a, "date").and_then(|d| when::parse_date(d, t0)).ok_or("Which day?")?;
                self.selected = Some(d);
                self.month = Some((d.year(), d.month()));
                self.open = None;
                (json!({}), false)
            }
            "today" => { self.selected = Some(t0); self.month = None; (json!({}), false) }
            "new" => { self.adding = true; self.open = None; (json!({}), false) }
            "back" => { self.adding = false; self.open = None; (json!({}), false) }
            m => return Err(format!("The calendar can't '{m}'")),
        })
    }

    pub fn due(&mut self, now: i64) -> Vec<Alert> {
        let mut out = Vec::new();
        for e in self.events.iter_mut().filter(|e| !e.notified) {
            let Some(start) = start_ms(e) else { continue };
            if now >= start - REMIND_MS {
                e.notified = true;
                if now < start + 30 * 60_000 {
                    let mins = (start - now).max(0) / 60_000;
                    let body = if mins == 0 { "Starting now".to_string() } else { format!("In {mins} min") };
                    let body = if e.place.is_empty() { body } else { format!("{body} · {}", e.place) };
                    out.push(Alert { app: "Calendar".into(), title: e.title.clone(), body });
                }
            }
        }
        out
    }

    /// Events with a time still to come in the next two weeks, for the phone app to ring ten
    /// minutes before, also when Joy isn't running (`clock.rings`, with the alarms and timers).
    pub fn rings(&self, now: i64) -> Vec<crate::clock::Ring> {
        let mut out: Vec<_> = self.events.iter().filter(|e| !e.notified).filter_map(|e| {
            let start = start_ms(e)?;
            let at = start - REMIND_MS;
            if at <= now || at > now + 14 * 86_400_000 { return None }
            let time = row(e).time;
            let body = if e.place.is_empty() { format!("Starts at {time}") } else { format!("Starts at {time} · {}", e.place) };
            Some(crate::clock::Ring { id: e.id, kind: "event".into(), at, title: e.title.clone(), body })
        }).collect();
        out.sort_by_key(|r| (r.at, r.id));
        out.truncate(40);
        out
    }

    /// Events with a time and a place that start within `within` ms from `now`, soonest
    /// first, with their start: what a "Leave now" nudge needs.
    pub fn going(&self, now: i64, within: i64) -> Vec<(EventRow, i64)> {
        let mut out: Vec<_> = self.events.iter().filter(|e| !e.place.trim().is_empty())
            .filter_map(|e| { let s = start_ms(e)?; (s > now && s <= now + within).then(|| (row(e), s)) }).collect();
        out.sort_by_key(|(_, s)| *s);
        out
    }

    pub fn next_event(&self) -> Option<EventRow> {
        let now = now_ms();
        let t = today().format("%Y-%m-%d").to_string();
        let tomorrow = (today() + Duration::days(1)).format("%Y-%m-%d").to_string();
        self.sorted().into_iter().find(|e| (e.date == t && start_ms(e).map_or(true, |s| s > now)) || e.date == tomorrow).map(row)
    }

    pub fn view(&self) -> CalendarView {
        let t0 = today();
        let sel = self.selected.unwrap_or(t0);
        let (y, m) = self.month.unwrap_or((sel.year(), sel.month()));
        let first = NaiveDate::from_ymd_opt(y, m, 1).unwrap_or(t0);
        // Weeks start on Sunday, as US calendars do.
        let start = first - Duration::days(first.weekday().num_days_from_sunday() as i64);
        let mut weeks = Vec::new();
        let mut d = start;
        loop {
            let mut week = Vec::new();
            for _ in 0..7 {
                let ds = d.format("%Y-%m-%d").to_string();
                let busy = self.events.iter().filter(|e| e.date == ds).count().min(3) as u8;
                week.push(DayCell { day: d.day(), in_month: d.month() == m, today: d == t0, selected: d == sel, busy, date: ds });
                d += Duration::days(1);
            }
            weeks.push(week);
            if d.month() != m || weeks.len() == 6 { break }
        }
        let ss = sel.format("%Y-%m-%d").to_string();
        let from = t0.format("%Y-%m-%d").to_string();
        CalendarView {
            month: first.format("%B %Y").to_string(), weeks, selected: ss.clone(),
            selected_label: sel.format("%A, %B %-d").to_string(),
            events: self.sorted().into_iter().filter(|e| e.date == ss).map(row).collect(),
            upcoming: self.sorted().into_iter().filter(|e| e.date >= from && e.date != ss).take(5).map(row).collect(),
            adding: self.adding,
            open: self.open.and_then(|id| self.events.iter().find(|e| e.id == id)).map(|e| page(e, &self.more)),
        }
    }
}

#[cfg(test)]
mod sync_tests {
    use super::*;

    #[test]
    fn opening_an_event() {
        let mut c = Calendar::default();
        c.handle("add", &json!({ "title": "Dentist", "date": "2030-01-05", "time": "3pm", "place": "12 Elm St" })).unwrap();
        assert!(c.view().open.is_none() && !c.inner());
        let (r, saved) = c.handle("open", &json!({ "id": 1 })).unwrap();
        assert!(!saved && c.inner());
        let p = c.view().open.unwrap();
        assert_eq!((p.title.as_str(), p.day.as_str(), p.time.as_str(), p.place.as_str()), ("Dentist", "Saturday, January 5, 2030", "3:00 PM", "12 Elm St"));
        // The phone's calendar adds the rest.
        let more = |u: &str| More { until: u.into(), notes: "Bring <b>card</b><br><a href=\"https://x.test/f\">Form</a>".into(), repeats: "FREQ=WEEKLY;INTERVAL=2".into(), ..Default::default() };
        c.set_more(r["id"].as_u64().unwrap(), more("2030-01-05 16:30"));
        let p = c.view().open.unwrap();
        assert_eq!((p.time.as_str(), p.repeats.as_str(), p.notes.as_str()), ("3:00 PM to 4:30 PM", "Repeats every 2 weeks", "Bring card\nForm https://x.test/f"));
        c.set_more(1, more("2030-01-06 01:00"));
        assert_eq!(c.view().open.unwrap().time, "3:00 PM until 1:00 AM, Sunday, January 6, 2030");
        c.handle("back", &json!({})).unwrap();
        assert!(c.view().open.is_none());
        // By title, and gone once deleted.
        c.handle("open", &json!({ "title": "dentist" })).unwrap();
        assert_eq!(c.view().open.unwrap().notes, "", "nothing left over from the last one");
        c.handle("delete", &json!({ "id": 1 })).unwrap();
        assert!(c.view().open.is_none() && !c.inner());
        assert!(c.handle("open", &json!({ "id": 1 })).is_err());
    }

    #[test]
    fn descriptions_in_plain_words() {
        assert_eq!(plain("a < b, see <https://x.test> &amp; more"), "a < b, see <https://x.test> & more");
        assert_eq!(plain("<p>One</p><p>Two</p><ul><li>x</li><li>y</li></ul>"), "One\nTwo\n\n• x\n• y");
        assert_eq!(plain("<a href='https://x.test/'>https://x.test</a>"), "https://x.test");
        assert_eq!(plain("unclosed <b"), "unclosed <b");
    }

    #[test]
    fn two_way_with_phone_calendar() {
        let mut c = Calendar::default();
        c.handle("add", &json!({ "title": "Dentist", "date": "2030-01-05", "time": "3pm" })).unwrap();
        c.handle("add", &json!({ "title": "Old thing", "date": "2001-01-01" })).unwrap();
        let w = json!({ "from": "2029-12-01", "to": "2030-12-31", "events": [
            { "ext": "E1", "title": "Dentist", "date": "2030-01-05", "time": "15:00" },
            { "ext": "E2", "title": "Flight", "date": "2030-02-01", "time": "08:30", "place": "PHX" } ] });
        let (r, ch) = c.handle("sync", &w).unwrap();
        assert!(ch);
        assert_eq!(c.events.len(), 3);
        assert_eq!(r["push"], json!([])); // Dentist linked, Old thing outside the window
        assert_eq!(c.events[0].ext, "E1");
        let (_, ch) = c.handle("sync", &w).unwrap();
        assert!(!ch);
        c.handle("add", &json!({ "title": "Lunch", "date": "2030-03-01" })).unwrap();
        c.handle("delete", &json!({ "title": "flight" })).unwrap();
        let (r, _) = c.handle("sync", &w).unwrap();
        assert_eq!(r["push"][0]["title"], "Lunch");
        assert_eq!(r["gone"], json!(["E2"]));
        // Moved on the phone; then deleted there.
        let (_, ch) = c.handle("sync", &json!({ "from": "2029-12-01", "to": "2030-12-31", "events": [
            { "ext": "E1", "title": "Dentist", "date": "2030-01-06", "time": "15:00" } ] })).unwrap();
        assert!(ch);
        assert_eq!(c.events.iter().find(|e| e.ext == "E1").unwrap().date, "2030-01-06");
        c.handle("sync", &json!({ "from": "2029-12-01", "to": "2030-12-31", "events": [] })).unwrap();
        assert!(c.events.iter().all(|e| e.ext != "E1"));
        assert!(c.events.iter().any(|e| e.title == "Old thing"));
    }
}
