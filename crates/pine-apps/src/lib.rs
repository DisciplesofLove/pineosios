//! PineOS built-in apps as bus services: calculator (`calc`), `notes`,
//! `clock` (alarms, timers, stopwatch), `calendar`, `contacts`, `files`,
//! `weather`, `browser` and `writer` (Word documents).
//!
//! Each app answers `<app>.view` with a typed [`View`] that the shell draws,
//! and a handful of methods (`notes.add`, `clock.timer`, ...) that both the
//! shell's buttons and Joy's tools call, so anything you can tap, Joy can
//! do. Data is saved as JSON in [`store::data_dir`].

pub mod b64;
pub mod browser;
pub mod calc;
pub mod calendar;
pub mod clock;
pub mod designcraft;
pub mod docx;
pub mod contacts;
pub mod files;
pub mod layout;
pub mod logos;
pub mod log;
pub mod market;
pub mod messages;
pub mod net;
pub mod notes;
pub mod sheets;
pub mod siteicon;
pub mod pdf;
pub mod phone;
pub mod pptx;
pub mod routines;
pub mod slides;
pub mod photo;
pub mod store;
pub mod vector;
pub mod places;
pub mod weather;
pub mod web;
pub mod when;
pub mod writer;
pub mod xlsx;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;

/// Contacts offered for a new text at once, so the Joy chat form below them stays in reach.
const TEXT_TO: usize = 6;

/// App ids, in home screen order. Also the bus service names.
pub const APPS: &[&str] = &["clock", "calendar", "weather", "notes", "calc", "contacts", "files", "browser", "store", "search", "writer", "sheets", "slides", "pdf", "photo", "vector", "layout"];

pub fn is_app(id: &str) -> bool { APPS.contains(&id) }

/// Bus services this crate answers.
pub fn handles(service: &str) -> bool { is_app(service) || service == "apps" || service == "log" }

/// One app's screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "app", rename_all = "lowercase")]
pub enum View {
    Calc(calc::CalcView),
    Notes(notes::NotesView),
    Clock(clock::ClockView),
    Calendar(calendar::CalendarView),
    Contacts(contacts::ContactsView),
    Files(files::FilesView),
    Weather(weather::WeatherView),
    Browser(browser::BrowserView),
    Search(SearchView),
    Store(market::StoreView),
    Writer(writer::WriterView),
    Sheets(sheets::SheetsView),
    Pdf(pdf::PdfView),
    Slides(slides::SlidesView),
    Photo(photo::PhotoView),
    Vector(vector::VectorView),
    Layout(layout::LayoutView),
    Messages(messages::MessagesView),
}

/// One search result. Tapping it calls `search.go` with `kind` and `id`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Hit { pub kind: String, pub id: String, pub title: String, pub sub: String,
    /// A web app's logo: its Android package and web address.
    #[serde(default)] pub package: String, #[serde(default)] pub site: String }

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SearchView { pub query: String, pub hits: Vec<Hit> }

/// Everything on the home screen that search can open: (id, name, other words for it).
const LAUNCH: &[(&str, &str, &str)] = &[
    ("phone", "Phone", "call dial"), ("messages", "Messages", "sms text"), ("browser", "Browser", "web internet chromium"),
    ("camera", "Camera", "photo"), ("clock", "Clock", "alarm timer stopwatch"), ("calendar", "Calendar", "events schedule"),
    ("weather", "Weather", "forecast"), ("notes", "Notes", "lists"), ("writer", "Writer", "word docx document letter office wordcraft"), ("sheets", "Sheets", "excel xlsx csv spreadsheet budget table gridcraft"), ("slides", "Slides", "powerpoint pptx presentation deck slides deckcraft"), ("pdf", "PDF", "pdf acrobat reader pdfcraft"), ("photo", "Photo", "photo picture image edit crop rotate photocraft"), ("vector", "Vector", "vector svg drawing draw logo icon illustration vectorcraft"), ("layout", "Page Layout", "page layout flyer poster brochure magazine designcraft"), ("calc", "Calculator", "math"),
    ("contacts", "Contacts", "people"), ("files", "Files", "documents folders"), ("settings", "Settings", "wifi wi-fi battery joy"),
    ("plan", "My plan", "joy wireless data sim"), ("store", "Joy Store", "apps install play market"),
];

