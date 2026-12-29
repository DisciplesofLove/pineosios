//! Screens for the built-in apps (crates/pine-apps). Pure components: they
//! draw a [`View`]. Taps are plain data attributes, read by `assets/apps.js`
//! in both the Linux window and the Android/iOS web view:
//!
//! * `data-call="notes.save"` + `data-args='{"id":3}'` calls that bus method;
//!   with `data-submit`, the named fields of the enclosing `[data-form]` are
//!   added to the arguments;
//! * `data-live="notes.find"` on an input searches as you type;
//! * `data-confirm="Tap again"` asks for a second tap first;
//! * `data-open="clock"` opens an app;
//! * `data-until` / `data-since` make countdowns and the stopwatch tick.
use crate::icon;
use dioxus::prelude::*;
use pine_apps::{market::StoreView, SearchView, browser::BrowserView, calc::CalcView, calendar::CalendarView, clock::ClockView, contacts::ContactsView, files::FilesView, notes::NotesView, phone::PhoneView, weather::WeatherView, writer::WriterView, sheets::SheetsView, pdf::PdfView, slides::SlidesView, photo::PhotoView, vector::VectorView, messages::MessagesView, View};
use serde_json::{json, Value};

pub const APPS_CSS: &str = include_str!("../assets/apps.css");
pub const APPS_JS: &str = include_str!("../assets/apps.js");

fn args(v: Value) -> String { v.to_string() }

pub fn title(v: &View) -> &'static str {
    match v {
        View::Calc(_) => "Calculator", View::Notes(_) => "Notes", View::Clock(_) => "Clock", View::Calendar(_) => "Calendar",
        View::Contacts(_) => "Contacts", View::Files(_) => "Files", View::Weather(_) => "Weather", View::Browser(_) => "Browser",
        View::Search(_) => "Search", View::Store(_) => "Joy Store", View::Writer(_) => "Writer", View::Sheets(_) => "Sheets", View::Pdf(_) => "PDF", View::Slides(_) => "Slides", View::Photo(_) => "Photo", View::Vector(_) => "Vector", View::Layout(_) => "Page Layout", View::Messages(_) => "Messages",
    }
}

#[component]
pub fn AppBody(view: View) -> Element {
    match view {
        View::Calc(v) => rsx! { Calc { v } },
        View::Notes(v) => rsx! { Notes { v } },
        View::Clock(v) => rsx! { Clock { v } },
        View::Calendar(v) => rsx! { Calendar { v } },
        View::Contacts(v) => rsx! { Contacts { v } },
        View::Files(v) => rsx! { Files { v } },
        View::Weather(v) => rsx! { Weather { v } },
        View::Browser(v) => rsx! { Browser { v } },
        View::Search(v) => rsx! { SearchPage { v } },
        View::Store(v) => rsx! { Store { v } },
        View::Writer(v) => rsx! { Writer { v } },
        View::Sheets(v) => rsx! { Sheets { v } },
        View::Pdf(v) => rsx! { Pdf { v } },
        View::Slides(v) => rsx! { Slides { v } },
        View::Photo(v) => rsx! { Photo { v } },
        View::Vector(v) => rsx! { Vector { v } },
        View::Layout(v) => rsx! { Layout { v } },
        View::Messages(v) => rsx! { Messages { v } },
    }
}

const PLUS: &str = "M12 5v14M5 12h14";
const TRASH: &str = "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13";
const SEARCH: &str = "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4-4";

