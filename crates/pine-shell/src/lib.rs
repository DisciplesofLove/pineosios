//! PineOS phone shell in the Joy OS look: status bar, clock, "Ask Joy",
//! notifications, app grid, dock and the agent sheet. Styles are JoyCreate's
//! Aurora tokens (`assets/aurora.css`, copied from joy-theme) plus a phone
//! layout (`assets/phone.css`).
//!
//! The components are pure: they render a [`ShellState`] snapshot. The
//! launcher (feature `desktop`) fills it from the PineOS bus.

use dioxus::prelude::*;
use serde::{Deserialize, Serialize};

#[cfg(feature = "app")]
pub mod app;
pub mod apps;
pub use pine_apps::{phone::{CallView, PhoneView}, Glance, View};
pub mod plan;
pub use plan::{PlanOffer, PlanView};

pub const FONTS: &str = include_str!("../assets/fonts.css");
pub const AURORA: &str = include_str!("../assets/aurora.css");
pub const PHONE: &str = include_str!("../assets/phone.css");
pub const PLAN: &str = include_str!("../assets/plan.css");
pub use apps::{APPS_CSS, APPS_JS};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Note { pub id: u64, pub app: String, pub title: String, pub body: String, pub when: String }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Line {
    You(String), Joy(String), Confirm(String), Thinking,
    /// Something Joy or ATOM finished: a heading, what was said, and buttons
    /// as (label, action JSON). The phone's bridge sends a button's action on tap.
    Done { title: String, text: String, buttons: Vec<(String, String)> },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Network { pub ssid: String, pub signal: u8, pub secure: bool }

/// A full-screen app page over the home screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Page {
    /// Recent calls, contacts and the keypad.
    Phone { view: PhoneView },
    Messages { inbox: Vec<(String, String)> },
    Settings { networks: Vec<Network> },
    /// Joy Wireless "My plan".
    Plan { plan: PlanView },
    /// A built-in app (calculator, notes, clock, ...), see [`apps`].
    App { view: View },
    Soon { name: String },
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ShellState {
    pub time: String,
    pub date: String,
    pub battery: u8,
    pub charging: bool,
    pub wifi: Option<String>,
    pub carrier: Option<String>,
    /// Which AI the agent is using ("joy-ai", "local", ...).
    pub ai: String,
    pub ai_online: bool,
    /// Simulated or real hardware.
    pub hardware: String,
    pub notes: Vec<Note>,
    /// Agent sheet contents; `None` keeps the sheet closed.
    pub chat: Option<Vec<Line>>,
    pub page: Option<Page>,
    /// A short message at the top, such as an error.
    pub toast: Option<String>,
    /// Next alarm, timer, event and the weather, under the clock.
    #[serde(default)]
    pub glance: Vec<Glance>,
    /// Joy Store apps on the home screen.
    #[serde(default)]
    pub tiles: Vec<pine_apps::market::Tile>,
    /// The call going on now: a bar on every screen goes back to it or ends it.
    #[serde(default)]
    pub call: Option<CallView>,
}

/// What the user did. The launcher turns these into bus calls.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    OpenJoy,
    Ask(String),
    Confirm(bool),
    Open(&'static str),
    Back,
    Dial(String),
    HangUp,
    JoinWifi(String),
    Dismiss(u64),
    /// Start Joy Wireless service with this plan id.
    Activate(String),
    /// Re-apply the carrier's APN and VoLTE settings.
    SetupCarrier,
    /// A bus call from an app screen (`notes.save`, `clock.timer`, ...).
    Call { method: String, args: serde_json::Value },
}

#[derive(Clone, Copy)]
struct Act(EventHandler<Action>);

fn act(a: Action) {
    if let Some(Act(h)) = try_consume_context::<Act>() { h.call(a) }
}

/// Everything, including styles. Mount this as the window's root.
#[component]
pub fn Shell(state: ShellState, #[props(default)] on_action: EventHandler<Action>) -> Element {
    use_context_provider(|| Act(on_action));
    rsx! {
        style { {FONTS} }
        style { {AURORA} }
        style { {PHONE} }
        style { {PLAN} }
        style { {APPS_CSS} }
        Home { state }
    }
}

const ICONS: &[(&str, &str, &str)] = &[
    ("phone", "Phone", "M5 4h4l2 5-2.5 1.5a11 11 0 0 0 5 5L15 13l5 2v4a2 2 0 0 1-2 2A16 16 0 0 1 3 6a2 2 0 0 1 2-2"),
    ("messages", "Messages", "M21 12a8 8 0 0 1-11.6 7.1L4 20l1-4.6A8 8 0 1 1 21 12z"),
    ("browser", "Browser", "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM3 12h18M12 3c2.5 2.6 3.8 5.6 3.8 9s-1.3 6.4-3.8 9c-2.5-2.6-3.8-5.6-3.8-9S9.5 5.6 12 3"),
    ("camera", "Camera", "M4 8h3l2-3h6l2 3h3v11H4zM12 10a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7"),
    ("clock", "Clock", "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 7v5l3 2"),
    ("calendar", "Calendar", "M4 6h16v14H4zM4 10h16M8 3v4M16 3v4M8 14h.01M12 14h.01M16 14h.01M8 17h.01M12 17h.01"),
    ("weather", "Weather", "M8 2.5v1.5M3 5l1 1M1.5 10H3M12.8 5l-1 1M5 11.5a3.5 3.5 0 0 1 6.5-2.3M9 21h8a3.5 3.5 0 0 0 .3-7 5 5 0 0 0-9.6 1.3A2.9 2.9 0 0 0 9 21z"),
    ("notes", "Notes", "M6 3h9l4 4v14H6zM9 9h6M9 13h6M9 17h4"),
    ("calc", "Calculator", "M6 3h12v18H6zM9 7h6M9 11h.01M12 11h.01M15 11h.01M9 14h.01M12 14h.01M15 14h.01M9 17h.01M12 17h.01M15 17h.01"),
    ("contacts", "Contacts", "M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM4 21a8 8 0 0 1 16 0"),
    ("files", "Files", "M3 6h6l2 2h10v11H3z"),
    ("store", "Joy Store", "M5 8h14l-1 12H6zM9 8V6a3 3 0 0 1 6 0v2M10 13l1.5 1.5L14.5 11"),
    ("settings", "Settings", "M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6zM19.4 15a1.6 1.6 0 0 0 .3 1.8l.1.1-2 2-.1-.1a1.6 1.6 0 0 0-2.7 1.1V20h-3v-.1A1.6 1.6 0 0 0 9.3 18.8l-.1.1-2-2 .1-.1A1.6 1.6 0 0 0 6.2 14H6v-3h.1a1.6 1.6 0 0 0 1.1-2.7l-.1-.1 2-2 .1.1A1.6 1.6 0 0 0 12 5.2V5h3v.1a1.6 1.6 0 0 0 2.7 1.1l.1-.1 2 2-.1.1a1.6 1.6 0 0 0 1.1 2.7h.1v3h-.1z"),
    ("create", "Joy Create", "M12 3l2.2 5.8L20 11l-5.8 2.2L12 19l-2.2-5.8L4 11l5.8-2.2z"),
    ("plan", "My plan", "M7 3h7l4 4v14H7zM10 11h5v6h-5zM12.5 11v6M10 14h5"),
];

/// The office suite (JoyCreate's Craft Studio on the phone). Not on the home
/// grid, so the apps people placed there keep their spots: they're in All
/// apps, Search, Joy, and Done cards open them.
pub const SUITE: &[(&str, &str, &str)] = &[
    ("writer", "Writer", "M4 20h4L19 9l-4-4L4 16zM13.5 6.5l4 4M14 20h6"),
    ("sheets", "Sheets", "M4 4h16v16H4zM4 9.5h16M4 15h16M9.5 4v16M15 4v16"),
    ("slides", "Slides", "M3 4h18v12H3zM8 20h8M12 16v4M7 8h6M7 11h10"),
    ("pdf", "PDF", "M7 3h7l5 5v13H7zM14 3v5h5M9.5 17v-4h1.5a1.2 1.2 0 0 1 0 2.4H9.5M14 17v-4h1a2 2 0 0 1 0 4z"),
    ("photo", "Photo", "M4 7h3l2-3h6l2 3h3v12H4zM12 10a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7z"),
    ("vector", "Vector", "M4 20l1-4L16 5l3 3L8 19zM14 7l3 3"),
    ("layout", "Page Layout", "M4 4h16v16H4zM4 9h16M9 9v11"),
];

/// The `'static` id of a home screen app.
pub fn static_id(id: &str) -> Option<&'static str> {
    if id == "search" { return Some("search") }
    ICONS.iter().chain(SUITE).find(|i| i.0 == id).map(|i| i.0)
}