impl View {
    pub fn app(&self) -> &'static str {
        match self {
            View::Calc(_) => "calc", View::Notes(_) => "notes", View::Clock(_) => "clock", View::Calendar(_) => "calendar",
            View::Contacts(_) => "contacts", View::Files(_) => "files", View::Weather(_) => "weather", View::Browser(_) => "browser",
            View::Search(_) => "search", View::Store(_) => "store", View::Writer(_) => "writer", View::Sheets(_) => "sheets", View::Pdf(_) => "pdf", View::Slides(_) => "slides", View::Photo(_) => "photo", View::Vector(_) => "vector", View::Layout(_) => "layout", View::Messages(_) => "messages",
        }
    }

    /// Showing something inside the app (an open note, a subfolder...), so
    /// Back should go back within the app before closing it.
    pub fn inner(&self) -> bool {
        match self {
            View::Notes(v) => v.editing.is_some(),
            View::Contacts(v) => v.open.is_some(),
            View::Files(v) => v.preview.is_some() || !v.path.is_empty(),
            View::Calendar(v) => v.adding || v.open.is_some(),
            View::Writer(v) => v.open.is_some(),
            View::Sheets(v) => v.open.is_some(),
            View::Pdf(v) => v.open.is_some(),
            View::Slides(v) => v.open.is_some(),
            View::Photo(v) => v.open.is_some(),
            View::Vector(v) => v.open.is_some(),
            View::Layout(v) => v.open.is_some(),
            View::Messages(v) => v.open.is_some() || v.adding || v.showing_me,
            _ => false,
        }
    }

    pub fn from_bus(v: &Value) -> Option<View> { serde_json::from_value(v.clone()).ok() }
}

/// Something that went off: an alarm, a timer, an event reminder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Alert { pub app: String, pub title: String, pub body: String }

/// A line for the home screen ("7:00 AM alarm", "72° Sunny").
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Glance { pub app: String, pub icon: String, pub text: String }

pub struct Apps {
    dir: PathBuf,
    pub calc: calc::Calc,
    pub notes: notes::Notes,
    pub clock: clock::Clock,
    pub calendar: calendar::Calendar,
    pub contacts: contacts::Contacts,
    pub files: files::Files,
    pub weather: weather::Weather,
    pub browser: browser::Browser,
    pub store: market::Store,
    pub writer: writer::Writer,
    pub sheets: sheets::Sheets,
    pub pdf: pdf::Pdf,
    pub slides: slides::Slides,
    pub photo: photo::Photo,
    pub vector: vector::Vector,
    pub layout: layout::Layout,
    pub log: log::Log,
    pub phone: phone::Phone,
    search: String,
}

pub(crate) fn arg_str<'a>(a: &'a Value, k: &str) -> Option<&'a str> { a.get(k).and_then(Value::as_str) }
pub(crate) fn arg_u64(a: &Value, k: &str) -> Option<u64> {
    a.get(k).and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())))
}

/// "2:15 PM" today, "Yesterday", "Mon", "Nov 3", "Nov 3, 2025".
pub fn say_when(ms: i64) -> String {
    use chrono::{Datelike, Local, TimeZone};
    let Some(t) = Local.timestamp_millis_opt(ms).single() else { return String::new() };
    let now = Local::now();
    let days = (now.date_naive() - t.date_naive()).num_days();
    match days {
        0 => t.format("%-I:%M %p").to_string(),
        1 => "Yesterday".into(),
        2..=6 => t.format("%A").to_string(),
        _ if t.year() == now.year() => t.format("%b %-d").to_string(),
        _ => t.format("%b %-d, %Y").to_string(),
    }
}

/// "Today 2:15 PM", "Yesterday 9:02 AM", "Nov 3, 6:40 PM": the line above messages sent after a pause.
pub fn say_moment(ms: i64) -> String {
    use chrono::{Local, TimeZone};
    let Some(t) = Local.timestamp_millis_opt(ms).single() else { return String::new() };
    let day = match (Local::now().date_naive() - t.date_naive()).num_days() { 0 => "Today".into(), _ => say_when(ms) };
    format!("{day}{} {}", if day.contains(' ') { "," } else { "" }, t.format("%-I:%M %p"))
}

/// A line like that belongs between two messages: half an hour apart, or on different days.
pub fn paused(before: i64, after: i64) -> bool {
    use chrono::{Local, TimeZone};
    let day = |ms| Local.timestamp_millis_opt(ms).single().map(|t| t.date_naive());
    after - before > 30 * 60_000 || day(before) != day(after)
}