#[component]
fn Search(id: &'static str, live: &'static str, value: String, placeholder: String) -> Element {
    rsx! {
        label { class: "a-search p-glass",
            {icon(SEARCH)}
            input { id, r#type: "search", placeholder, value: "{value}", "data-live": live, "data-keep": "1", autocomplete: "off" }
        }
    }
}

// ---------------------------------------------------------------- Calculator

#[component]
fn Calc(v: CalcView) -> Element {
    let key = |k: &'static str, class: &'static str| rsx! {
        button { key: "{k}", class: "a-key {class}", "data-call": "calc.press", "data-args": args(json!({ "key": k })), "{k}" }
    };
    let rows: [[(&str, &str); 4]; 5] = [
        [("AC", "fn"), ("±", "fn"), ("%", "fn"), ("÷", "op")],
        [("7", ""), ("8", ""), ("9", ""), ("×", "op")],
        [("4", ""), ("5", ""), ("6", ""), ("−", "op")],
        [("1", ""), ("2", ""), ("3", ""), ("+", "op")],
        [("⌫", "fn"), ("0", ""), (".", ""), ("=", "eq")],
    ];
    rsx! {
        div { class: "a-calc",
            div { class: "a-calc-screen p-glass",
                small { "{v.last}" }
                div { class: "a-calc-expr", "{v.expr}" }
                div { class: if v.error { "a-calc-out err" } else { "a-calc-out" }, "{v.preview}" }
            }
            button { class: if v.sci { "a-chip on" } else { "a-chip" }, "data-call": "calc.press", "data-args": args(json!({"key":"sci"})), "Scientific" }
            if v.sci {
                div { class: "a-keys sci",
                    for k in ["sin", "cos", "tan", "√", "x²", "^", "(", ")", "ln", "log", "π", "!"] { {key(k, "fn")} }
                }
            }
            div { class: "a-keys",
                for row in rows { for (k, c) in row { {key(k, c)} } }
            }
            if !v.history.is_empty() {
                h4 { "History" }
                for (i, (e, r)) in v.history.iter().enumerate() {
                    button { key: "{i}", class: "p-row p-glass a-hist", "data-call": "calc.press", "data-args": args(json!({ "key": r })),
                        span { "{e}" } b { "= {r}" }
                    }
                }
                button { class: "a-link", "data-call": "calc.press", "data-args": args(json!({"key":"clear-history"})), "Clear history" }
            }
        }
    }
}

// --------------------------------------------------------------------- Notes

#[component]
fn Notes(v: NotesView) -> Element {
    if let Some(n) = v.editing {
        let ver = format!("{}:{}", n.id, n.when);
        return rsx! {
            div { class: "a-editor p-glass", "data-form": "1",
                input { id: "note-title", name: "title", class: "a-note-title", placeholder: "Title", value: "{n.title}", "data-keep": "1", "data-ver": "{ver}" }
                textarea { id: "note-body", name: "body", placeholder: "Start typing…", "data-keep": "1", "data-ver": "{ver}", "{n.body}" }
                if !n.when.is_empty() { small { "Edited {n.when}" } }
                div { class: "a-btns",
                    if n.id > 0 {
                        button { class: "a-icon-btn", aria_label: "Delete", "data-call": "notes.delete", "data-args": args(json!({ "id": n.id })), "data-confirm": "Tap again to delete", {icon(TRASH)} }
                        button { class: if n.pinned { "a-chip on" } else { "a-chip" }, "data-call": "notes.pin", "data-args": args(json!({ "id": n.id })), if n.pinned { "Pinned" } else { "Pin" } }
                    }
                    div { class: "p-gap" }
                    button { class: "primary", "data-call": "notes.save", "data-args": args(json!({ "id": n.id })), "data-submit": "1", "Save" }
                }
            }
        };
    }
    rsx! {
        div { class: "a-bar",
            Search { id: "notes-q", live: "notes.find", value: v.query.clone(), placeholder: "Search notes".to_string() }
            button { class: "a-fab", aria_label: "New note", "data-call": "notes.new", {icon(PLUS)} }
        }
        if v.list.is_empty() {
            div { class: "a-empty",
                i { {icon("M6 3h9l4 4v14H6zM9 9h6M9 13h6M9 17h4")} }
                b { if v.total == 0 { "No notes yet" } else { "Nothing matches" } }
                span { "Tap + to write one, or ask Joy: \"add a note…\" or \"add eggs to my shopping list\"." }
            }
        }
        div { class: "a-notes",
            for n in v.list.iter() {
                button { key: "{n.id}", class: if n.pinned { "a-note-card p-glass pinned" } else { "a-note-card p-glass" }, "data-call": "notes.open", "data-args": args(json!({ "id": n.id })),
                    b { "{n.title}" }
                    if !n.snippet.is_empty() { span { "{n.snippet}" } }
                    small { "{n.when}" }
                }
            }
        }
    }
}

// --------------------------------------------------------------------- Clock

#[component]
fn Clock(v: ClockView) -> Element {
    let tab = |id: &'static str, label: &'static str| {
        let on = v.tab == id;
        rsx! { button { key: "{id}", class: if on { "on" } else { "" }, "data-call": "clock.tab", "data-args": args(json!({ "tab": id })), "{label}" } }
    };
    rsx! {
        div { class: "a-tabs p-glass", {tab("alarms", "Alarms")} {tab("timers", "Timers")} {tab("stopwatch", "Stopwatch")} }
        match v.tab.as_str() {
            "timers" => rsx! {
                for t in v.timers.iter() {
                    div { key: "{t.id}", class: "a-timer p-glass",
                        div { class: "a-ring", style: "--pct: {t.pct}",
                            b { "data-until": if t.paused { String::new() } else { t.ends.to_string() }, {pine_apps::clock::say_left(t.left_ms)} }
                        }
                        div { class: "a-timer-info",
                            b { if t.label.is_empty() { "Timer" } else { "{t.label}" } }
                            small { "{t.total}" if t.paused { " · paused" } }
                        }
                        div { class: "a-btns",
                            button { class: "a-chip", "data-call": if t.paused { "clock.resume" } else { "clock.pause" }, "data-args": args(json!({ "id": t.id })), if t.paused { "Resume" } else { "Pause" } }
                            button { class: "a-icon-btn", aria_label: "Cancel timer", "data-call": "clock.cancel", "data-args": args(json!({ "id": t.id })), "×" }
                        }
                    }
                }
                h4 { "Start a timer" }
                div { class: "a-presets",
                    for (s, l) in v.presets.iter() {
                        button { key: "{s}", class: "a-chip", "data-call": "clock.timer", "data-args": args(json!({ "seconds": s })), "{l}" }
                    }
                }
                div { class: "a-form p-glass", "data-form": "1",
                    input { id: "timer-min", name: "duration", placeholder: "Minutes, or 1h 30m", inputmode: "text", "data-keep": "1", "data-enter": "1" }
                    input { id: "timer-label", name: "label", placeholder: "Label (optional)", "data-keep": "1", "data-enter": "1" }
                    button { class: "primary", "data-call": "clock.timer", "data-submit": "1", "data-clear": "1", "Start" }
                }
            },
            "stopwatch" => rsx! {
                div { class: "a-stopwatch",
                    div { class: "a-sw-time", "data-since": v.since.map(|s| s.to_string()).unwrap_or_default(), "data-base": "{v.elapsed_ms}",
                        {pine_apps::clock::say_stopwatch(v.elapsed_ms)} }
                    div { class: "a-btns center",
                        button { class: "a-round", "data-call": "clock.stopwatch", "data-args": if v.running { args(json!({"do":"lap"})) } else { args(json!({"do":"reset"})) },
                            if v.running { "Lap" } else { "Reset" } }
                        button { class: if v.running { "a-round stop" } else { "a-round go" }, "data-call": "clock.stopwatch", "data-args": args(json!({"do":"toggle"})),
                            if v.running { "Stop" } else { "Start" } }
                    }
                    for (i, l) in v.laps.iter().enumerate() { div { key: "{i}", class: "p-row p-glass", span { "{l}" } } }
                }
            },
            _ => rsx! {
                if v.alarms.is_empty() {
                    div { class: "a-empty small", b { "No alarms" } span { "Add one below, or ask Joy: \"wake me up at 6:30\"." } }
                }
                for a in v.alarms.iter() {
                    div { key: "{a.id}", class: if a.enabled { "a-alarm p-glass" } else { "a-alarm p-glass off" },
                        div {
                            b { "{a.time}" }
                            small { if a.label.is_empty() { "{a.repeat}" } else { "{a.label} · {a.repeat}" } " · {a.next}" }
                        }
                        button { class: if a.enabled { "a-switch on" } else { "a-switch" }, role: "switch", aria_label: "Alarm on", "data-call": "clock.toggle", "data-args": args(json!({ "id": a.id })), i {} }
                        button { class: "a-icon-btn", aria_label: "Delete alarm", "data-call": "clock.cancel", "data-args": args(json!({ "id": a.id })), "data-confirm": "Delete?", {icon(TRASH)} }
                    }
                }
                h4 { "New alarm" }
                div { class: "a-form p-glass", "data-form": "1",
                    input { id: "alarm-time", name: "time", r#type: "time", value: "07:00", "data-keep": "1" }
                    input { id: "alarm-label", name: "label", placeholder: "Label (optional)", "data-keep": "1", "data-enter": "1" }
                    select { id: "alarm-days", name: "days", "data-keep": "1",
                        option { value: "", "Once" } option { value: "weekdays", "Weekdays" } option { value: "weekends", "Weekends" } option { value: "every day", "Every day" }
                    }
                    button { class: "primary", "data-call": "clock.alarm", "data-submit": "1", "Add alarm" }
                }
            },
        }
    }
}

// ------------------------------------------------------------------ Calendar

#[component]
fn Calendar(v: CalendarView) -> Element {
    if let Some(e) = v.open { return rsx! { EventPage { e } } }
    if v.adding {
        return rsx! {
            div { class: "a-form p-glass col", "data-form": "1",
                label { "What" input { id: "ev-title", name: "title", placeholder: "Lunch with Sam", "data-keep": "1" } }
                label { "Day" input { id: "ev-date", name: "date", r#type: "date", value: "{v.selected}", "data-keep": "1" } }
                label { "Time (leave empty for all day)" input { id: "ev-time", name: "time", r#type: "time", "data-keep": "1" } }
                label { "Where" input { id: "ev-place", name: "place", placeholder: "Optional", "data-keep": "1" } }
                div { class: "a-btns",
                    button { "data-call": "calendar.back", "Cancel" }
                    div { class: "p-gap" }
                    button { class: "primary", "data-call": "calendar.add", "data-args": args(json!({"ui":true})), "data-submit": "1", "data-clear": "1", "Add event" }
                }
            }
        };
    }
    rsx! {
        div { class: "a-cal p-glass",
            div { class: "a-cal-head",
                button { class: "a-icon-btn", aria_label: "Previous month", "data-call": "calendar.month", "data-args": args(json!({"delta":-1})), {icon("M15 5l-7 7 7 7")} }
                b { "{v.month}" }
                button { class: "a-icon-btn", aria_label: "Next month", "data-call": "calendar.month", "data-args": args(json!({"delta":1})), {icon("M9 5l7 7-7 7")} }
            }
            div { class: "a-cal-grid",
                for (i, d) in ["S", "M", "T", "W", "T", "F", "S"].iter().enumerate() { small { key: "h{i}", "{d}" } }
                for week in v.weeks.iter() {
                    for d in week.iter() {
                        button { key: "{d.date}", class: format!("a-day{}{}{}", if d.in_month { "" } else { " out" }, if d.today { " today" } else { "" }, if d.selected { " sel" } else { "" }),
                            "data-call": "calendar.select", "data-args": args(json!({ "date": d.date })),
                            "{d.day}"
                            if d.busy > 0 { i { class: "a-dots", for n in 0..d.busy { em { key: "{n}" } } } }
                        }
                    }
                }
            }
        }
        div { class: "a-bar",
            h4 { class: "grow", "{v.selected_label}" }
            button { class: "a-chip", "data-call": "calendar.today", "Today" }
            button { class: "a-fab", aria_label: "New event", "data-call": "calendar.new", {icon(PLUS)} }
        }
        if v.events.is_empty() { p { class: "a-quiet", "Nothing planned. Tap + or ask Joy: \"add dentist tomorrow at 3pm to my calendar\"." } }
        for e in v.events.iter() { EventRow { key: "{e.id}", e: e.clone(), del: true } }
        if !v.upcoming.is_empty() {
            h4 { "Coming up" }
            for e in v.upcoming.iter() { EventRow { key: "u{e.id}", e: e.clone(), del: false } }
        }
    }
}

/// One event, opened: everything known about it.
#[component]
fn EventPage(e: pine_apps::calendar::EventPage) -> Element {
    let place = e.place.trim().to_lowercase();
    let online = ["http://", "https://", "www."].iter().any(|p| place.starts_with(p));
    rsx! {
        div { class: "a-evpage p-glass",
            h3 { "{e.title}" }
            div { class: "a-evline", {icon("M4 6h16v14H4zM4 10h16M8 3v4M16 3v4")}
                div { b { "{e.day}" } span { "{e.time}" } if !e.repeats.is_empty() { small { "{e.repeats}" } } }
            }
            if !e.place.is_empty() {
                div { class: "a-evline", {icon("M12 21s7-6.3 7-11a7 7 0 0 0-14 0c0 4.7 7 11 7 11zM12 7.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5z")}
                    div { span { Words { text: e.place.clone() } } }
                }
            }
            if !e.guests.is_empty() {
                div { class: "a-evline", {icon("M12 4a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM4 20a8 8 0 0 1 16 0")}
                    div { for (i, g) in e.guests.iter().enumerate() { span { key: "{i}", "{g.name}" if !g.status.is_empty() { small { " · {g.status}" } } } } }
                }
            }
            if !e.notes.is_empty() {
                div { class: "a-evline", {icon("M5 7h14M5 12h14M5 17h9")}
                    div { span { class: "a-evnotes", Words { text: e.notes.clone() } } }
                }
            }
            if !e.calendar.is_empty() { small { class: "a-evcal", "Calendar: {e.calendar}" } }
        }
        div { class: "a-btns",
            if !e.place.is_empty() && !online { button { class: "primary", "data-call": "maps.go", "data-args": args(json!({ "to": e.place })), "Directions" } }
            div { class: "p-gap" }
            button { class: "a-evdel", "data-call": "calendar.delete", "data-args": args(json!({ "id": e.id })), "data-confirm": "Tap again to delete", "Delete" }
        }
    }
}

#[component]
fn EventRow(e: pine_apps::calendar::EventRow, del: bool) -> Element {
    rsx! {
        div { class: "a-event p-glass",
            i {}
            button { class: "a-evopen grow", "data-call": "calendar.open", "data-args": args(json!({ "id": e.id })),
                b { "{e.title}" }
                small { if del { "{e.time}" } else { "{e.day} · {e.time}" } if !e.place.is_empty() { " · {e.place}" } }
            }
            if del {
                button { class: "a-icon-btn", aria_label: "Delete event", "data-call": "calendar.delete", "data-args": args(json!({ "id": e.id })), "data-confirm": "Delete?", {icon(TRASH)} }
            } else {
                button { class: "a-icon-btn", aria_label: "Open event", "data-call": "calendar.open", "data-args": args(json!({ "id": e.id })), {icon("M9 5l7 7-7 7")} }
            }
        }
    }
}

// ------------------------------------------------------------------ Contacts

#[component]
fn Avatar(initials: String, hue: u16, big: bool) -> Element {
    rsx! { i { class: if big { "a-avatar big" } else { "a-avatar" }, style: "--h: {hue}", "{initials}" } }
}

#[component]
fn Contacts(v: ContactsView) -> Element {
    if let Some(c) = v.open.clone() {
        if v.editing {
            let ver = c.id.to_string();
            return rsx! {
                div { class: "a-form p-glass col", "data-form": "1",
                    label { "Name" input { id: "ct-name", name: "name", value: "{c.name}", placeholder: "Sam Lee", "data-keep": "1", "data-ver": "{ver}", autocapitalize: "words" } }
                    label { "Phone" input { id: "ct-phone", name: "phone", r#type: "tel", value: "{c.phone}", placeholder: "+1 555 0100", "data-keep": "1", "data-ver": "{ver}" } }
                    label { "Email" input { id: "ct-email", name: "email", r#type: "email", value: "{v.email}", placeholder: "Optional", "data-keep": "1", "data-ver": "{ver}" } }
                    div { class: "a-btns",
                        button { "data-call": "contacts.back", "Cancel" }
                        div { class: "p-gap" }
                        button { class: "primary", "data-call": "contacts.save", "data-args": args(json!({ "id": c.id })), "data-submit": "1", "Save" }
                    }
                }
            };
        }
        return rsx! {
            div { class: "a-person",
                Avatar { initials: c.initials.clone(), hue: c.hue, big: true }
                h3 { "{c.name}" }
                if !c.phone.is_empty() { span { "{c.phone}" } }
                if !v.email.is_empty() { span { "{v.email}" } }
            }
            div { class: "a-actions",
                if !c.phone.is_empty() {
                    button { class: "a-action go", "data-call": "phone.dial", "data-args": args(json!({ "number": c.phone })), {icon("M5 4h4l2 5-2.5 1.5a11 11 0 0 0 5 5L15 13l5 2v4a2 2 0 0 1-2 2A16 16 0 0 1 3 6a2 2 0 0 1 2-2")} span { "Call" } }
                }
                button { class: if c.favorite { "a-action on" } else { "a-action" }, "data-call": "contacts.favorite", "data-args": args(json!({ "id": c.id })), {icon("M12 3l2.7 5.6 6.1.8-4.5 4.2 1.1 6L12 16.8 6.6 19.6l1.1-6L3.2 9.4l6.1-.8z")} span { if c.favorite { "Favorite" } else { "Add to favorites" } } }
                button { class: "a-action", "data-call": "contacts.edit", {icon("M4 20h4L19 9l-4-4L4 16zM14 6l4 4")} span { "Edit" } }
            }
            if !c.phone.is_empty() {
                h4 { "Send a text" }
                div { class: "a-form p-glass", "data-form": "1",
                    input { id: "ct-sms", name: "body", placeholder: "Message to {c.name}", "data-keep": "1", "data-ver": "{c.id}", "data-enter": "1" }
                    button { class: "primary", "data-call": "sms.send", "data-args": args(json!({ "to": c.phone })), "data-submit": "1", "data-clear": "1", "Send" }
                }
            }
            button { class: "a-link danger", "data-call": "contacts.delete", "data-args": args(json!({ "id": c.id })), "data-confirm": "Tap again to delete {c.name}", "Delete contact" }
        };
    }
    rsx! {
        div { class: "a-bar",
            Search { id: "contacts-q", live: "contacts.find", value: v.query.clone(), placeholder: format!("Search {} contacts", v.total) }
            button { class: "a-fab", aria_label: "New contact", "data-call": "contacts.new", {icon(PLUS)} }
        }
        if v.list.is_empty() {
            div { class: "a-empty",
                i { {icon("M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM4 21a8 8 0 0 1 16 0")} }
                b { if v.total == 0 { "No contacts yet" } else { "Nobody matches" } }
                span { "Tap + to add someone. Then you can say \"call Mom\" or \"text Sam I'm on my way\"." }
            }
        }
        for c in v.list.iter() {
            button { key: "{c.id}", class: "a-contact", "data-call": "contacts.open", "data-args": args(json!({ "id": c.id })),
                Avatar { initials: c.initials.clone(), hue: c.hue, big: false }
                div { class: "grow", b { "{c.name}" if c.favorite { " ★" } } small { "{c.phone}" } }
            }
        }
    }
}

// --------------------------------------------------------------------- Phone

pub(crate) const CALL: &str = "M5 4h4l2 5-2.5 1.5a11 11 0 0 0 5 5L15 13l5 2v4a2 2 0 0 1-2 2A16 16 0 0 1 3 6a2 2 0 0 1 2-2";
const CHAT: &str = "M4 5h16v11H9l-5 4z";

/// A person to call: tapping the row calls, the button at the end texts.
#[component]
fn CallTo(number: String, name: String, initials: String, hue: u16, missed: bool, line: Element) -> Element {
    let who = if name.is_empty() { number.clone() } else { name };
    rsx! {
        div { class: if missed { "a-callto missed" } else { "a-callto" },
            button { class: "a-contact", disabled: number.is_empty(), aria_label: if number.is_empty() { "{who}" } else { "Call {who}" },
                "data-call": "phone.dial", "data-args": args(json!({ "number": number })),
                Avatar { initials, hue, big: false }
                div { class: "grow", b { "{who}" } small { {line} } }
                if !number.is_empty() { i { class: "a-callicon", {icon(CALL)} } }
            }
            if !number.is_empty() {
                button { class: "a-icon-btn", aria_label: "Text {who}", "data-call": "phone.text", "data-args": args(json!({ "to": number })), {icon(CHAT)} }
            }
        }
    }
}

/// Opens Joy's page in the phone's Settings, where its permissions are.
#[component]
fn Allow() -> Element {
    rsx! { button { class: "a-link", "data-call": "phone.allow", "Open Joy's permissions" } }
}

/// What a call is doing, in words; the page counts the time up from `since` when it is known.
pub(crate) fn call_words(c: &pine_apps::phone::CallView) -> &'static str {
    match c.state.as_str() { "ringing" => "Incoming call", "dialing" => "Calling…", _ => "In call" }
}

/// A call is on: who with, for how long, and one big End.
#[component]
fn OnCall(c: pine_apps::phone::CallView) -> Element {
    let ringing = c.state == "ringing";
    rsx! {
        div { class: "p-oncall",
            Avatar { initials: c.initials.clone(), hue: c.hue, big: true }
            h3 { if c.who.is_empty() { "Phone call" } else { "{c.who}" } }
            if !c.number.is_empty() { span { "{c.number}" } }
            p { class: "p-callstate", "data-base": "0", "data-since": "{c.since}", {call_words(&c)} }
            div { class: "p-oncall-row",
                if ringing { button { class: "p-call answer", "data-call": "phone.answer", "Answer" } }
                button { class: "p-call end", onclick: move |_| crate::act(crate::Action::HangUp), if ringing { "Decline" } else { "End" } }
            }
            if c.can_show { button { class: "a-chip", "data-call": "phone.show", "Speaker, mute and keypad" } }
        }
    }
}

#[component]
pub fn Phone(v: PhoneView) -> Element {
    if let Some(c) = v.call { return rsx! { OnCall { c } } }
    rsx! {
        div { class: "a-tabs p-glass a-phonetabs",
            for (id, label) in [("recents", "Recents"), ("contacts", "Contacts"), ("keypad", "Keypad")] {
                button { key: "{id}", class: if v.tab == id { "on" } else { "" }, "data-call": "phone.tab", "data-args": args(json!({ "tab": id })), "{label}" }
            }
        }
        if v.offer_app {
            div { class: "a-form p-glass col a-phoneapp",
                b { "Get Joy's own call screen" }
                small { "Make Joy your phone app and calls show here: who it is, Answer, Decline, and a button to let Joy take it. Your ringtone and emergency calls work as before, and you can change it back any time in your phone's default apps." }
                div { class: "a-btns",
                    button { class: "a-link", "data-call": "phone.later", "Not now" }
                    div { class: "p-gap" }
                    button { class: "primary", "data-call": "phone.setup", "Make Joy my phone app" }
                }
            }
        }
        match v.tab.as_str() {
            "recents" => rsx! {
                if !v.trouble.is_empty() {
                    div { class: "a-empty small", b { "Your phone's calls aren't here" } span { "{v.trouble}" } if v.can_allow { Allow {} } }
                } else if v.recents.is_empty() {
                    div { class: "a-empty", i { {icon(CALL)} } b { "No calls yet" } span { "Calls you make and get show up here. Tap one to call back." } }
                }
                for (i, c) in v.recents.iter().enumerate() {
                    CallTo { key: "{i}", number: c.number.clone(), name: c.name.clone(), initials: c.initials.clone(), hue: c.hue, missed: c.direction == "missed",
                        line: rsx! {
                            span { class: "a-dir", match c.direction.as_str() { "out" => "↗ Outgoing", "missed" => "↙ Missed", _ => "↙ Incoming" } }
                            if c.count > 1 { " ({c.count})" }
                            " · {c.when}"
                            if !c.length.is_empty() { " · {c.length}" }
                        }
                    }
                }
            },
            "contacts" => rsx! {
                div { class: "a-bar",
                    Search { id: "phone-q", live: "phone.find", value: v.query.clone(), placeholder: format!("Search {} contacts", v.total) }
                    button { class: "a-fab", aria_label: "New contact", "data-call": "phone.new", {icon(PLUS)} }
                }
                if v.people.is_empty() {
                    div { class: "a-empty",
                        i { {icon("M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM4 21a8 8 0 0 1 16 0")} }
                        b { if v.total == 0 { "No contacts yet" } else { "Nobody matches" } }
                        if v.total == 0 && v.can_allow {
                            span { "Tap + to add someone. If your phone already has contacts, let Joy see them: tap below, then Permissions, and allow Contacts." }
                            Allow {}
                        } else if v.total == 0 { span { "Tap + to add someone." } }
                    }
                }
                for c in v.people.iter() {
                    CallTo { key: "{c.id}", number: c.phone.clone(), name: c.name.clone(), initials: c.initials.clone(), hue: c.hue, missed: false,
                        line: rsx! { if c.phone.is_empty() { "No number" } else { "{c.phone}" } if c.favorite { " ★" } }
                    }
                }
            },
            _ => rsx! { crate::Dialer { people: v.dialable.clone(), last: v.last.clone() } },
        }
    }
}

// --------------------------------------------------------------------- Files

fn file_icon(kind: &str) -> &'static str {
    match kind {
        "folder" => "M3 6h6l2 2h10v11H3z",
        "image" => "M4 5h16v14H4zM4 15l4-4 4 4 3-3 5 5M15 9h.01",
        "audio" => "M9 18V6l10-2v12M9 18a3 3 0 1 1-3-3 3 3 0 0 1 3 3zM19 16a3 3 0 1 1-3-3 3 3 0 0 1 3 3",
        "video" => "M4 6h12v12H4zM16 10l5-3v10l-5-3",
        "text" | "pdf" => "M6 3h9l4 4v14H6zM9 12h6M9 16h6",
        "archive" => "M5 4h14v16H5zM12 4v8M10 6h2M12 8h2M10 10h2",
        _ => "M6 3h9l4 4v14H6z",
    }
}

#[component]
fn Files(v: FilesView) -> Element {
    rsx! {
        nav { class: "a-crumbs",
            for (i, (name, path)) in v.crumbs.iter().enumerate() {
                if i > 0 { span { "›" } }
                button { "data-call": "files.cd", "data-args": args(json!({ "path": path })), "{name}" }
            }
        }
        if let Some(p) = v.preview.clone() {
            div { class: "a-preview p-glass",
                div { class: "a-file-head",
                    i { class: "a-file-icon {p.kind}", {icon(file_icon(&p.kind))} }
                    div { class: "grow", b { "{p.name}" } small { "{p.size}" } }
                    button { class: "a-icon-btn", aria_label: "Delete file", "data-call": "files.delete", "data-args": args(json!({ "path": p.path })), "data-confirm": "Delete?", {icon(TRASH)} }
                }
                match p.text {
                    Some(t) => rsx! { pre { "{t}" } },
                    None => rsx! { p { class: "a-quiet", "PineOS can't show this kind of file yet." } },
                }
            }
        } else {
            if let Some(e) = &v.error { p { class: "a-quiet", "{e}" } }
            if v.entries.is_empty() && v.error.is_none() { p { class: "a-quiet", "This folder is empty." } }
            for e in v.entries.iter() {
                button { key: "{e.path}", class: "a-file", "data-call": "files.open", "data-args": args(json!({ "path": e.path })),
                    i { class: "a-file-icon {e.kind}", {icon(file_icon(&e.kind))} }
                    div { class: "grow", b { "{e.name}" } small { "{e.size}" if !e.when.is_empty() { " · {e.when}" } } }
                }
            }
            h4 { "New folder" }
            div { class: "a-form p-glass", "data-form": "1",
                input { id: "files-new", name: "name", placeholder: "Folder name", "data-keep": "1", "data-enter": "1" }
                button { "data-call": "files.mkdir", "data-submit": "1", "data-clear": "1", "Make" }
            }
        }
    }
}

// ------------------------------------------------------------------- Weather

pub fn weather_icon(kind: &str) -> &'static str {
    const CLOUD: &str = "M7 18h10a4 4 0 0 0 .4-8 6 6 0 0 0-11.6 1.5A3.3 3.3 0 0 0 7 18z";
    match kind {
        "sun" => "M12 7a5 5 0 1 0 0 10 5 5 0 0 0 0-10zM12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4",
        "moon" => "M20 14.5A8 8 0 0 1 9.5 4 8 8 0 1 0 20 14.5z",
        "partly" => "M8 2.5v1.5M3 5l1 1M1.5 10H3M12.8 5l-1 1M5 11.5a3.5 3.5 0 0 1 6.5-2.3M9 21h8a3.5 3.5 0 0 0 .3-7 5 5 0 0 0-9.6 1.3A2.9 2.9 0 0 0 9 21z",
        "rain" => "M7 15h10a4 4 0 0 0 .4-8 6 6 0 0 0-11.6 1.5A3.3 3.3 0 0 0 7 15zM8 18l-1 3M12 18l-1 3M16 18l-1 3",
        "snow" => "M7 15h10a4 4 0 0 0 .4-8 6 6 0 0 0-11.6 1.5A3.3 3.3 0 0 0 7 15zM8 19h.01M12 19h.01M16 19h.01M10 22h.01M14 22h.01",
        "storm" => "M7 15h10a4 4 0 0 0 .4-8 6 6 0 0 0-11.6 1.5A3.3 3.3 0 0 0 7 15zM12 15l-2 4h3l-2 4",
        "fog" => "M4 8h16M3 12h18M5 16h14M8 20h8",
        _ => CLOUD,
    }
}

#[component]
fn Weather(v: WeatherView) -> Element {
    let city_form = rsx! {
        div { class: "a-form p-glass", "data-form": "1",
            input { id: "wx-city", name: "name", placeholder: "City, like Austin, TX", "data-keep": "1", "data-enter": "1", autocapitalize: "words" }
            button { class: "primary", "data-call": "weather.place", "data-submit": "1", "data-clear": "1", "Set" }
        }
    };
    let Some(place) = v.place.clone() else {
        return rsx! {
            div { class: "a-empty",
                i { {icon(weather_icon("partly"))} }
                b { "Where are you?" }
                span { "Enter your city for the forecast. Weather comes from Open-Meteo; only the city goes out." }
            }
            {city_form}
            if let Some(e) = &v.error { p { class: "a-quiet err", "{e}" } }
        };
    };
    rsx! {
        div { class: "a-wx-hero {v.icon}",
            span { "{place}" }
            div { class: "a-wx-now",
                b { if v.temp.is_empty() { "—" } else { "{v.temp}" } }
                i { {icon(weather_icon(&v.icon))} }
            }
            strong { "{v.summary}" }
            if !v.hi.is_empty() { small { "H {v.hi}  L {v.lo} · {v.feels}" } }
        }
        if let Some(e) = &v.error { p { class: "a-quiet err", "{e}" } }
        if !v.hours.is_empty() {
            div { class: "a-hours p-glass",
                for (i, h) in v.hours.iter().enumerate() {
                    div { key: "{i}", small { "{h.label}" } i { {icon(weather_icon(&h.icon))} } b { "{h.temp}" } }
                }
            }
        }
        if !v.days.is_empty() {
            div { class: "a-days p-glass",
                for (i, d) in v.days.iter().enumerate() {
                    div { key: "{i}", class: "a-dayrow",
                        b { "{d.label}" }
                        i { {icon(weather_icon(&d.icon))} }
                        small { class: "rain", "{d.rain}" }
                        span { "{d.lo}" }
                        em {}
                        span { "{d.hi}" }
                    }
                }
            }
            div { class: "a-wx-facts",
                div { class: "p-glass", small { "Wind" } b { "{v.wind}" } }
                div { class: "p-glass", small { "Humidity" } b { "{v.humidity}" } }
            }
        }
        div { class: "a-btns",
            small { class: "grow a-quiet", "{v.updated}" }
            button { class: "a-chip", "data-call": "weather.units", if v.celsius { "°C" } else { "°F" } }
            button { class: "a-chip", "data-call": "weather.refresh", "Refresh" }
        }
        h4 { "Change city" }
        {city_form}
    }
}

// ------------------------------------------------------------------- Browser

#[component]
fn Browser(v: BrowserView) -> Element {
    rsx! {
        div { class: "a-url p-glass", "data-form": "1",
            {icon(SEARCH)}
            input { id: "br-url", name: "url", r#type: "url", inputmode: "url", placeholder: "Search or type a web address", autocapitalize: "off", autocomplete: "off", "data-keep": "1", "data-enter": "1" }
            button { class: "primary", aria_label: "Go", "data-call": "browser.open", "data-submit": "1", "data-clear": "1", {icon("M5 12h14M13 6l6 6-6 6")} }
        }
        if !v.tabs.is_empty() {
            h4 { "Open now" }
            for (i, t) in v.tabs.iter().enumerate() {
                button { key: "{i}", class: "a-file br-tab", "data-call": "browser.open", "data-args": args(json!({ "url": t.url })),
                    i { class: "a-avatar", style: "--h: {t.hue}", "data-site": "{t.url}", "{t.letter}" }
                    div { class: "grow", b { if t.title.is_empty() { "{t.host}" } else { "{t.title}" } } small { "{t.host}" } }
                }
            }
        }
        h4 { "Bookmarks" }
        div { class: "a-tiles",
            for b in v.bookmarks.iter() {
                button { key: "{b.url}", class: "a-tile", "data-call": "browser.open", "data-args": args(json!({ "url": b.url })),
                    i { style: "--h: {b.hue}", "data-site": "{b.url}", "{b.letter}" } span { "{b.title}" }
                }
            }
        }
        if !v.history.is_empty() {
            h4 { "Recent" }
            for (i, h) in v.history.iter().enumerate() {
                button { key: "{i}", class: "a-file", "data-call": "browser.open", "data-args": args(json!({ "url": h.url })),
                    i { class: "a-avatar", style: "--h: {h.hue}", "data-site": "{h.url}", "{h.letter}" }
                    div { class: "grow", b { "{h.title}" } small { "{h.host} · {h.when}" } }
                }
            }
            button { class: "a-link", "data-call": "browser.clear_history", "data-confirm": "Tap again to clear", "Clear history" }
        }
        h4 { "How pages open" }
        div { class: "br-opts",
            button { class: if v.outside { "a-chip" } else { "a-chip on" }, "data-call": "browser.outside", "data-args": args(json!({ "on": false })), "Joy's browser" }
            button { class: if v.outside { "a-chip on" } else { "a-chip" }, "data-call": "browser.outside", "data-args": args(json!({ "on": true })), "My phone's browser" }
        }
        h4 { "Search with" }
        div { class: "br-opts",
            button { class: if v.duck { "a-chip" } else { "a-chip on" }, "data-call": "browser.engine", "data-args": args(json!({ "name": "google" })), "Google" }
            button { class: if v.duck { "a-chip on" } else { "a-chip" }, "data-call": "browser.engine", "data-args": args(json!({ "name": "duckduckgo" })), "DuckDuckGo" }
        }
    }
}

// -------------------------------------------------------------------- Search

fn hit_icon(kind: &str) -> &'static str {
    match kind {
        "contact" => "M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM4 21a8 8 0 0 1 16 0",
        "note" => "M6 3h9l4 4v14H6zM9 9h6M9 13h6M9 17h4",
        "event" => "M4 6h16v14H4zM4 10h16M8 3v4M16 3v4",
        "math" => "M6 3h12v18H6zM9 7h6M9 12h6M9 16h6",
        "web" => "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM3 12h18M12 3c2.5 2.6 3.8 5.6 3.8 9s-1.3 6.4-3.8 9c-2.5-2.6-3.8-5.6-3.8-9S9.5 5.6 12 3",
        "joy" => "M12 3l2.2 5.8L20 11l-5.8 2.2L12 19l-2.2-5.8L4 11l5.8-2.2z",
        _ => "M5 5h6v6H5zM13 5h6v6h-6zM5 13h6v6H5zM13 13h6v6h-6z",
    }
}

#[component]
fn SearchPage(v: SearchView) -> Element {
    rsx! {
        Search { id: "search-q", live: "search.find", value: v.query.clone(), placeholder: "Apps, people, notes, events, the web".to_string() }
        if v.query.trim().is_empty() {
            div { class: "a-empty",
                i { {icon(SEARCH)} }
                b { "Search your phone" }
                span { "Find an app, a contact, a note or an event. Type a sum for the answer, or anything else to search the web or ask Joy." }
            }
        }
        for (i, h) in v.hits.iter().enumerate() {
            button { key: "{i}", class: "a-file a-hit {h.kind}", "data-call": "search.go", "data-args": args(json!({ "kind": h.kind, "id": h.id })),
                if h.site.is_empty() { i { class: "a-file-icon", {icon(hit_icon(&h.kind))} } }
                else { i { class: "a-file-icon a-logo", "data-icon": "{h.package}", "data-site": "{h.site}", {icon(hit_icon(&h.kind))} } }
                div { class: "grow", b { "{h.title}" } small { "{h.sub}" } }
            }
        }
    }
}

// ----------------------------------------------------------------- Joy Store

#[component]
fn StoreCard(a: pine_apps::market::StoreRow) -> Element {
    rsx! {
        div { class: "a-store-card p-glass",
            i { class: "a-tile-icon {crate::logo(&a.site, \"\").1}", style: "--h: {a.hue}{crate::logo(&a.site, \"\").0}", "data-icon": "{a.package}", "data-site": "{a.site}", "{a.letter}" }
            div { class: "grow",
                b { "{a.name}" }
                small { if a.developer.is_empty() { "{a.category}" } else { "{a.category} · {a.developer}" } }
                span { "{a.about}" }
                if !a.joy.is_empty() { em { "Joy can: " {a.joy.join(", ")} } }
            }
            div { class: "a-store-btns",
                if a.installed {
                    button { class: "primary", "data-call": "store.launch", "data-args": args(json!({ "id": a.id })), "Open" }
                    button { class: "a-link", "data-call": "store.remove", "data-args": args(json!({ "id": a.id })), "data-confirm": "Remove?", "Remove" }
                } else {
                    button { class: "a-chip on", "data-call": "store.install", "data-args": args(json!({ "id": a.id })), "Get" }
                }
            }
        }
    }
}

#[component]
fn Store(v: StoreView) -> Element {
    rsx! {
        div { class: "a-store-hero",
            b { "Joy Store" }
            span { "Apps that work with Joy. Get one and it lands on your home screen; ask Joy to open it or use it." }
        }
        if let Some(e) = &v.error { p { class: "a-quiet err", "{e}" } }
        if !v.installed.is_empty() {
            h4 { "On your phone" }
            for a in v.installed.iter() { StoreCard { key: "{a.id}", a: a.clone() } }
        }
        if !v.catalog.is_empty() {
            h4 { "Discover" }
            for a in v.catalog.iter() { StoreCard { key: "{a.id}", a: a.clone() } }
        }
        h4 { "Add your own" }
        div { class: "a-form p-glass", "data-form": "1",
            input { id: "st-name", name: "name", placeholder: "Name", "data-keep": "1" }
            input { id: "st-url", name: "url", r#type: "url", placeholder: "Web address", autocapitalize: "off", "data-keep": "1", "data-enter": "1" }
            button { class: "primary", "data-call": "store.add", "data-submit": "1", "data-clear": "1", "Add" }
        }
        h4 { "For developers" }
        div { class: "a-form p-glass", "data-form": "1",
            input { id: "st-src", name: "url", r#type: "url", placeholder: "Catalog link (JSON list of apps)", value: v.source.clone().unwrap_or_default(), autocapitalize: "off", "data-keep": "1", "data-ver": v.source.clone().unwrap_or_default(), "data-enter": "1" }
            button { "data-call": "store.source", "data-submit": "1", "Use" }
        }
        p { class: "a-quiet", "An app joins Joy with a small manifest: name, web address, and the things Joy can do in it. See docs/STORE.md." }
    }
}

// -------------------------------------------------------------------- Writer

const DOC: &str = "M7 3h7l5 5v13H7zM14 3v5h5M10 13h6M10 17h6";
const UNDO: &str = "M9 14L4 9l5-5M4 9h10a6 6 0 0 1 0 12h-3";

#[component]
fn WriterSpans(spans: Vec<pine_apps::writer::SpanView>) -> Element {
    rsx! {
        for (k, s) in spans.into_iter().enumerate() {
            span { key: "{k}", class: "w-s", "data-b": if s.b { "1" }, "data-i": if s.i { "1" }, "data-u": if s.u { "1" }, "{s.t}" }
        }
    }
}

#[component]
fn WriterEditor(e: pine_apps::writer::EditView, ver: u64, kinds: Vec<(String, String)>) -> Element {
    let tag = format!("{ver}:{}:{}", e.i, e.new);
    let save = if e.new { "writer.put" } else { "writer.set" };
    rsx! {
        div { class: "w-edit p-glass", "data-form": "1",
            // Buttons on top: on a phone the keyboard covers whatever is below the text box.
            div { class: "a-btns",
                select { id: "writer-kind", name: "kind", "data-keep": "1", "data-ver": "{tag}", aria_label: "Paragraph style",
                    for (id, label) in kinds { option { key: "{id}", value: "{id}", selected: id == e.kind, "{label}" } }
                }
                div { class: "p-gap" }
                button { class: "a-chip", "data-call": "writer.back", "Cancel" }
                button { class: "primary", "data-call": save, "data-args": args(json!({ "i": e.i, "ui": true })), "data-submit": "1", "Done" }
            }
            textarea { id: "writer-text", name: "text", "data-keep": "1", "data-ver": "{tag}", placeholder: "Type here. A new line starts a new paragraph.", "{e.text}" }
            div { class: "a-btns",
                small { "**bold**   *italic*   __underline__" }
                div { class: "p-gap" }
                if !e.new {
                    button { class: "a-icon-btn", aria_label: "Delete paragraph", "data-call": "writer.delete_paragraph", "data-args": args(json!({ "i": e.i, "ui": true })), "data-confirm": "Tap again to delete", {icon(TRASH)} }
                }
            }
        }
    }
}

#[component]
fn Writer(v: WriterView) -> Element {
    let err = v.error.clone();
    let Some(d) = v.open else {
        return rsx! {
            div { class: "a-bar",
                Search { id: "writer-q", live: "writer.find", value: v.query.clone(), placeholder: "Search documents".to_string() }
                button { class: "a-fab", aria_label: "New document", "data-call": "writer.new", "data-args": args(json!({ "ui": true })), {icon(PLUS)} }
            }
            button { class: "a-chip a-pick", "data-pick": "writer", hidden: true, "Open a document from your phone…" }
            if let Some(e) = err { p { class: "a-quiet", "{e}" } }
            if v.files.is_empty() {
                div { class: "a-empty",
                    i { {icon(DOC)} }
                    b { if v.query.is_empty() { "No documents yet" } else { "Nothing matches" } }
                    span { "Tap + for a new one, or ask Joy: \"write a letter to…\". Documents Joy makes, and ones you open from a Done card, show up here." }
                }
            }
            for f in v.files.iter() {
                button { key: "{f.path}", class: "a-file", "data-call": "writer.open", "data-args": args(json!({ "path": f.path, "ui": true })),
                    i { class: "a-file-icon doc", {icon(DOC)} }
                    div { class: "grow", b { "{f.name}" } small { "{f.kind.to_uppercase()} · {f.when} · {f.size}" if !f.folder.is_empty() { " · {f.folder}" } } }
                }
            }
        };
    };
    let editing = d.editing.clone();
    let editor = |at: usize| -> Option<Element> {
        let e = editing.clone().filter(|e| e.i == at)?;
        Some(rsx! { WriterEditor { e, ver: d.ver, kinds: v.kinds.clone() } })
    };
    let end = d.blocks.last().map(|b| b.i + 1).unwrap_or(0);
    rsx! {
        div { class: "w-head",
            div { class: "grow", b { "{d.name}" } small { "{d.format} · {d.words} words" if !d.saved.is_empty() { " · {d.saved}" } } }
            if d.can_undo { button { class: "a-icon-btn", aria_label: "Undo", "data-call": "writer.undo", "data-args": args(json!({ "ui": true })), {icon(UNDO)} } }
        }
        if let Some(e) = err { p { class: "a-quiet", "{e}" } }
        div { class: "w-page",
            if d.blocks.is_empty() && editing.is_none() { p { class: "a-quiet", "This document is empty. Tap Add text below." } }
            for b in d.blocks.iter() {
                if let Some(ed) = editing.as_ref().filter(|e| e.new && e.i == b.i).and_then(|_| editor(b.i)) { {ed} }
                if editing.as_ref().is_some_and(|e| !e.new && e.i == b.i) {
                    {editor(b.i)}
                } else if b.kind == "table" {
                    div { key: "{b.i}", class: "w-table",
                        table { for (r, row) in b.rows.iter().enumerate() { tr { key: "{r}", for (c, cell) in row.iter().enumerate() { td { key: "{c}", "{cell}" } } } } }
                    }
                } else if let Some(why) = b.locked.clone() {
                    div { key: "{b.i}", class: "w-p w-{b.kind} locked",
                        WriterSpans { spans: b.spans.clone() }
                        small { class: "w-lock", "{why} · edit on the PC or ask Joy" }
                    }
                } else {
                    button { key: "{b.i}", class: "w-p w-{b.kind}", "data-n": "{b.n}", "data-call": "writer.edit", "data-args": args(json!({ "i": b.i, "ui": true })),
                        WriterSpans { spans: b.spans.clone() }
                    }
                }
            }
            if let Some(ed) = editing.as_ref().filter(|e| e.new && e.i >= end).and_then(|e| editor(e.i)) { {ed} }
        }
        div { class: "a-btns w-tools",
            button { class: "a-chip", "data-call": "writer.add", "data-args": args(json!({ "ui": true })), "+ Add text" }
            if d.format != "Word" { button { class: "a-chip", "data-call": "writer.save_as_word", "data-args": args(json!({ "ui": true })), "Save as Word" } }
        }
        h4 { "Ask Joy" }
        div { class: "a-form p-glass", "data-form": "1",
            input { id: "writer-ask", name: "text", placeholder: "Make it more formal, add a pricing section…", "data-keep": "1", "data-enter": "1" }
            button { "data-call": "writer.ask", "data-args": args(json!({ "ui": true })), "data-submit": "1", "data-clear": "1", "Ask" }
        }
    }
}

// -------------------------------------------------------------------- Sheets

const GRID: &str = "M4 4h16v16H4zM4 9.5h16M4 15h16M9.5 4v16M15 4v16";

#[component]
fn Sheets(v: SheetsView) -> Element {
    let err = v.error.clone();
    let Some(b) = v.open else {
        return rsx! {
            div { class: "a-bar",
                Search { id: "sheets-q", live: "sheets.find", value: v.query.clone(), placeholder: "Search spreadsheets".to_string() }
                button { class: "a-fab", aria_label: "New spreadsheet", "data-call": "sheets.new", "data-args": args(json!({ "ui": true })), {icon(PLUS)} }
            }
            button { class: "a-chip a-pick", "data-pick": "sheets", hidden: true, "Open a spreadsheet from your phone…" }
            if let Some(e) = err { p { class: "a-quiet", "{e}" } }
            if v.files.is_empty() {
                div { class: "a-empty",
                    i { {icon(GRID)} }
                    b { if v.query.is_empty() { "No spreadsheets yet" } else { "Nothing matches" } }
                    span { "Tap + for a new one, or ask Joy: \"make a budget for…\". Spreadsheets Joy makes, and ones you open from a Done card, show up here." }
                }
            }
            for f in v.files.iter() {
                button { key: "{f.path}", class: "a-file", "data-call": "sheets.open", "data-args": args(json!({ "path": f.path, "ui": true })),
                    i { class: "a-file-icon sheet", {icon(GRID)} }
                    div { class: "grow", b { "{f.name}" } small { "{f.kind.to_uppercase()} · {f.when} · {f.size}" if !f.folder.is_empty() { " · {f.folder}" } } }
                }
            }
        };
    };
    let sel = b.sel.clone();
    let selected = sel.as_ref().map(|s| (s.col, s.row));
    rsx! {
        div { class: "w-head",
            div { class: "grow", b { "{b.name}" } small { "{b.format}" if !b.saved.is_empty() { " · {b.saved}" } } }
            if b.can_undo { button { class: "a-icon-btn", aria_label: "Undo", "data-call": "sheets.undo", "data-args": args(json!({ "ui": true })), {icon(UNDO)} } }
        }
        if let Some(e) = err { p { class: "a-quiet", "{e}" } }
        // The cell being changed sits on top, clear of the keyboard.
        if let Some(s) = sel {
            div { class: "s-bar p-glass", "data-form": "1",
                b { class: "s-ref", "{s.cell}" }
                if s.locked {
                    span { class: "grow s-locked", "{s.shown} · part of a shared formula, change it on the PC or ask Joy" }
                    button { class: "a-chip", "data-call": "sheets.back", "Close" }
                } else {
                    input { id: "sheets-input", name: "text", class: "grow", value: "{s.input}", "data-keep": "1", "data-ver": "{b.ver}:{s.cell}", "data-enter": "1", placeholder: "Number, text or =SUM(B2:B9)", autocomplete: "off" }
                    button { class: "a-chip", "data-call": "sheets.back", "Cancel" }
                    button { class: "primary", "data-call": "sheets.set", "data-args": args(json!({ "cell": s.cell, "ui": true })), "data-submit": "1", "Done" }
                }
            }
        }
        if b.tabs.len() > 1 || b.format == "Excel" {
            div { class: "s-tabs",
                for (i, t) in b.tabs.iter().enumerate() {
                    button { key: "{i}", class: if i == b.tab { "a-chip on" } else { "a-chip" }, "data-call": "sheets.tab", "data-args": args(json!({ "sheet": i + 1, "ui": true })), "{t}" }
                }
                if b.format == "Excel" { button { class: "a-chip", aria_label: "New sheet", "data-call": "sheets.add_sheet", "data-args": args(json!({ "ui": true })), "+" } }
            }
        }
        div { class: "s-grid",
            table {
                thead { tr { th { class: "s-corner" } for (i, c) in b.cols.iter().enumerate() { th { key: "{c}", style: "min-width:{b.widths.get(i).copied().unwrap_or(8)}ch", "{c}" } } } }
                tbody {
                    for r in b.rows.iter() {
                        tr { key: "{r.n}",
                            th { "{r.n}" }
                            for (ci, c) in r.cells.iter().enumerate() {
                                td { key: "{ci}",
                                    button {
                                        class: if selected == Some((ci as u32, r.n)) { "s-c sel" } else if c.num { "s-c num" } else { "s-c" },
                                        "data-f": if c.f { "1" },
                                        "data-call": "sheets.select", "data-args": args(json!({ "col": ci, "row": r.n, "ui": true })),
                                        "{c.t}"
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if b.more { p { class: "a-quiet", "This sheet is bigger than the phone shows. Ask Joy about the rest, or open it on the PC." } }
        div { class: "a-btns w-tools",
            if b.format != "Excel" { button { class: "a-chip", "data-call": "sheets.save_as_excel", "data-args": args(json!({ "ui": true })), "Save as Excel" } }
        }
        h4 { "Ask Joy" }
        div { class: "a-form p-glass", "data-form": "1",
            input { id: "sheets-ask", name: "text", placeholder: "Add a total row, sort by cost…", "data-keep": "1", "data-enter": "1" }
            button { "data-call": "sheets.ask", "data-args": args(json!({ "ui": true })), "data-submit": "1", "data-clear": "1", "Ask" }
        }
    }
}

// -------------------------------------------------------------------- PDF

const ZOOM_IN: &str = "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4-4M8 11h6M11 8v6";
const ZOOM_OUT: &str = "M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4-4M8 11h6";

#[component]
fn Pdf(v: PdfView) -> Element {
    let err = v.error.clone();
    let Some(d) = v.open else {
        return rsx! {
            div { class: "a-bar",
                Search { id: "pdf-q", live: "pdf.find", value: v.query.clone(), placeholder: "Search PDFs".to_string() }
            }
            button { class: "a-chip a-pick", "data-pick": "pdf", hidden: true, "Open a PDF from your phone…" }
            if let Some(e) = err { p { class: "a-quiet", "{e}" } }
            if v.files.is_empty() {
                div { class: "a-empty",
                    i { {icon(DOC)} }
                    b { if v.query.is_empty() { "No PDFs yet" } else { "Nothing matches" } }
                    span { "Tap Open a PDF from your phone to bring one in (from Downloads, email, anywhere). PDFs you open from a Done card show up here too." }
                }
            }
            for f in v.files.iter() {
                button { key: "{f.path}", class: "a-file", "data-call": "pdf.open", "data-args": args(json!({ "path": f.path, "ui": true })),
                    i { class: "a-file-icon pdf", {icon(DOC)} }
                    div { class: "grow", b { "{f.name}" } small { "PDF · {f.when} · {f.size}" if !f.folder.is_empty() { " · {f.folder}" } } }
                }
            }
        };
    };
    rsx! {
        div { class: "w-head pdf-head",
            div { class: "grow", b { "{d.name}" } small { "PDF · {d.size}" } }
            button { class: "a-icon-btn", aria_label: "Zoom out", "data-call": "pdf.zoom", "data-args": args(json!({ "to": "out", "ui": true })), {icon(ZOOM_OUT)} }
            button { class: "a-chip pdf-zoom", aria_label: "Fit to width", "data-call": "pdf.zoom", "data-args": args(json!({ "to": "fit", "ui": true })), "{d.zoom}%" }
            button { class: "a-icon-btn", aria_label: "Zoom in", "data-call": "pdf.zoom", "data-args": args(json!({ "to": "in", "ui": true })), {icon(ZOOM_IN)} }
        }
        if let Some(e) = err { p { class: "a-quiet", "{e}" } }
        div { class: "pdf-view", "data-path": "{d.path}", "data-ver": "{d.ver}", "data-zoom": "{d.zoom}",
            p { class: "a-quiet pdf-msg", "Opening…" }
        }
        h4 { "Ask Joy" }
        div { class: "a-form p-glass", "data-form": "1",
            input { id: "pdf-ask", name: "text", placeholder: "Sum this up, what's the due date…", "data-keep": "1", "data-enter": "1" }
            button { "data-call": "pdf.ask", "data-args": args(json!({ "ui": true })), "data-submit": "1", "data-clear": "1", "Ask" }
        }
    }
}

// -------------------------------------------------------------------- Slides

const DECK: &str = "M3 4h18v12H3zM8 20h8M12 16v4";
const UP: &str = "M12 19V5M6 11l6-6 6 6";
const DOWN: &str = "M12 5v14M6 13l6 6 6-6";


#[component]
fn SlideBox(b: pine_apps::slides::BoxView, slide: usize) -> Element {
    let mut style = format!("left:{:.3}%;top:{:.3}%;width:{:.3}%;height:{:.3}%;", b.x, b.y, b.w, b.h);
    if let Some(f) = &b.fill { style.push_str(&format!("background:#{f};")) }
    if let Some(l) = &b.line { style.push_str(&format!("box-shadow:inset 0 0 0 1.5px #{l};")) }
    if let Some((rx, ry)) = b.radius { style.push_str(&format!("border-radius:{rx:.2}% / {ry:.2}%;")) }
    let anchor = match b.anchor.as_str() { "ctr" => "center", "b" => "flex-end", _ => "flex-start" };
    let text = rsx! {
        div { class: "sl-text", style: "justify-content:{anchor}",
            if let Some(h) = b.hint.clone() { span { class: "sl-hint", "{h}" } }
            for (n, p) in b.paras.iter().enumerate() {
                div { key: "{n}", class: "sl-p", style: format!("font-size:{:.3}cqw;text-align:{};padding-left:{:.1}em", p.size, css_align(&p.align), p.level as f32 * 1.6 + if p.bullet.is_some() { 1.1 } else { 0.0 }),
                    if let Some(bu) = p.bullet.clone() { span { class: "sl-bu", "{bu}" } }
                    for (k, r) in p.runs.iter().enumerate() {
                        span { key: "{k}", class: if r.b { "b" } else { "" }, style: format!("{}{}{}", if r.i { "font-style:italic;" } else { "" }, if r.u { "text-decoration:underline;" } else { "" }, r.color.as_ref().map(|c| format!("color:#{c};")).unwrap_or_default()), "{r.t}" }
                    }
                    if p.runs.is_empty() { "\u{200b}" }
                }
            }
        }
    };
    match b.kind.as_str() {
        "pic" => rsx! { div { class: "sl-box sl-pic", style: "{style}", img { "data-img": b.img.clone().unwrap_or_default(), alt: "" } } },
        "table" => rsx! { div { class: "sl-box sl-table", style: "{style}", table { for (r, row) in b.rows.iter().enumerate() { tr { key: "{r}", for (c, cell) in row.iter().enumerate() { td { key: "{c}", "{cell}" } } } } } } },
        "other" => rsx! { div { class: "sl-box sl-other", style: "{style}", span { "{b.label} · on the PC" } } },
        _ => match b.idx {
            Some(i) => rsx! { button { class: "sl-box sl-edit", style: "{style}", aria_label: "Edit this text", "data-call": "slides.edit", "data-args": args(json!({ "i": slide, "box": i, "ui": true })), {text} } },
            None => rsx! { div { class: "sl-box", style: "{style}", {text} } },
        },
    }
}

fn css_align(a: &str) -> &'static str { match a { "ctr" => "center", "r" => "right", "just" | "dist" => "justify", _ => "left" } }

#[component]
fn SlidesEditor(e: pine_apps::slides::EditView, ver: u64) -> Element {
    let tag = format!("{ver}:{}:{}", e.slide, e.idx);
    rsx! {
        div { class: "w-edit p-glass", "data-form": "1", "data-autofocus": if e.text.is_empty() { "{tag}" } else { "" },
            div { class: "a-btns",
                b { "{e.what} · slide {e.slide + 1}" }
                div { class: "p-gap" }
                button { class: "a-chip", "data-call": "slides.back", "Cancel" }
                button { class: "primary", "data-call": "slides.set", "data-args": args(json!({ "i": e.slide, "box": e.idx, "ui": true })), "data-submit": "1", "Done" }
            }
            textarea { id: "slides-text", name: "text", "data-keep": "1", "data-ver": "{tag}", placeholder: "Type here. One line per point.", "{e.text}" }
            small { "One line per point. Start a line with - for a sub-point." }
        }
    }
}

#[component]
fn Slides(v: SlidesView) -> Element {
    let err = v.error.clone();
    let Some(d) = v.open else {
        return rsx! {
            div { class: "a-bar",
                Search { id: "slides-q", live: "slides.find", value: v.query.clone(), placeholder: "Search decks".to_string() }
                button { class: "a-fab", aria_label: "New deck", "data-call": "slides.new", "data-args": args(json!({ "ui": true })), {icon(PLUS)} }
            }
            button { class: "a-chip a-pick", "data-pick": "slides", hidden: true, "Open a deck from your phone…" }
            if let Some(e) = err { p { class: "a-quiet", "{e}" } }
            if v.files.is_empty() {
                div { class: "a-empty",
                    i { {icon(DECK)} }
                    b { if v.query.is_empty() { "No slide decks yet" } else { "Nothing matches" } }
                    span { "Tap + for a new one, or ask Joy: \"make slides about…\". PowerPoint files from your phone or a Done card show up here." }
                }
            }
            for f in v.files.iter() {
                button { key: "{f.path}", class: "a-file", "data-call": "slides.open", "data-args": args(json!({ "path": f.path, "ui": true })),
                    i { class: "a-file-icon deck", {icon(DECK)} }
                    div { class: "grow", b { "{f.name}" } small { "PPTX · {f.when} · {f.size}" if !f.folder.is_empty() { " · {f.folder}" } } }
                }
            }
        };
    };
    let total = d.slides.len();
    rsx! {
        // Stays at the top while the slides scroll, but not while a box is being
        // edited: then it would cover the editor's Done (the keyboard scrolls it up).
        div { class: if d.editing.is_some() { "w-head sl-head" } else { "w-head sl-head sl-stick" }, "data-deck": "{d.path}",
            div { class: "grow", b { "{d.name}" } small { "PowerPoint · {total} slides" if !d.saved.is_empty() { " · {d.saved}" } } }
            if d.can_undo && d.editing.is_none() { button { class: "a-icon-btn", aria_label: "Undo", "data-call": "slides.undo", "data-args": args(json!({ "ui": true })), {icon(UNDO)} } }
        }
        if let Some(e) = err { p { class: "a-quiet", "{e}" } }
        for s in d.slides.iter() {
            div { key: "{s.n}", class: "sl-wrap",
                if let Some(e) = d.editing.clone().filter(|e| e.slide + 1 == s.n) { SlidesEditor { e, ver: d.ver } }
                div { class: "sl-slide", style: "padding-top:{d.ratio:.3}%;background:#{s.bg}",
                    div { class: "sl-in",
                        for (k, b) in s.boxes.iter().enumerate() { SlideBox { key: "{k}", b: b.clone(), slide: s.n - 1 } }
                    }
                }
                div { class: "sl-tools",
                    small { "{s.n} / {total}" }
                    div { class: "p-gap" }
                    if s.n > 1 { button { class: "a-icon-btn", aria_label: "Move slide up", "data-call": "slides.move", "data-args": args(json!({ "i": s.n - 1, "dir": "up", "ui": true })), {icon(UP)} } }
                    if s.n < total { button { class: "a-icon-btn", aria_label: "Move slide down", "data-call": "slides.move", "data-args": args(json!({ "i": s.n - 1, "dir": "down", "ui": true })), {icon(DOWN)} } }
                    button { class: "a-icon-btn", aria_label: "New slide after this one", "data-call": "slides.add_slide", "data-args": args(json!({ "i": s.n - 1, "ui": true })), {icon(PLUS)} }
                    if total > 1 { button { class: "a-icon-btn", aria_label: "Delete slide", "data-call": "slides.remove_slide", "data-args": args(json!({ "i": s.n - 1, "ui": true })), "data-confirm": "Tap again to delete", {icon(TRASH)} } }
                }
            }
        }
        h4 { "Ask Joy" }
        div { class: "a-form p-glass", "data-form": "1",
            input { id: "slides-ask", name: "text", placeholder: "Add a slide about costs, make it shorter…", "data-keep": "1", "data-enter": "1" }
            button { "data-call": "slides.ask", "data-args": args(json!({ "ui": true })), "data-submit": "1", "data-clear": "1", "Ask" }
        }
    }
}

// -------------------------------------------------------------------- Photo

const CAMERA: &str = "M4 7h3l2-3h6l2 3h3v12H4zM12 10a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7z";

#[component]
fn Photo(v: PhotoView) -> Element {
    let err = v.error.clone();
    let Some(d) = v.open else {
        return rsx! {
            div { class: "a-bar",
                Search { id: "photo-q", live: "photo.find", value: v.query.clone(), placeholder: "Search pictures".to_string() }
            }
            button { class: "a-chip a-pick", "data-pick": "photo", hidden: true, "Open a picture from your phone…" }
            if let Some(e) = err { p { class: "a-quiet", "{e}" } }
            if v.files.is_empty() {
                div { class: "a-empty",
                    i { {icon(CAMERA)} }
                    b { if v.query.is_empty() { "No pictures yet" } else { "Nothing matches" } }
                    span { "Tap Open a picture from your phone to edit one from your gallery. Pictures in PineOS's Pictures and Downloads show up here." }
                }
            }
            for f in v.files.iter() {
                button { key: "{f.path}", class: "a-file", "data-call": "photo.open", "data-args": args(json!({ "path": f.path, "ui": true })),
                    i { class: "a-file-icon image", {icon(CAMERA)} }
                    div { class: "grow", b { "{f.name}" } small { "{f.when} · {f.size}" if !f.folder.is_empty() { " · {f.folder}" } } }
                }
            }
        };
    };
    rsx! {
        div { class: "w-head",
            div { class: "grow", b { "{d.name}" } small { "{d.size}" if !d.saved.is_empty() { " · {d.saved}" } } }
        }
        if let Some(e) = err { p { class: "a-quiet", "{e}" } }
        // The editor is drawn by apps.js (photoMount) and kept across redraws.
        div { class: "ph-view", "data-path": "{d.path}", "data-ver": "{d.ver}",
            p { class: "a-quiet pdf-msg", "Opening…" }
        }
        h4 { "Ask Joy" }
        div { class: "a-form p-glass", "data-form": "1",
            input { id: "photo-ask", name: "text", placeholder: "What's in this picture? Make a caption…", "data-keep": "1", "data-enter": "1" }
            button { "data-call": "photo.ask", "data-args": args(json!({ "ui": true })), "data-submit": "1", "data-clear": "1", "Ask" }
        }
    }
}

const PEN: &str = "M4 20l1-4L16 5l3 3L8 19zM14 7l3 3";

#[component]
fn Vector(v: VectorView) -> Element {
    let err = v.error.clone();
    let Some(d) = v.open else {
        return rsx! {
            div { class: "a-bar",
                Search { id: "vector-q", live: "vector.find", value: v.query.clone(), placeholder: "Search drawings".to_string() }
                button { class: "a-fab", aria_label: "New drawing", "data-call": "vector.new", "data-args": args(json!({ "ui": true })), {icon(PLUS)} }
            }
            button { class: "a-chip a-pick", "data-pick": "vector", hidden: true, "Open a drawing from your phone…" }
            if let Some(e) = err { p { class: "a-quiet", "{e}" } }
            if v.files.is_empty() {
                div { class: "a-empty",
                    i { {icon(PEN)} }
                    b { if v.query.is_empty() { "No drawings yet" } else { "Nothing matches" } }
                    span { "Start a new drawing, or open an .svg logo or icon. Drawings in Documents, Pictures and Downloads show up here." }
                }
            }
            for f in v.files.iter() {
                button { key: "{f.path}", class: "a-file", "data-call": "vector.open", "data-args": args(json!({ "path": f.path, "ui": true })),
                    i { class: "a-file-icon image", {icon(PEN)} }
                    div { class: "grow", b { "{f.name}" } small { "{f.when} · {f.size}" if !f.folder.is_empty() { " · {f.folder}" } } }
                }
            }
        };
    };
    rsx! {
        div { class: "w-head",
            div { class: "grow", b { "{d.name}" } small { "{d.size}" if !d.saved.is_empty() { " · {d.saved}" } } }
        }
        if let Some(e) = err { p { class: "a-quiet", "{e}" } }
        // The drawing is edited by apps.js (vectorMount) and kept across redraws.
        div { class: "vx-view", "data-path": "{d.path}", "data-ver": "{d.ver}",
            p { class: "a-quiet pdf-msg", "Opening…" }
        }
        h4 { "Ask Joy" }
        div { class: "a-form p-glass", "data-form": "1",
            input { id: "vector-ask", name: "text", placeholder: "Make this a logo for… Add a border…", "data-keep": "1", "data-enter": "1" }
            button { "data-call": "vector.ask", "data-args": args(json!({ "ui": true })), "data-submit": "1", "data-clear": "1", "Ask" }
        }
    }
}

// -------------------------------------------------------------------- Page Layout

const LAYOUT: &str = "M4 4h16v16H4zM4 9h16M9 9v11";

#[component]
fn LayoutPageView(p: pine_apps::designcraft::Page, n: usize) -> Element {
    let (w, h) = (p.w.max(1.0), p.h.max(1.0));
    let pc = move |v: f32, of: f32| v / of * 100.0;
    // Sizes in points as a share of the page's width (the page box is the container).
    let cq = move |v: f32| v / w * 100.0;
    rsx! {
        div { class: "ly-page", style: "aspect-ratio:{w}/{h}",
            for (k, it) in p.items.iter().enumerate() {
                if it.fill.is_some() || it.stroke.is_some() {
                    svg { key: "s{k}", class: "ly-svg", "viewBox": "0 0 {w} {h}", "preserveAspectRatio": "none",
                        path { d: "{it.d}", fill: it.fill.as_ref().map(|c| format!("#{c}")).unwrap_or("none".into()), stroke: it.stroke.as_ref().map(|c| format!("#{c}")).unwrap_or("none".into()), "stroke-width": "{it.weight}", opacity: "{it.opacity}" }
                    }
                }
                if it.kind == "pic" {
                    div { key: "p{k}", class: "ly-pic", style: format!("left:{:.3}%;top:{:.3}%;width:{:.3}%;height:{:.3}%;opacity:{}", pc(it.x, w), pc(it.y, h), pc(it.w, w), pc(it.h, h), it.opacity),
                        if let Some(a) = it.asset {
                            img { "data-asset": "{a}", alt: "", style: format!("left:{:.3}%;top:{:.3}%;width:{:.3}%;height:{:.3}%", pc(it.pic[0] - it.x, it.w.max(0.01)), pc(it.pic[1] - it.y, it.h.max(0.01)), pc(it.pic[2], it.w.max(0.01)), pc(it.pic[3], it.h.max(0.01))) }
                        }
                    }
                }
                if it.kind == "text" {
                    button { key: "t{k}", class: "ly-text", aria_label: "Edit this text",
                        style: format!("left:{:.3}%;top:{:.3}%;width:{:.3}%;height:{:.3}%;padding:{:.3}cqw {:.3}cqw {:.3}cqw {:.3}cqw;justify-content:{}", pc(it.x, w), pc(it.y, h), pc(it.w, w), pc(it.h, h), cq(it.inset[0]), cq(it.inset[3]), cq(it.inset[2]), cq(it.inset[1]), match it.valign.as_str() { "center" => "center", "bottom" => "flex-end", _ => "flex-start" }),
                        "data-call": "layout.edit", "data-args": args(json!({ "story": it.story, "page": n, "ui": true })),
                        div { class: "ly-flow", style: format!("margin-top:-{:.3}cqw", cq(it.skip)),
                            for (q, para) in it.paras.iter().enumerate() {
                                div { key: "{q}", class: "ly-p", style: format!("text-align:{};margin:{:.3}cqw 0 {:.3}cqw", para.align, if q == 0 { 0.0 } else { cq(para.before) }, cq(para.after)),
                                    for (r, run) in para.runs.iter().enumerate() {
                                        span { key: "{r}", style: format!("font-size:{:.3}cqw;{}{}{}", cq(run.size), if run.b { "font-weight:700;" } else { "" }, if run.i { "font-style:italic;" } else { "" }, run.color.as_ref().map(|c| format!("color:#{c};")).unwrap_or_default()), "{run.t}" }
                                    }
                                    if para.runs.iter().all(|r| r.t.is_empty()) { "\u{200b}" }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[component]
fn Layout(v: pine_apps::layout::LayoutView) -> Element {
    let err = v.error.clone();
    let Some(d) = v.open else {
        return rsx! {
            div { class: "a-bar",
                Search { id: "layout-q", live: "layout.find", value: v.query.clone(), placeholder: "Search flyers and posters".to_string() }
            }
            button { class: "a-chip a-pick", "data-pick": "layout", hidden: true, "Open a layout from your phone…" }
            if let Some(e) = err { p { class: "a-quiet", "{e}" } }
            if v.files.is_empty() {
                div { class: "a-empty",
                    i { {icon(LAYOUT)} }
                    b { if v.query.is_empty() { "No page layouts yet" } else { "Nothing matches" } }
                    span { "Flyers, posters and brochures made in JoyCreate's Page Layout (.designcraft) open here. Ask Joy to make one on the PC." }
                }
            }
            for f in v.files.iter() {
                button { key: "{f.path}", class: "a-file", "data-call": "layout.open", "data-args": args(json!({ "path": f.path, "ui": true })),
                    i { class: "a-file-icon", {icon(LAYOUT)} }
                    div { class: "grow", b { "{f.name}" } small { "{f.when} · {f.size}" if !f.folder.is_empty() { " · {f.folder}" } } }
                }
            }
        };
    };
    let n = d.pages.len();
    rsx! {
        div { class: "w-head ly-head", "data-file": "{d.path}",
            div { class: "grow", b { "{d.name}" } small { if n == 1 { "1 page" } else { "{n} pages" } if !d.saved.is_empty() { " · {d.saved}" } } }
            if d.can_undo && d.editing.is_none() { button { class: "a-icon-btn", aria_label: "Undo", "data-call": "layout.undo", "data-args": args(json!({ "ui": true })), {icon(UNDO)} } }
        }
        if let Some(e) = err { p { class: "a-quiet", "{e}" } }
        if let Some(e) = d.editing.clone() {
            div { class: "w-edit p-glass", "data-form": "1", "data-autofocus": "{d.ver}:{e.story}",
                div { class: "a-btns",
                    b { "Text · page {e.page + 1}" }
                    div { class: "p-gap" }
                    button { class: "a-chip", "data-call": "layout.cancel", "Cancel" }
                    button { class: "primary", "data-call": "layout.set", "data-args": args(json!({ "story": e.story, "ui": true })), "data-submit": "1", "Done" }
                }
                textarea { id: "layout-text", name: "text", "data-keep": "1", "data-ver": "{d.ver}:{e.story}", "{e.text}" }
                small { "One line per paragraph. The look stays as it was; change the layout itself on the PC." }
            }
        }
        if d.editing.is_none() { p { class: "a-quiet ly-tip", "Tap any text to change its words." } }
        for (k, p) in d.pages.iter().enumerate() {
            div { key: "{k}", class: "ly-wrap",
                LayoutPageView { p: p.clone(), n: k }
                small { class: "ly-n", "Page {k + 1}" }
            }
        }
        h4 { "Ask Joy" }
        div { class: "a-form p-glass", "data-form": "1",
            input { id: "layout-ask", name: "text", placeholder: "Make the title bigger, change the date…", "data-keep": "1", "data-enter": "1" }
            button { "data-call": "layout.ask", "data-args": args(json!({ "ui": true })), "data-submit": "1", "data-clear": "1", "Ask" }
        }
    }
}

// ------------------------------------------------------------------ Messages

/// A message's words, with web addresses that open when tapped.
#[component]
fn Words(text: String) -> Element {
    let mut parts: Vec<(String, bool)> = vec![];
    for piece in text.split_inclusive(char::is_whitespace) {
        let word = piece.trim_end();
        let low = word.to_ascii_lowercase();
        let link = ["http://", "https://", "www."].iter().any(|p| low.starts_with(p) && low.len() > p.len() + 2);
        let url = if link { word.trim_end_matches(['.', ',', ')', '!', '?', ';', ':', '"', '\'']) } else { "" };
        if link { parts.push((url.into(), true)) }
        match parts.last_mut() { Some((t, false)) => t.push_str(&piece[url.len()..]), _ => parts.push((piece[url.len()..].into(), false)) }
    }
    rsx! {
        for (i, (t, link)) in parts.into_iter().enumerate() {
            if link { button { key: "{i}", class: "m-url", "data-call": "browser.open", "data-args": args(json!({ "url": t })), "{t}" } } else { Fragment { key: "{i}", "{t}" } }
        }
    }
}

/// A picture in a text (the page asks the phone for it), or a file to open.
#[component]
fn Sent(f: pine_apps::log::TextFile) -> Element {
    if f.kind == "image" {
        return rsx! { button { class: "m-pic", "data-pic": "{f.id}", aria_label: "Open picture", img { alt: "" } span { "Picture" } } };
    }
    let (label, path) = match f.kind.as_str() {
        "video" => ("Play video", "M7 5l12 7-12 7z"),
        "audio" => ("Play recording", "M9 18V6l10-2v12M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0zM19 16a3 3 0 1 1-6 0 3 3 0 0 1 6 0z"),
        _ => ("Open file", "M6 3h9l4 4v14H6zM14 3v5h5"),
    };
    rsx! {
        button { class: "m-file", "data-call": "messages.media", "data-args": args(json!({ "id": f.id, "do": "open" })), {icon(path)} span { if f.name.is_empty() { "{label}" } else { "{f.name}" } } }
    }
}

/// Words that stand for a file whose own copy Joy can't reach (some chat apps keep it to themselves).
fn hidden_file(b: &pine_apps::messages::Bubble) -> bool { b.media.is_empty() && b.text.lines().any(|l| pine_apps::log::PLACES.contains(&l.trim())) }

const LOCK: &str = "M7 11V8a5 5 0 0 1 10 0v3M5 11h14v10H5z";

/// A QR code, dark on white whatever the theme, so any camera reads it.
#[component]
fn JoyCode(text: String) -> Element {
    let Ok(qr) = qrcodegen::QrCode::encode_text(&text, qrcodegen::QrCodeEcc::Low) else { return rsx! {} };
    let mut d = String::new();
    for y in 0..qr.size() {
        for x in 0..qr.size() {
            if qr.get_module(x, y) { d.push_str(&format!("M{} {}h1v1h-1z", x + 4, y + 4)) }
        }
    }
    let side = qr.size() + 8;
    rsx! {
        svg { class: "m-qr", view_box: "0 0 {side} {side}", role: "img", "aria-label": "Your Joy code", "shape-rendering": "crispEdges",
            rect { width: "{side}", height: "{side}", fill: "#fff" }
            path { d, fill: "#000" }
        }
    }
}

#[component]
fn Messages(v: MessagesView) -> Element {
    if v.showing_me {
        return rsx! {
            div { class: "a-person",
                Avatar { initials: pine_apps::contacts::initials(if v.name.is_empty() { "Me" } else { &v.name }), hue: 200, big: true }
                h3 { if v.name.is_empty() { "Your Joy code" } else { "{v.name}" } }
            }
            div { class: "m-code p-glass",
                JoyCode { text: v.code.clone() }
                small { if v.name.is_empty() { "Add your name below first, so people see who they're adding." } else { "They scan this with Joy or their camera, and a chat with you opens." } }
                div { class: "a-btns",
                    button { "data-call": "messages.scan", "Scan theirs" }
                    button { class: "primary", "data-call": "messages.share", "Send as a link" }
                }
            }
            div { class: "a-form p-glass col", "data-form": "1",
                label { "Your name (people see it when you message them)"
                    input { id: "msg-name", name: "name", value: "{v.name}", placeholder: "Terry", "data-keep": "1", "data-ver": "{v.name}", autocapitalize: "words", "data-enter": "1" }
                }
                button { class: "primary", "data-call": "messages.name", "data-submit": "1", "Save name" }
            }
            div { class: "m-addr p-glass",
                small { "Your address, for JoyCreate on a PC. Anyone with it, or with your Joy code, can message you." }
                input { id: "msg-addr", readonly: true, value: "{v.address}", aria_label: "Your chat address" }
                button { class: "a-link", "data-call": "messages.share", "data-args": args(json!({ "text": v.address })), "Share just the address" }
            }
            div { class: "a-form p-glass col m-link", "data-form": "1",
                b { "Same address on all your devices" }
                small { "In JoyCreate on your PC, open Chat > Link a device, and paste its link here. This phone then uses your PC's address, and chats stay the same on both." }
                input { id: "msg-link", name: "link", placeholder: "joylink-…", "data-keep": "1", autocomplete: "off", autocapitalize: "off" }
                button { class: "primary", "data-call": "messages.link", "data-submit": "1", "data-clear": "1", "Use this address" }
                button { class: "a-link", "data-call": "messages.offer", "Link another device to this address" }
                if v.devices > 0 { small { "In sync with {v.devices} other device(s)." } }
                if !v.linking.is_empty() { small { class: "m-linking", "{v.linking}" } }
            }
            div { class: "m-net p-glass",
                b { "Peer-to-peer network" }
                span { "{v.peers} links open · {v.nearby} devices on this Wi-Fi · {v.waiting} waiting to go out" }
                if !v.net_error.is_empty() { small { class: "m-state bad", "{v.net_error}" } }
            }
        };
    }
    if v.adding {
        return rsx! {
            div { class: "a-bar",
                Search { id: "msg-who", live: "messages.who", value: v.who.clone(), placeholder: "Text a name or number".to_string() }
                button { class: "a-link", "data-call": "messages.back", "Cancel" }
            }
            for (i, t) in v.contacts.iter().enumerate() {
                button { key: "{i}", class: "a-contact m-row m-to", "data-call": "messages.new", "data-args": args(json!({ "to": t.number })),
                    Avatar { initials: t.initials.clone(), hue: t.hue, big: false }
                    div { class: "grow",
                        b { if t.name.is_empty() { "Text {t.number}" } else { "{t.name}" } }
                        small { if t.name.is_empty() { "Regular text (SMS)" } else { "Text · {t.number}" } }
                    }
                }
            }
            if v.contacts.is_empty() {
                p { class: "a-quiet", if v.who.is_empty() { "Type a phone number to text it. Contacts with a number show here too." } else { "No contact with a number matches. Type the whole number to text it." } }
            }
            h4 { "Or start a Joy chat" }
            div { class: "a-btns m-add",
                button { class: "primary", "data-call": "messages.scan", "Scan their Joy code" }
                button { "data-call": "messages.me", "Show my code" }
            }
            div { class: "a-form p-glass col", "data-form": "1",
                label { "Or paste their Joy link, chat address or a team invite"
                    input { id: "msg-to", name: "to", placeholder: "Joy link, jc…, 0x… or joyspace-…", "data-keep": "1", autocomplete: "off", autocapitalize: "off" }
                }
                small { class: "m-hint", "For a group, paste several addresses with commas between them. A Team Channels invite from JoyCreate (joyspace-…) adds that team's channels here." }
                label { "Group name (for a group)"
                    input { id: "msg-title", name: "title", placeholder: "Family", "data-keep": "1", autocapitalize: "words" }
                }
                div { class: "a-btns",
                    div { class: "p-gap" }
                    button { class: "primary", "data-call": "messages.new", "data-submit": "1", "data-clear": "1", "Start chat" }
                }
            }
        };
    }
    if let Some(t) = v.open.clone() {
        let ver = t.id.clone();
        return rsx! {
            div { class: "m-head",
                Avatar { initials: pine_apps::contacts::initials(&t.title), hue: pine_apps::contacts::hue(&t.title), big: false }
                div { class: "grow m-who", b { "{t.title}" } if t.joy && !t.group && (t.title.starts_with("jc") || t.title.starts_with("0x")) { small { "Not found online yet. Their name shows once they are." } } else if t.joy && !t.group { small { "{short(&t.sub)}" } } else { small { "{t.sub}" } } }
                if !t.joy && !t.group && t.sub.chars().any(|c| c.is_ascii_digit()) && !t.sub.contains('@') {
                    button { class: "a-icon-btn m-call", aria_label: "Call {t.title}", "data-call": "phone.dial", "data-args": args(json!({ "number": t.sub })), {icon(CALL)} }
                }
            }
            if t.joy && t.members.len() == 1 {
                p { class: "m-lock", {icon(LOCK)} span { "Only you see this. Joy can help here too: \"add milk to my grocery list\"." } }
            } else if t.joy {
                if !v.around.is_empty() { p { class: "m-around", i { class: if v.around.starts_with("Nearby") || v.around == "Online" { "m-dot on" } else { "m-dot" } } span { "{v.around}" } } }
                p { class: "m-lock", {icon(LOCK)} span { "End-to-end encrypted. Goes straight to them, no server." } }
            } else {
                p { class: "m-lock", span { if t.elsewhere.is_empty() { "Text messages. What you send from here goes as a regular text (SMS)." } else { "Text messages" } } }
            }
            div { class: "m-thread", id: "m-thread", "data-thread": "{t.id}",
                if t.bubbles.is_empty() { p { class: "a-empty", span { "Say hello." } } }
                for (i, b) in t.bubbles.iter().enumerate() {
                    if b.at > 0 && (i == 0 || pine_apps::paused(t.bubbles[i - 1].at, b.at)) { p { class: "m-when", {pine_apps::say_moment(b.at)} } }
                    div { class: if b.mine { "m-bubble mine" } else { "m-bubble" },
                        if !b.from.is_empty() { small { class: "m-from", "{b.from}" } }
                        for (j, f) in b.media.iter().enumerate() { Sent { key: "{j}", f: f.clone() } }
                        if !b.text.is_empty() { span { class: "m-words", Words { text: b.text.clone() } } }
                        if !t.joy && hidden_file(b) { button { class: "m-url", "data-call": "messages.texting_app", "See it in your texting app" } }
                        if b.mine && b.state == "queued" { small { class: "m-state", "Waiting for them to come online" } }
                        if b.state == "failed" { small { class: "m-state bad", "Couldn't be delivered" } }
                    }
                }
            }
            if t.history {
                p { class: "m-linking", "This was your phone's own address before you linked it to your PC. Your phone and PC now share one address, so this chat is kept as history. To chat, start a new one with someone else's address." }
            } else if !t.elsewhere.is_empty() {
                p { class: "m-linking", "{t.elsewhere}" }
                button { class: "a-chip", "data-call": "messages.texting_app", "Open it there" }
            } else {
            if v.attached {
                div { class: "m-attached p-glass",
                    img { class: "m-out", alt: "The picture you picked" }
                    span { "Goes as a picture message when you tap Send." }
                    button { class: "a-icon-btn", aria_label: "Take the picture off", "data-call": "messages.detach", {icon("M6 6l12 12M18 6L6 18")} }
                }
            }
            div { class: "a-form p-glass m-compose", "data-form": "1",
                // Shown where the phone app can pick a photo or take one (apps.js).
                if !t.joy && v.phone && !v.attached {
                    button { class: "a-icon-btn", hidden: true, aria_label: "Send a photo", "data-pick": "textpic", {icon("M4 5h16v14H4zM8.5 9.5h.01M4 16l5-5 4 4 2-2 5 5")} }
                    button { class: "a-icon-btn", hidden: true, aria_label: "Take a picture", "data-pick": "textcam", {icon("M4 8h3l2-3h6l2 3h3v11H4zM12 17a4 4 0 1 0 0-8 4 4 0 0 0 0 8z")} }
                }
                input { id: "msg-body", name: "body", placeholder: if v.attached { "Add a message" } else if t.joy { "Message" } else { "Text message" }, "data-keep": "1", "data-ver": "{ver}", "data-enter": "1" }
                button { class: "primary", "data-call": "messages.send", "data-args": args(json!({ "id": t.id })), "data-submit": "1", "data-clear": "1", "Send" }
            }
            }
            if t.joy && !t.people.is_empty() {
                div { class: "m-safety",
                    p { class: "a-quiet", "Abuse and objectionable content aren't allowed on Joy. Block anyone here, or report this chat to the Joy team." }
                    for w in t.people.iter() {
                        button { key: "{w.key}", class: if w.blocked { "a-chip" } else { "a-chip danger" }, "data-call": "messages.block",
                            "data-args": args(if t.id.starts_with("team:") { json!({ "address": w.key, "name": w.name, "blocked": !w.blocked, "team": t.id }) } else { json!({ "address": w.key, "name": w.name, "blocked": !w.blocked }) }),
                            "data-confirm": if w.blocked { "" } else { "Tap again to block them" },
                            if w.blocked { "Unblock {w.name}" } else { "Block {w.name}" }
                        }
                    }
                    button { class: "a-chip", "data-call": "messages.report", "Report this chat" }
                }
            }
            if t.joy {
                button { class: "a-link danger", "data-call": "messages.delete", "data-confirm": if t.id.starts_with("team:") { "Tap again to leave this space" } else { "Tap again to delete this conversation" }, if t.id.starts_with("team:") { "Leave this space" } else { "Delete conversation" } }
            }
        };
    }
    rsx! {
        div { class: "a-bar",
            Search { id: "messages-q", live: "messages.find", value: v.query.clone(), placeholder: "Search messages".to_string() }
            button { class: "a-fab", aria_label: "New message", "data-call": "messages.add", {icon(PLUS)} }
        }
        div { class: "m-status",
            i { class: if v.peers > 0 { "m-dot on" } else { "m-dot" } }
            span { if v.peers > 0 { "Peer to peer: online" } else { "Peer to peer: connecting…" } }
            if v.waiting > 0 { span { " · {v.waiting} waiting to go out" } }
            div { class: "p-gap" }
            button { class: "a-link", "data-call": "messages.me", "My Joy code" }
        }
        if v.list.is_empty() {
            div { class: "a-empty",
                i { {icon("M21 12a8 8 0 0 1-11.6 7.1L4 20l1-4.6A8 8 0 1 1 21 12z")} }
                b { if v.query.is_empty() { "No messages yet" } else { "Nothing matches" } }
                span { "Tap + to text someone or start a Joy chat." }
            }
        }
        for r in v.list.iter() {
            button { key: "{r.id}", class: if r.unread > 0 { "a-contact m-row unread" } else { "a-contact m-row" }, "data-call": "messages.open", "data-args": args(json!({ "id": r.id })),
                Avatar { initials: r.initials.clone(), hue: r.hue, big: false }
                div { class: "grow",
                    b { "{r.title}" if r.group { " · group" } }
                    small { if !r.joy { "Text · " } "{r.last}" }
                }
                div { class: "m-side",
                    if r.at > 0 { time { {pine_apps::say_when(r.at)} } }
                    if r.unread > 0 { i { class: "m-badge", "{r.unread}" } }
                }
            }
        }
    }
}

fn short(id: &str) -> String {
    if id.len() > 14 { format!("{}…{}", &id[..8], &id[id.len() - 4..]) } else { id.to_string() }
}