fn glance_icon(kind: &str) -> &'static str {
    match kind {
        "weather" => apps::weather_icon("partly"),
        "calendar" => ICONS.iter().find(|i| i.0 == "calendar").unwrap().2,
        "alarm" => "M12 6a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM12 10v3l2 1M5 3L2 6M19 3l3 3",
        _ => ICONS.iter().find(|i| i.0 == "clock").unwrap().2,
    }
}

/// The built-in apps that start on the home screen (not the dock's four).
pub fn home_apps() -> &'static [(&'static str, &'static str, &'static str)] { &ICONS[4..] }

pub fn app_label(id: &str) -> &'static str {
    ICONS.iter().chain(SUITE).find(|i| i.0 == id).map(|i| i.1).unwrap_or("App")
}

pub(crate) fn icon(path: &'static str) -> Element {
    rsx! {
        svg { view_box: "0 0 24 24", fill: "none", stroke: "currentColor", stroke_width: "1.8",
            stroke_linecap: "round", stroke_linejoin: "round", path { d: path } }
    }
}

#[component]
fn AppIcon(id: &'static str, label: &'static str, path: &'static str) -> Element {
    rsx! {
        button { class: if id == "create" { "p-app joy" } else { "p-app" }, "data-app": id,
            onclick: move |_| act(Action::Open(id)),
            i { {icon(path)} }
            span { "{label}" }
        }
    }
}