impl Apps {
    pub fn open(dir: PathBuf) -> Self {
        Apps {
            calc: store::load(&dir, "calc"),
            notes: store::load(&dir, "notes"),
            clock: store::load(&dir, "clock"),
            calendar: store::load(&dir, "calendar"),
            contacts: store::load(&dir, "contacts"),
            files: files::Files::new(&dir),
            weather: store::load(&dir, "weather"),
            browser: store::load(&dir, "browser"),
            store: store::load(&dir, "store"),
            writer: { let mut w: writer::Writer = store::load(&dir, "writer"); w.set_root(files::root_dir(&dir)); w },
            sheets: { let mut w: sheets::Sheets = store::load(&dir, "sheets"); w.set_root(files::root_dir(&dir)); w },
            pdf: { let mut w: pdf::Pdf = store::load(&dir, "pdf"); w.set_root(files::root_dir(&dir)); w },
            slides: { let mut w: slides::Slides = store::load(&dir, "slides"); w.set_root(files::root_dir(&dir)); w },
            photo: { let mut w: photo::Photo = store::load(&dir, "photo"); w.set_root(files::root_dir(&dir)); w },
            vector: { let mut w: vector::Vector = store::load(&dir, "vector"); w.set_root(files::root_dir(&dir)); w },
            layout: { let mut w: layout::Layout = store::load(&dir, "layout"); w.set_root(files::root_dir(&dir)); w },
            log: store::load(&dir, "log"),
            phone: Default::default(),
            search: String::new(),
            dir,
        }
    }

    pub fn from_env() -> Self { Self::open(store::data_dir()) }

    /// The phone's own texts (sent and received, from its texting app too) join the log,
    /// with names from Contacts.
    pub fn sync_texts(&mut self, texts: Vec<pine_hal::Text>) {
        if self.log.sync_texts(texts) { let _ = self.save("log"); }
    }

    /// Who a new text can go to: the first contacts with a number that fit what was typed, and the
    /// number itself when one was typed.
    pub fn text_to(&self, who: &str) -> Vec<messages::TextTo> {
        let row = |name: &str, number: &str| messages::TextTo { name: name.into(), number: number.into(), initials: if name.is_empty() { "#".into() } else { contacts::initials(name) }, hue: contacts::hue(if name.is_empty() { number } else { name }) };
        let mut out: Vec<_> = self.contacts.with_numbers(who).into_iter().take(TEXT_TO).map(|c| row(&c.name, &c.phone)).collect();
        let who = who.trim();
        if contacts::is_number(who) && !out.iter().any(|t| log::number_key(&t.number) == log::number_key(who)) { out.insert(0, row("", who)) }
        out
    }

    /// The contact with exactly this name and a number, or a typed number: (name, number).
    pub fn text_recipient(&self, to: &str) -> Option<(String, String)> {
        let to = to.trim();
        if contacts::is_number(to) { return Some((self.name_for(to), to.to_string())) }
        self.contacts.items.iter().find(|c| !c.phone.is_empty() && c.name.eq_ignore_ascii_case(to)).map(|c| (c.name.clone(), c.phone.clone()))
    }

    /// Puts names from Contacts on texts that only have a number yet.
    pub fn name_texts(&mut self) {
        let mut names: std::collections::HashMap<String, String> = Default::default();
        for e in self.log.items.iter().filter(|e| e.kind == "sms") {
            if e.name.is_empty() && !e.number.is_empty() { names.entry(e.number.clone()).or_default(); }
            if !e.group.is_empty() { for n in &e.group { names.entry(n.clone()).or_default(); } }
        }
        for (number, name) in names.iter_mut() { *name = self.name_for(number); }
        // Someone no longer in Contacts keeps the name their texts came with.
        for e in self.log.items.iter().filter(|e| e.kind == "sms" && !e.name.is_empty()) {
            if let Some(n) = names.get_mut(&e.number).filter(|n| n.is_empty()) { *n = e.name.clone() }
        }
        // A chat group only has an address of its own: it's called by who has written in it.
        let mut wrote: std::collections::HashMap<String, Vec<String>> = Default::default();
        for e in self.log.items.iter().filter(|e| e.group.iter().any(|g| g.contains('@')) && !e.number.is_empty()) {
            let who = names.get(&e.number).filter(|n| !n.is_empty()).unwrap_or(&e.number);
            let list = wrote.entry(e.thread()).or_default();
            if !list.contains(who) { list.push(who.clone()) }
        }
        let mut changed = false;
        for e in self.log.items.iter_mut().filter(|e| e.kind == "sms") {
            if e.name.is_empty() { if let Some(n) = names.get(&e.number).filter(|n| !n.is_empty()) { e.name = n.clone(); changed = true } }
            if !e.group.is_empty() {
                let title = if e.group.iter().any(|g| g.contains('@')) { wrote.get(&e.thread()).map_or("Group text".into(), |w| w.join(", ")) } else { e.group.iter().map(|n| names.get(n).filter(|x| !x.is_empty()).unwrap_or(n).as_str()).collect::<Vec<_>>().join(", ") };
                if e.title != title { e.title = title; changed = true }
            }
        }
        if changed { let _ = self.save("log"); }
    }

    /// The call and text log, to read.
    pub fn log(&self) -> &log::Log { &self.log }

    /// Changes the call and text log and saves it.
    pub fn with_log<R>(&mut self, f: impl FnOnce(&mut log::Log) -> R) -> R {
        let r = f(&mut self.log);
        let _ = self.save("log");
        r
    }

    fn save(&self, app: &str) -> Result<(), String> {
        let d = &self.dir;
        match app {
            "calc" => store::save(d, app, &self.calc),
            "notes" => store::save(d, app, &self.notes),
            "clock" => store::save(d, app, &self.clock),
            "calendar" => store::save(d, app, &self.calendar),
            "contacts" => store::save(d, app, &self.contacts),
            "weather" => store::save(d, app, &self.weather),
            "browser" => store::save(d, app, &self.browser),
            "store" => store::save(d, app, &self.store),
            "writer" => store::save(d, app, &self.writer),
            "sheets" => store::save(d, app, &self.sheets),
            "pdf" => store::save(d, app, &self.pdf),
            "slides" => store::save(d, app, &self.slides),
            "photo" => store::save(d, app, &self.photo),
            "vector" => store::save(d, app, &self.vector),
            "layout" => store::save(d, app, &self.layout),
            "log" => store::save(d, app, &self.log),
            _ => Ok(()),
        }
    }

    pub fn view(&self, app: &str) -> Option<View> {
        Some(match app {
            "calc" => View::Calc(self.calc.view()),
            "notes" => View::Notes(self.notes.view()),
            "clock" => View::Clock(self.clock.view()),
            "calendar" => View::Calendar(self.calendar.view()),
            "contacts" => View::Contacts(self.contacts.view()),
            "files" => View::Files(self.files.view()),
            "weather" => View::Weather(self.weather.view()),
            "browser" => View::Browser(self.browser.view()),
            "store" => View::Store(self.store.view()),
            "writer" => View::Writer(self.writer.view()),
            "sheets" => View::Sheets(self.sheets.view()),
            "pdf" => View::Pdf(self.pdf.view()),
            "slides" => View::Slides(self.slides.view()),
            "photo" => View::Photo(self.photo.view()),
            "vector" => View::Vector(self.vector.view()),
            "layout" => View::Layout(self.layout.view()),
            "search" => View::Search(SearchView { query: self.search.clone(), hits: self.search(&self.search) }),
            _ => return None,
        })
    }