#[component]
fn StatusBar(state: ShellState) -> Element {
    let pct = format!("--pct: {}", state.battery as f32 / 100.0);
    let ai_class = if state.ai_online { "p-ai on" } else { "p-ai" };
    // "local:credit": the PC answered but its AI account is out of credit.
    let ai_label = if state.ai_online { "World AI" } else if state.ai == "local:credit" { "Out of credit" } else { "Offline AI" };
    rsx! {
        div { class: "p-status",
            span { "{state.time}" }
            if let Some(c) = &state.carrier { span { "{c}" } }
            div { class: "p-gap" }
            span { class: ai_class, title: "{state.ai}", i {} "{ai_label}" }
            if state.wifi.is_some() {
                {icon("M2 9a15 15 0 0 1 20 0M5.5 12.5a10 10 0 0 1 13 0M9 16a5 5 0 0 1 6 0M12 19.5h.01")}
            }
            span { class: if state.charging { "p-batt p-chg" } else { "p-batt" }, b { style: "{pct}" } "{state.battery}%" }
        }
    }
}

/// A call is on: who with, a tap back to it, and End, wherever the owner is in Joy.
#[component]
fn CallBar(c: CallView) -> Element {
    rsx! {
        div { class: if c.state == "ringing" { "p-callbar ringing" } else { "p-callbar" },
            button { class: "p-callback", aria_label: "Go to the call", "data-open": "phone",
                {icon(apps::CALL)}
                b { if c.who.is_empty() { "Call" } else { "{c.who}" } }
                span { "data-base": "0", "data-since": "{c.since}", {apps::call_words(&c)} }
            }
            button { class: "p-callend", "data-call": "phone.hangup", if c.state == "ringing" { "Decline" } else { "End" } }
        }
    }
}

#[component]
fn Home(state: ShellState) -> Element {
    rsx! {
        div { class: "p-screen",
            StatusBar { state: state.clone() }
            if let Some(c) = &state.call { CallBar { c: c.clone() } }
            if let Some(t) = &state.toast { div { class: "p-toast p-glass", "{t}" } }
            div { class: "p-clock",
                h1 { "{state.time}" }
                p { "{state.date}" }
                if !state.glance.is_empty() {
                    div { class: "p-glance",
                        for (i, g) in state.glance.iter().enumerate() {
                            button { key: "{i}", class: "p-chip", "data-open": "{g.app}", onclick: { let app = g.app.clone(); move |_| if let Some(id) = static_id(&app) { act(Action::Open(id)) } },
                                {icon(glance_icon(&g.icon))} "{g.text}"
                            }
                        }
                    }
                }
            }
            div { class: "p-ask-row",
                button { class: "p-ask p-glass", onclick: move |_| act(Action::OpenJoy),
                    i { class: "p-orb" }
                    span { "Ask Joy anything" }
                    {icon("M12 3a3 3 0 0 0-3 3v6a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3zM5 11a7 7 0 0 0 14 0M12 18v3")}
                }
                button { class: "p-find p-glass", aria_label: "Search", "data-open": "search", {icon("M11 4a7 7 0 1 0 0 14 7 7 0 0 0 0-14zM20 20l-4-4")} }
            }
            div { class: "p-notes",
                for n in state.notes.iter().take(3) {
                    div { key: "{n.id}", class: if n.app == "Clock" { "p-note p-glass alert" } else { "p-note p-glass" }, "data-id": "{n.id}",
                        b { "{n.title}" }
                        button { class: "p-x", aria_label: "Dismiss", onclick: { let id = n.id; move |_| act(Action::Dismiss(id)) }, "×" }
                        small { if n.when.is_empty() { "{n.app}" } else { "{n.app} · {n.when}" } }
                        span { "{n.body}" }
                    }
                }
            }
            div { class: "p-apps",
                for &(id, label, path) in &ICONS[4..] { AppIcon { key: "{id}", id, label, path } }
                for t in state.tiles.iter() {
                    button { key: "w{t.id}", class: "p-app web", "data-call": "store.launch", "data-args": serde_json::json!({ "id": t.id }).to_string(),
                        i { class: logo(&t.site, &t.icon).1, style: "--h: {t.hue}{logo(&t.site, &t.icon).0}", "data-icon": "{t.package}", "data-site": "{t.site}", "{t.letter}" }
                        span { "{t.name}" }
                    }
                }
            }
            nav { class: "p-dock p-glass",
                for &(id, label, path) in &ICONS[..4] { AppIcon { key: "{id}", id, label, path } }
            }
            div { class: "p-home-bar" }
            if let Some(page) = &state.page { AppPage { page: page.clone(), state: state.clone() } }
            if let Some(chat) = &state.chat { AgentSheet { chat: chat.clone(), ai: state.ai.clone() } }
        }
    }
}

#[component]
fn AppPage(page: Page, state: ShellState) -> Element {
    let title = match &page {
        Page::Phone { .. } => "Phone".to_string(),
        Page::Messages { .. } => "Messages".to_string(),
        Page::Settings { .. } => "Settings".to_string(),
        Page::Plan { .. } => "My plan".to_string(),
        Page::App { view } => apps::title(view).to_string(),
        Page::Soon { name } => name.clone(),
    };
    rsx! {
        section { class: "p-page",
            StatusBar { state: state.clone() }
            if let Some(c) = state.call.as_ref().filter(|_| !matches!(page, Page::Phone { .. })) { CallBar { c: c.clone() } }
            header { class: "p-page-top",
                button { class: "p-back", aria_label: "Back", onclick: move |_| act(Action::Back), {icon("M15 5l-7 7 7 7")} }
                h2 { "{title}" }
            }
            div { class: "p-page-body",
                match page {
                    Page::Phone { view } => rsx! { apps::Phone { v: view } },
                    Page::Messages { inbox } => rsx! {
                        if inbox.is_empty() { p { class: "p-empty", "No messages yet." } }
                        for (i, (from, body)) in inbox.iter().enumerate() {
                            div { key: "{i}", class: "p-row p-glass", b { "{from}" } span { "{body}" } }
                        }
                        button { class: "primary p-wide", onclick: move |_| act(Action::OpenJoy), "New message with Joy" }
                    },
                    Page::Settings { networks } => rsx! {
                        h4 { "Wi-Fi" }
                        for n in networks.iter() {
                            button { key: "{n.ssid}", class: "p-row p-glass p-net",
                                onclick: { let s = n.ssid.clone(); move |_| act(Action::JoinWifi(s.clone())) },
                                b { "{n.ssid}" }
                                span { if state.wifi.as_deref() == Some(n.ssid.as_str()) { "Connected" } else if n.secure { "Secured · {n.signal}%" } else { "Open · {n.signal}%" } }
                            }
                        }
                        h4 { "Phone" }
                        div { class: "p-row p-glass", b { "Battery" } span { "{state.battery}%" if state.charging { " · charging" } } }
                        div { class: "p-row p-glass", b { "Assistant" } span { "{state.ai}" } }
                        div { class: "p-row p-glass", b { "Hardware" } span { "{state.hardware}" } }
                    },
                    Page::Plan { plan } => rsx! { plan::PlanPage { plan } },
                    Page::App { view } => rsx! { apps::AppBody { view } },
                    Page::Soon { name } => rsx! { p { class: "p-empty", "{name} is coming in a later milestone. Ask Joy in the meantime." } },
                }
            }
        }
    }
}