    /// One bus call, `service.method`.
    pub fn handle(&mut self, service: &str, method: &str, a: &Value) -> Result<Value, String> {
        if service == "apps" {
            return match method {
                "glance" => Ok(json!(self.glance())),
                "today" => Ok(self.today()),
                "search" => Ok(json!(self.search(arg_str(a, "query").unwrap_or("")))),
                "list" => Ok(json!(APPS)),
                m => Err(format!("unknown method 'apps.{m}'")),
            };
        }
        if method == "view" {
            if a.get("fresh") == Some(&json!(true)) && service == "weather" {
                if let Ok((_, true)) = self.weather.handle("open", a) { let _ = self.save("weather"); }
            }
            return Ok(json!(self.view(service).ok_or_else(|| format!("no app '{service}'"))?));
        }
        let (r, changed) = match service {
            "calc" => match method {
                "press" => { self.calc.press(arg_str(a, "key").ok_or("missing 'key'")?); (json!({}), true) }
                "eval" => {
                    let e = arg_str(a, "expression").or_else(|| arg_str(a, "expr")).ok_or("missing 'expression'")?;
                    let v = calc::eval(e)?;
                    (json!({ "expression": e, "result": calc::format_num(v), "value": v }), false)
                }
                "back" => (json!({}), false),
                m => return Err(format!("The calculator can't '{m}'")),
            },
            "notes" => self.notes.handle(method, a)?,
            "clock" => self.clock.handle(method, a)?,
            "calendar" => self.calendar.handle(method, a)?,
            "contacts" => self.contacts.handle(method, a)?,
            "files" => self.files.handle(method, a)?,
            "weather" => self.weather.handle(method, a)?,
            "writer" => self.writer.handle(method, a)?,
            "sheets" => self.sheets.handle(method, a)?,
            "pdf" => self.pdf.handle(method, a)?,
            "slides" => self.slides.handle(method, a)?,
            "photo" => self.photo.handle(method, a)?,
            "vector" => self.vector.handle(method, a)?,
            "layout" => self.layout.handle(method, a)?,
            "log" => self.log.handle(method, a)?,
            "browser" => self.browser.handle(method, a)?,
            "store" => {
                // "call Mom on WhatsApp": actions that take a phone number go through Contacts.
                let mut a = a.clone();
                if matches!(method, "launch" | "open" | "run") && self.store.action_for(&a).is_some_and(|x| x.takes.as_deref() == Some("phone")) {
                    let q = arg_str(&a, "q").or_else(|| arg_str(&a, "query")).unwrap_or("").trim().to_string();
                    let (who, number) = match self.resolve_number(&q) {
                        Some((name, n)) => (name, n),
                        None if contacts::is_number(&q) => (q.clone(), q.clone()),
                        None => return Err(format!("I don't have a phone number for {q}. Add them in Contacts first.")),
                    };
                    // These links need the full international number. Joy Wireless
                    // is a US carrier, so a bare 10-digit number gets +1.
                    let digits: String = number.chars().filter(char::is_ascii_digit).collect();
                    let digits = match (number.trim().starts_with('+'), digits.len()) {
                        (true, _) => digits,
                        (false, 10) => format!("1{digits}"),
                        (false, n) if n >= 11 => digits.trim_start_matches("00").to_string(),
                        _ => return Err(format!("{who}'s number ({number}) needs its area code first. Fix it in Contacts and ask again.")),
                    };
                    a["q"] = json!(digits);
                    a["who"] = json!(who);
                }
                self.store.handle(method, &a)?
            }
            "search" => match method {
                "find" => { self.search = arg_str(a, "query").unwrap_or("").to_string(); (json!({}), false) }
                "back" => (json!({}), false),
                // Open a result: returns {"open": app}, {"ask": text} for Joy, or a page to launch.
                "go" => {
                    let (kind, id) = (arg_str(a, "kind").unwrap_or(""), arg_str(a, "id").unwrap_or(""));
                    let query = std::mem::take(&mut self.search);
                    match kind {
                        "app" => (json!({ "open": id }), false),
                        "webapp" => (self.store.handle("launch", &json!({ "id": id }))?.0, false),
                        "contact" => { self.contacts.handle("open", &json!({ "id": id }))?; (json!({ "open": "contacts" }), false) }
                        "note" => { self.notes.handle("open", &json!({ "id": id }))?; (json!({ "open": "notes" }), false) }
                        "sheet" => { self.sheets.handle("open", &json!({ "path": id }))?; let _ = self.save("sheets"); (json!({ "open": "sheets" }), false) }
                        "pdf" => { self.pdf.handle("open", &json!({ "path": id }))?; let _ = self.save("pdf"); (json!({ "open": "pdf" }), false) }
                        "deck" => { self.slides.handle("open", &json!({ "path": id }))?; let _ = self.save("slides"); (json!({ "open": "slides" }), false) }
                        "doc" => { self.writer.handle("open", &json!({ "path": id }))?; let _ = self.save("writer"); (json!({ "open": "writer" }), false) }
                        "event" => { self.calendar.handle("open", &json!({ "id": id }))?; (json!({ "open": "calendar" }), false) }
                        "math" => { self.calc.press("C"); for c in id.chars() { self.calc.press(&c.to_string()) } (json!({ "open": "calc" }), false) }
                        "web" => { let r = self.browser.handle("open", &json!({ "url": query }))?.0; let _ = self.save("browser"); (r, false) }
                        "joy" => (json!({ "ask": query }), false),
                        k => return Err(format!("Search can't open '{k}'")),
                    }
                }
                m => return Err(format!("Search can't '{m}'")),
            },
            s => return Err(format!("no app '{s}'")),
        };
        if changed { self.save(service)? }
        Ok(r)
    }

    /// Alarms, timers and reminders that are due now. Call often (the
    /// system does on every bus request; the shells poll every few seconds).
    pub fn due(&mut self) -> Vec<Alert> {
        let now = store::now_ms();
        let mut out = self.clock.due(now);
        if !out.is_empty() { let _ = self.save("clock"); }
        let cal = self.calendar.due(now);
        if !cal.is_empty() { let _ = self.save("calendar"); }
        out.extend(cal);
        out
    }