const KEY_LETTERS: [(&str, &str); 8] = [("2", "ABC"), ("3", "DEF"), ("4", "GHI"), ("5", "JKL"), ("6", "MNO"), ("7", "PQRS"), ("8", "TUV"), ("9", "WXYZ")];

#[component]
pub(crate) fn Dialer(#[props(default)] people: Vec<pine_apps::phone::Dialable>, #[props(default)] last: String) -> Element {
    let mut number = use_signal(String::new);
    let again = last.clone();
    rsx! {
        div { class: "p-dialer", "data-people": serde_json::to_string(&people).unwrap_or_default(), "data-last": "{last}",
            div { class: "p-number", if number().is_empty() { span { class: "p-hint", "Enter a number" } } else { "{number}" } }
            // Who that could be, by number or by the letters on the keys (bridge.js fills it).
            div { class: "p-match" }
            div { class: "p-keys",
                for k in ["1", "2", "3", "4", "5", "6", "7", "8", "9", "*", "0", "#"] {
                    button { key: "{k}", class: "p-key", "data-letters": KEY_LETTERS.iter().find(|l| l.0 == k).map(|l| l.1), onclick: move |_| number.write().push_str(k), "{k}" }
                }
            }
            div { class: "p-call-row",
                button { class: "p-key", aria_label: "Delete", onclick: move |_| { number.write().pop(); }, "⌫" }
                button { class: "p-call", disabled: number().is_empty() && last.is_empty(),
                    // Nothing typed: the number dialled last comes back, to call with a second tap.
                    onclick: move |_| if number().is_empty() { number.set(again.clone()) } else { act(Action::Dial(number())) }, "Call" }
                button { class: "p-key", aria_label: "Plus", onclick: move |_| number.write().push('+'), "+" }
            }
        }
    }
}

#[component]
fn AgentSheet(chat: Vec<Line>, ai: String) -> Element {
    let mut draft = use_signal(String::new);
    // The input is uncontrolled so fast typing stays intact; it is cleared
    // directly after sending.
    let waiting = matches!(chat.last(), Some(Line::Confirm(_)));
    let mut send = move || {
        let t = draft().trim().to_string();
        if !t.is_empty() { draft.set(String::new());
            dioxus::document::eval("const i = document.getElementById('joy-input'); if (i) i.value = '';");
            act(Action::Ask(t)) }
    };
    rsx! {
        div { class: "p-scrim", onclick: move |_| act(Action::Back) }
        section { class: "p-sheet p-glass",
            // Drag this down (or tap the X, outside the sheet, or Back) to close Joy.
            div { class: "p-grab", aria_hidden: "true" }
            header {
                i { class: "p-orb" }
                h3 { "Joy" }
                small { "{ai}" }
                button { class: "p-close", aria_label: "Close Joy", onclick: move |_| act(Action::Back), {icon("M6 6l12 12M18 6L6 18")} }
            }
            div { class: "p-chat",
                if chat.is_empty() {
                    div { class: "p-msg joy", "Hi! I can call and text your contacts, set timers and alarms, take notes, keep your calendar, do math, check the weather and open apps and web pages. Ask for several things at once if you like." }
                    div { class: "p-suggest",
                        for q in ["What's my day?", "Set a timer for 10 minutes", "What's the weather?", "Open Telegram", "What apps can I install?"] {
                            button { key: "{q}", "data-ask": q, "{q}" }
                        }
                    }
                }
                for (i, l) in chat.iter().enumerate() {
                    match l {
                        Line::You(t) => rsx! { div { key: "{i}", class: "p-msg you", "{t}" } },
                        Line::Joy(t) => rsx! { div { key: "{i}", class: "p-msg joy", "{t}" } },
                        Line::Thinking => rsx! { div { key: "{i}", class: "p-msg joy p-dots", "Thinking…" } },
                        Line::Done { title, text, buttons } => rsx! {
                            div { key: "{i}", class: "p-msg joy p-done",
                                b { "{title}" }
                                if !text.is_empty() { p { "{text}" } }
                                div { class: "p-done-acts",
                                    for (j, (label, send)) in buttons.iter().enumerate() {
                                        button { key: "{j}", class: if j == 0 { "pm-send primary" } else { "pm-send" }, "data-send": "{send}", "{label}" }
                                    }
                                }
                            }
                        },
                        Line::Confirm(t) => rsx! {
                            div { key: "{i}", class: "p-msg joy", "{t}",
                                if waiting && i + 1 == chat.len() {
                                    div { class: "p-confirm",
                                        button { onclick: move |_| act(Action::Confirm(false)), "Not now" }
                                        button { class: "primary", onclick: move |_| act(Action::Confirm(true)), "Yes, do it" }
                                    }
                                }
                            }
                        },
                    }
                }
            }
            div { class: "p-compose",
                input { id: "joy-input", placeholder: "Message Joy", autofocus: true,
                    oninput: move |e| draft.set(e.value()),
                    onkeydown: move |e| if e.key() == Key::Enter { send() } }
                button { class: "primary", aria_label: "Send", onclick: move |_| send(), {icon("M5 12h14M13 6l6 6-6 6")} }
            }
        }
    }
}