    /// Alarms, timers and calendar reminders still to come, soonest first.
    pub fn rings(&self) -> Vec<clock::Ring> {
        let mut out = self.clock.rings();
        out.extend(self.calendar.rings(store::now_ms()));
        out.sort_by_key(|r| (r.at, r.id));
        out
    }

    /// Where app data lives.
    pub fn data_dir(&self) -> &std::path::Path { &self.dir }

    /// The contact's name for a number (matching the last 10 digits), or "".
    pub fn name_for(&self, number: &str) -> String {
        let d: String = number.chars().filter(char::is_ascii_digit).collect();
        if d.len() < 3 { return String::new() }
        let tail = &d[d.len().saturating_sub(10)..];
        self.contacts.items.iter().find(|c| { let cd: String = c.phone.chars().filter(char::is_ascii_digit).collect(); !cd.is_empty() && (cd.ends_with(tail) || tail.ends_with(&cd[cd.len().saturating_sub(10)..])) })
            .map(|c| c.name.clone()).unwrap_or_default()
    }

    /// A contact's number for a name, or the input if it already is a number.
    pub fn resolve_number(&self, who: &str) -> Option<(String, String)> {
        if contacts::is_number(who) { return None }
        self.contacts.lookup(who).filter(|c| !c.phone.is_empty()).map(|c| (c.name.clone(), c.phone.clone()))
    }

    /// Apps, contacts, notes and events matching `q`, then the web and Joy.
    pub fn search(&self, q: &str) -> Vec<Hit> {
        let q = q.trim();
        let ql = q.to_lowercase();
        let mut hits = Vec::new();
        if q.is_empty() { return hits }
        let hit = |kind: &str, id: String, title: String, sub: String| Hit { kind: kind.into(), id, title, sub, ..Default::default() };
        if q.chars().any(|c| c.is_ascii_digit()) && q.chars().any(|c| "+-*/^%×÷√".contains(c)) {
            if let Ok(v) = calc::eval(q) { hits.push(hit("math", q.into(), format!("= {}", calc::format_num(v)), "Calculator".into())) }
        }
        for (id, name, words) in LAUNCH {
            if name.to_lowercase().starts_with(&ql) || (ql.len() >= 3 && (name.to_lowercase().contains(&ql) || words.split(' ').any(|w| w.starts_with(&ql)))) {
                hits.push(hit("app", id.to_string(), name.to_string(), "App".into()));
            }
        }
        for a in self.store.installed.iter().filter(|a| a.name.to_lowercase().contains(&ql)) {
            hits.push(Hit { package: a.android.clone().unwrap_or_default(), site: a.url.clone(), ..hit("webapp", a.id.clone(), a.name.clone(), "App".into()) });
        }
        for c in self.contacts.items.iter().filter(|c| c.name.to_lowercase().contains(&ql) || (ql.len() >= 3 && c.phone.replace(' ', "").contains(&ql.replace(' ', "")))).take(4) {
            hits.push(hit("contact", c.id.to_string(), c.name.clone(), if c.phone.is_empty() { "Contact".into() } else { c.phone.clone() }));
        }
        if ql.len() >= 2 {
            for n in self.notes.items.iter().filter(|n| n.title.to_lowercase().contains(&ql) || n.body.to_lowercase().contains(&ql)).take(4) {
                let line = n.body.lines().find(|l| l.to_lowercase().contains(&ql)).unwrap_or("").trim();
                hits.push(hit("note", n.id.to_string(), n.title.clone(), if line.is_empty() || line == n.title { "Note".into() } else { line.chars().take(60).collect() }));
            }
            for (p, _) in self.writer.documents().into_iter().filter(|(p, _)| p.file_stem().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&ql))).take(3) {
                let rel = p.strip_prefix(files::root_dir(&self.dir)).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default();
                hits.push(hit("doc", rel, p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), "Document".into()));
            }
            for (p, _) in self.sheets.files().into_iter().filter(|(p, _)| p.file_stem().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&ql))).take(3) {
                let rel = p.strip_prefix(files::root_dir(&self.dir)).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default();
                hits.push(hit("sheet", rel, p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), "Spreadsheet".into()));
            }
            for (p, _) in self.slides.files().into_iter().filter(|(p, _)| p.file_stem().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&ql))).take(3) {
                let rel = p.strip_prefix(files::root_dir(&self.dir)).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default();
                hits.push(hit("deck", rel, p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), "Slides".into()));
            }
            for (p, _) in self.pdf.documents().into_iter().filter(|(p, _)| p.file_stem().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&ql))).take(3) {
                let rel = p.strip_prefix(files::root_dir(&self.dir)).map(|r| r.to_string_lossy().replace('\\', "/")).unwrap_or_default();
                hits.push(hit("pdf", rel, p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), "PDF".into()));
            }
            let today = chrono::Local::now().date_naive().format("%Y-%m-%d").to_string();
            let mut ev: Vec<&calendar::Event> = self.calendar.events.iter().filter(|e| e.date >= today && (e.title.to_lowercase().contains(&ql) || e.place.to_lowercase().contains(&ql))).collect();
            ev.sort_by(|a, b| a.date.cmp(&b.date));
            for e in ev.into_iter().take(3) {
                let day = chrono::NaiveDate::parse_from_str(&e.date, "%Y-%m-%d").map(calendar::day_label).unwrap_or_default();
                hits.push(hit("event", e.id.to_string(), e.title.clone(), day));
            }
        }
        let web = self.browser.resolve(q).filter(|u| !self.browser.is_search(u)).map(|u| browser::host(&u)).unwrap_or_default();
        hits.push(hit("web", String::new(), if web.is_empty() { format!("Search the web for \"{q}\"") } else { format!("Open {web}") }, "Browser".into()));
        hits.push(hit("joy", String::new(), format!("Ask Joy: {q}"), "Joy".into()));
        hits
    }

    /// The day at a glance, for Joy's briefing.
    pub fn today(&self) -> Value {
        let now = chrono::Local::now();
        let ds = now.date_naive().format("%Y-%m-%d").to_string();
        let mut ev: Vec<&calendar::Event> = self.calendar.events.iter().filter(|e| e.date == ds).collect();
        ev.sort_by(|a, b| a.time.cmp(&b.time));
        let events: Vec<String> = ev.iter().map(|e| match e.time.as_deref().and_then(|t| chrono::NaiveTime::parse_from_str(t, "%H:%M").ok()) {
            Some(t) => format!("{} {}", when::say_time(t), e.title),
            None => e.title.clone(),
        }).collect();
        let weather = self.weather.cache.as_ref().filter(|_| store::now_ms() - self.weather.fetched < 6 * 3600_000)
            .map(|f| self.weather.sentence(f, self.weather.place.as_ref().map(|p| p.name.as_str()).unwrap_or("Outside")));
        let alarm = self.clock.next_alarm().filter(|a| a.next - store::now_ms() < 24 * 3600_000)
            .and_then(|a| chrono::NaiveTime::parse_from_str(&a.time, "%H:%M").ok()).map(when::say_time);
        json!({
            "date": now.format("%A, %B %-d").to_string(),
            "part": match chrono::Timelike::hour(&now) { 5..=11 => "morning", 12..=16 => "afternoon", _ => "evening" },
            "weather": weather,
            "events": events,
            "tomorrow": self.calendar.events.iter().filter(|e| e.date == (now.date_naive() + chrono::Duration::days(1)).format("%Y-%m-%d").to_string()).count(),
            "alarm": alarm,
            "timers": self.clock.timers.len(),
            "pinned": self.notes.items.iter().filter(|n| n.pinned).map(|n| n.title.clone()).collect::<Vec<_>>(),
        })
    }

    pub fn glance(&self) -> Vec<Glance> {
        let mut g = Vec::new();
        let g1 = |app: &str, icon: &str, text: String| Glance { app: app.into(), icon: icon.into(), text };
        if let Some(w) = self.weather.glance() { g.push(g1("weather", "weather", w)) }
        if let Some(t) = self.clock.timers.iter().filter(|t| t.paused_left.is_none()).min_by_key(|t| t.ends) {
            g.push(g1("clock", "timer", format!("Timer ends {}", chrono::TimeZone::timestamp_millis_opt(&chrono::Local, t.ends).single().map(|x| x.format("%-I:%M %p").to_string()).unwrap_or_default())));
        }
        if let Some(e) = self.calendar.next_event() {
            g.push(g1("calendar", "calendar", if e.day == "Today" { format!("{} {}", e.time, e.title) } else { format!("{} {} {}", e.day, e.time, e.title) }));
        }
        if let Some(a) = self.clock.next_alarm() {
            if a.next - store::now_ms() < 24 * 3600_000 {
                let t = chrono::NaiveTime::parse_from_str(&a.time, "%H:%M").map(when::say_time).unwrap_or(a.time.clone());
                g.push(g1("clock", "alarm", format!("Alarm {t}")));
            }
        }
        g
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apps(name: &str) -> Apps {
        let d = std::env::temp_dir().join(format!("pine-apps-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::env::set_var("PINEOS_FILES", d.join("Files"));
        Apps::open(d)
    }

    #[test]
    fn notes_round_trip_and_persist() {
        let mut a = apps("notes");
        a.handle("notes", "add", &json!({ "body": "Buy milk\nand eggs" })).unwrap();
        a.handle("notes", "add", &json!({ "title": "Ideas", "body": "Rust phone" })).unwrap();
        let hits = a.handle("notes", "search", &json!({ "query": "milk" })).unwrap();
        assert_eq!(hits[0]["title"], "Buy milk");
        let again = Apps::open(a.dir.clone());
        assert_eq!(again.notes.items.len(), 2, "saved to disk");
        match a.view("notes").unwrap() { View::Notes(v) => assert_eq!(v.list.len(), 2), v => panic!("{v:?}") }
    }

    #[test]
    fn timers_fire_once() {
        let mut a = apps("clock");
        let id = a.handle("clock", "timer", &json!({ "duration": "5 minutes", "label": "Tea" })).unwrap()["id"].as_u64().unwrap();
        assert!(a.due().is_empty());
        a.clock.timers.iter_mut().for_each(|t| t.ends = store::now_ms() - 1);
        let fired = a.due();
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].title, "Tea");
        assert!(a.due().is_empty());
        assert!(a.handle("clock", "cancel", &json!({ "id": id })).is_err(), "already gone");
        let r = a.handle("clock", "alarm", &json!({ "time": "7:30am", "days": "weekdays" })).unwrap();
        assert_eq!(r["repeat"], "Weekdays");
    }

    #[test]
    fn calendar_and_contacts() {
        let mut a = apps("cal");
        let r = a.handle("calendar", "add", &json!({ "text": "Dentist tomorrow at 3pm" })).unwrap();
        assert_eq!(r["title"], "Dentist");
        assert_eq!(r["time"], "3:00 PM");
        assert_eq!(r["day"], "Tomorrow");
        let up = a.handle("calendar", "upcoming", &json!({})).unwrap();
        assert_eq!(up["events"].as_array().unwrap().len(), 1);
        a.handle("contacts", "add", &json!({ "name": "Mom", "phone": "+1 555 0100" })).unwrap();
        let w = a.handle("store", "run", &json!({ "app": "whatsapp", "q": "mom" })).unwrap();
        assert_eq!(w["launch"], "https://wa.me/15550100");
        assert!(w["hint"].as_str().unwrap().contains("chat with Mom"));
        assert!(a.handle("store", "run", &json!({ "app": "whatsapp", "q": "nobody" })).is_err());
        assert_eq!(a.handle("store", "run", &json!({ "app": "whatsapp", "q": "(212) 555-0100" })).unwrap()["launch"], "https://wa.me/12125550100");
        assert!(a.handle("store", "run", &json!({ "app": "whatsapp", "q": "555 0100" })).unwrap_err().contains("area code"));
        assert_eq!(a.resolve_number("mom").unwrap().1, "+1 555 0100");
        assert_eq!(a.resolve_number("+15550100"), None);
        assert!(a.handle("contacts", "add", &json!({ "name": "X", "phone": "call me" })).is_err());
    }

    #[test]
    fn views_serialize_round_trip() {
        let mut a = apps("views");
        a.handle("calc", "press", &json!({ "key": "7" })).unwrap();
        for app in APPS {
            let v = a.handle(app, "view", &json!({})).unwrap();
            assert_eq!(View::from_bus(&v).unwrap().app(), *app, "{v}");
        }
        a.handle("files", "mkdir", &json!({ "name": "Trips" })).unwrap();
        a.handle("files", "write", &json!({ "name": "hello.txt", "text": "hi" })).unwrap();
        assert_eq!(a.handle("files", "read", &json!({ "path": "Documents/hello.txt" })).unwrap()["text"], "hi");
        assert!(a.files.handle("read", &json!({ "path": "../../etc/passwd" })).is_err(), "can't climb out of the root");
        let r = a.handle("browser", "open", &json!({ "url": "pine64.org" })).unwrap();
        assert_eq!(r["launch"], "https://pine64.org");
    }
}