/// Render a state to static HTML (previews, tests). Buttons do nothing.
pub fn render_html(state: ShellState) -> String {
    #[component]
    fn Root(state: ShellState) -> Element {
        rsx! { Shell { state } }
    }
    let mut dom = VirtualDom::new_with_props(Root, RootProps { state });
    dom.rebuild_in_place();
    dioxus_ssr::render(&dom)
}

/// A sample state for previews and tests.
pub fn sample(with_chat: bool) -> ShellState {
    ShellState {
        time: "10:32".into(),
        date: "Monday, November 23".into(),
        battery: 76,
        charging: false,
        wifi: Some("HomeNet".into()),
        carrier: Some("Joy Wireless".into()),
        ai: "joy-ai".into(),
        ai_online: true,
        hardware: "sim".into(),
        notes: vec![
            Note { id: 1, app: "Messages".into(), title: "Mom".into(), body: "Dinner at 7?".into(), when: "2m".into() },
            Note { id: 2, app: "Joy".into(), title: "Reminder".into(), body: "Charge the phone".into(), when: "now".into() },
        ],
        chat: with_chat.then(|| vec![
            Line::You("text mom I'll be there at 7".into()),
            Line::Confirm("Should I text Mom \"I'll be there at 7\"?".into()),
        ]),
        page: None,
        toast: None,
        glance: vec![],
        tiles: vec![],
        call: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn renders_home_and_confirmation() {
        let html = render_html(sample(true));
        assert!(html.contains("Ask Joy anything"));
        assert!(html.contains("Yes, do it"));
        assert!(html.contains("--j-void"), "Aurora tokens included");
    }
}

/// An app's own logo as (style to add, class) for its tile. On the phones the
/// page paints logos itself (bridge.js); the PinePhone's window has no such
/// helper, so there they are part of the tile.
#[cfg(feature = "unix-bus")]
pub(crate) fn logo(site: &str, icon: &str) -> (String, &'static str) {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static SEEN: Mutex<Option<HashMap<String, Option<String>>>> = Mutex::new(None);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let src = seen.get_or_insert_with(HashMap::new).entry(format!("{site}|{icon}")).or_insert_with(|| {
        if icon.is_empty() { return pine_apps::logos::for_site(site) }
        let b = std::fs::read(icon).ok()?;
        pine_apps::siteicon::sniff(&b).map(|mime| format!("data:{mime};base64,{}", pine_apps::b64::encode(&b)))
    });
    match src {
        Some(s) => (format!("; background: transparent url({s}) center / cover no-repeat !important"), "has"),
        None => (String::new(), ""),
    }
}
#[cfg(not(feature = "unix-bus"))]
pub(crate) fn logo(_: &str, _: &str) -> (&'static str, &'static str) { ("", "") }
