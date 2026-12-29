//! The interactive shell: owns the live [`ShellState`] and turns [`Action`]s
//! into PineOS bus calls. The transport is injectable with [`set_bus`]:
//! the desktop/phone launcher uses [`UnixBus`] (the `pineos daemon` socket);
//! the Android/iOS app can install an in-process bus instead.

use crate::*;
use crate::Action;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// Something that answers PineOS bus requests (blocking is fine; calls run off the UI thread).
pub trait Bus: Send + Sync {
    fn call(&self, service: &str, method: &str, params: Value) -> Result<Value, String>;
}

static BUS: OnceLock<Arc<dyn Bus>> = OnceLock::new();

/// Install the transport before launching [`App`]. Only the first call counts.
pub fn set_bus(bus: Arc<dyn Bus>) {
    let _ = BUS.set(bus);
}

/// The `pineos daemon` Unix socket.
#[cfg(feature = "unix-bus")]
pub struct UnixBus;

#[cfg(feature = "unix-bus")]
impl Bus for UnixBus {
    fn call(&self, svc: &str, method: &str, params: Value) -> Result<Value, String> {
        use pine_core::bus::{Client, Response};
        let mut c = Client::connect(&pine_core::bus_socket()).map_err(|e| format!("PineOS service isn't running ({e})"))?;
        match c.call(svc, method, params).map_err(|e| e.to_string())? {
            Response::Ok { result } => Ok(result),
            Response::Error { message } => Err(message),
        }
    }
}

/// The toast on screen came from the background refresh, not from something the user did.
static REFRESH_ERR: AtomicBool = AtomicBool::new(false);

/// One bus call, off the UI thread.
async fn call(svc: &'static str, method: &'static str, params: Value) -> Result<Value, String> {
    let bus = BUS.get().cloned().ok_or("no bus installed (call pine_shell::app::set_bus)")?;
    tokio::task::spawn_blocking(move || bus.call(svc, method, params)).await.map_err(|e| e.to_string())?
}

/// A bus call with names only known at run time (app screens).
async fn call_dyn(svc: String, method: String, params: Value) -> Result<Value, String> {
    let bus = BUS.get().cloned().ok_or("no bus installed (call pine_shell::app::set_bus)")?;
    tokio::task::spawn_blocking(move || bus.call(&svc, &method, params)).await.map_err(|e| e.to_string())?
}

/// Redraw the open app screen from its service.
async fn app_view(mut state: Signal<ShellState>, app: &'static str, fresh: bool) {
    match call_dyn(app.into(), "view".into(), json!({ "fresh": fresh })).await {
        Ok(v) => if let Some(view) = View::from_bus(&v) {
            let mut s = state.write();
            // Only if the user is still on that app (or just opened it).
            if fresh || matches!(&s.page, Some(Page::App { view: open }) if open.app() == app) { s.page = Some(Page::App { view }) }
        },
        Err(e) => state.write().toast = Some(e),
    }
}

/// Show the Phone screen, or redraw it if it's still open.
async fn phone_view(mut state: Signal<ShellState>, open: bool, fresh: bool) {
    match call("phone", "book", json!({ "fresh": fresh })).await.and_then(|v| serde_json::from_value(v).map_err(|e| e.to_string())) {
        Ok(view) => { let mut s = state.write(); if open || matches!(s.page, Some(Page::Phone { .. })) { s.page = Some(Page::Phone { view }) } }
        Err(e) => state.write().toast = Some(e),
    }
}

fn on_phone(state: Signal<ShellState>) -> bool { matches!(state.peek().page, Some(Page::Phone { .. })) }

fn open_app(state: Signal<ShellState>) -> Option<&'static str> {
    match &state.peek().page { Some(Page::App { view }) => Some(view.app()), _ => None }
}

/// Runs `assets/apps.js` in the window and passes its actions back to Rust.
const DESKTOP_GLUE: &str = r#"
window.pine = window.pine || {};
window.pine.send = a => dioxus.send(a);
document.addEventListener('click', e => {
  const b = e.target.closest('button');
  if (b && window.pineApps && (b.dataset.call || b.dataset.open || b.dataset.ask) && !b.dataset.app) { e.preventDefault(); window.pineApps.click(b); }
}, true);
await new Promise(() => {});
"#;

fn now(s: &mut ShellState) {
    let t = chrono::Local::now();
    s.time = t.format("%-I:%M").to_string();
    s.date = t.format("%A, %B %-d").to_string();
}

async fn refresh(mut state: Signal<ShellState>) {
    let info = call("system", "info", Value::Null).await;
    let batt = call("power", "battery", Value::Null).await;
    let wifi = call("wifi", "current", Value::Null).await;
    let notes = call("notify", "list", Value::Null).await;
    let glance = call("apps", "glance", Value::Null).await;
    let tiles = call("store", "tiles", Value::Null).await;
    let on_call = call("phone", "now", Value::Null).await;
    if let Some(app) = open_app(state) { app_view(state, app, false).await }
    if on_phone(state) { phone_view(state, false, false).await }
    let mut s = state.write();
    now(&mut s);
    match info {
        Ok(i) => {
            s.ai = i["ai"].as_str().unwrap_or("local").to_string();
            s.ai_online = !s.ai.starts_with("local");
            s.hardware = i["hardware"].as_str().unwrap_or("").to_string();
            // "Joy Wireless" only once it is open; until then the phone is on its own carrier.
            s.carrier = (s.hardware == "sim" || i["carrier_open"] == true).then(|| if s.hardware == "sim" { "Simulated".into() } else { "Joy Wireless".into() });
            if REFRESH_ERR.swap(false, Ordering::Relaxed) { s.toast = None }
        }
        Err(e) => { REFRESH_ERR.store(true, Ordering::Relaxed); s.toast = Some(e) }
    }
    if let Ok(b) = batt {
        s.battery = b["percent"].as_u64().unwrap_or(0) as u8;
        s.charging = b["charging"] == true;
    }
    if let Ok(w) = wifi { s.wifi = w["connected"].as_str().map(String::from) }
    if let Ok(g) = glance { s.glance = serde_json::from_value(g).unwrap_or_default() }
    if let Ok(c) = on_call { s.call = serde_json::from_value(c).unwrap_or_default() }
    if let Ok(t) = tiles { s.tiles = serde_json::from_value(t).unwrap_or_default() }
    if let Ok(n) = notes {
        s.notes = n.as_array().into_iter().flatten().map(|n| Note {
            id: n["id"].as_u64().unwrap_or(0),
            app: n["app"].as_str().unwrap_or("").to_string(),
            title: n["title"].as_str().unwrap_or("").to_string(),
            body: n["body"].as_str().unwrap_or("").to_string(),
            when: String::new(),
        }).collect();
    }
}

/// Replace the trailing "Thinking…" with the agent's answer.
fn agent_answer(mut state: Signal<ShellState>, r: Result<Value, String>) {
    let line = match r {
        Ok(o) if o["kind"] == "needs_confirmation" => Line::Confirm(o["prompt"].as_str().unwrap_or("").into()),
        Ok(o) => Line::Joy(o["text"].as_str().unwrap_or("").into()),
        Err(e) => Line::Joy(format!("Sorry, that failed: {e}")),
    };
    let mut s = state.write();
    if let Some(chat) = s.chat.as_mut() {
        if chat.last() == Some(&Line::Thinking) { chat.pop(); }
        chat.push(line);
    }
}

fn thinking(state: &mut Signal<ShellState>, you: Option<String>) {
    let mut s = state.write();
    let chat = s.chat.get_or_insert_with(Vec::new);
    if let Some(t) = you { chat.push(Line::You(t)) }
    chat.push(Line::Thinking);
}

fn toast(mut state: Signal<ShellState>, r: Result<Value, String>) -> Option<Value> {
    match r {
        Ok(v) => Some(v),
        Err(e) => { state.write().toast = Some(e); None }
    }
}

/// Open an app's page (what tapping its icon does).
async fn open_page(mut state: Signal<ShellState>, id: &'static str) {
    if id == "create" { state.write().chat.get_or_insert_with(Vec::new); return }
    let page = match id {
    "phone" => { phone_view(state, true, true).await; return }
    "messages" => { app_view(state, "messages", true).await; return }
    "settings" => {
        let v = toast(state, call("wifi", "scan", Value::Null).await).unwrap_or(Value::Null);
        Page::Settings { networks: serde_json::from_value(v).unwrap_or_default() }
    }
    "plan" => {
        let Some(v) = toast(state, call("carrier", "plan", Value::Null).await) else { return };
        Page::Plan { plan: PlanView::from_bus(&v) }
    }
    app if pine_apps::is_app(app) => { app_view(state, app, true).await; return }
    other => Page::Soon { name: app_label(other).into() },
};
state.write().page = Some(page);
}

/// The whole phone UI. Call [`set_bus`] first.
#[component]
pub fn App() -> Element {
    let mut state = use_signal(|| {
        let mut s = ShellState { ai: "local".into(), ..Default::default() };
        now(&mut s);
        s
    });
    use_future(move || async move {
        loop {
            refresh(state).await;
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
    });

    let on_action = move |a: Action| {
        if let Action::Open(id) = a { if state.peek().page.as_ref().is_some_and(|p| matches!(p, Page::App { view } if view.app() == id)) { return } }
        state.write().toast = None;
        match a {
            Action::OpenJoy => { state.write().chat.get_or_insert_with(Vec::new); }
            Action::Back => {
                let inner = match &state.peek().page { Some(Page::App { view }) if state.peek().chat.is_none() && view.inner() => Some(view.app()), _ => None };
                if let Some(app) = inner {
                    spawn(async move { let _ = call_dyn(app.into(), "back".into(), Value::Null).await; app_view(state, app, false).await });
                    return;
                }
                let mut s = state.write();
                if s.chat.is_some() { s.chat = None } else { s.page = None }
            }
            Action::Call { method, args } => { spawn(async move {
                let (svc, m) = method.split_once('.').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((method.clone(), String::new()));
                // The Phone screen's ways into Messages and Contacts.
                let (svc, m) = match (svc.as_str(), m.as_str()) {
                    ("phone", "text") => { app_view(state, "messages", true).await; ("messages".into(), "new".into()) }
                    ("phone", "new") => { app_view(state, "contacts", true).await; ("contacts".into(), "new".into()) }
                    _ => (svc, m),
                };
                let r = call_dyn(svc.clone(), m.clone(), args).await;
                let Some(v) = toast(state, r) else { return };
                if let Some(text) = v["ask"].as_str().map(String::from) {
                    state.write().page = None;
                    thinking(&mut state, Some(text.clone()));
                    agent_answer(state, call("agent", "ask", json!({ "text": text })).await);
                    return;
                }
                if let Some(id) = v["open"].as_str().and_then(static_id) { open_page(state, id).await; return }
                match (svc.as_str(), m.as_str()) {
                    ("phone", "dial") => { phone_view(state, true, false).await; return }
                    ("sms", "send") => state.write().toast = Some(format!("Text sent to {}.", v["to"].as_str().unwrap_or("them"))),
                    _ => {}
                }
                if let Some(app) = open_app(state) { app_view(state, app, false).await }
                refresh(state).await;
            }); }
            Action::Ask(t) => {
                thinking(&mut state, Some(t.clone()));
                spawn(async move { agent_answer(state, call("agent", "ask", json!({ "text": t })).await) });
            }
            Action::Confirm(yes) => {
                thinking(&mut state, Some(if yes { "Yes".into() } else { "Not now".into() }));
                spawn(async move {
                    agent_answer(state, call("agent", "confirm", json!({ "approve": yes })).await);
                    refresh(state).await;
                });
            }
            Action::Dismiss(id) => { spawn(async move {
                let _ = call("notify", "dismiss", json!({ "id": id })).await;
                refresh(state).await;
            }); }
            Action::Open("create") => { state.write().chat.get_or_insert_with(Vec::new); }
            Action::Open(id) => { spawn(open_page(state, id)); }
            Action::Dial(n) => { spawn(async move {
                // Dialled on the keypad, so that's where hanging up goes back to.
                let _ = call("phone", "tab", json!({ "tab": "keypad" })).await;
                if toast(state, call("phone", "dial", json!({ "number": n })).await).is_some() { phone_view(state, true, false).await }
            }); }
            Action::HangUp => { spawn(async move {
                if toast(state, call("phone", "hangup", Value::Null).await).is_some() { phone_view(state, true, false).await }
            }); }
            Action::Activate(plan) => { spawn(async move {
                if let Some(v) = toast(state, call("carrier", "activate", json!({ "plan": plan })).await) {
                    let p = toast(state, call("carrier", "plan", Value::Null).await).unwrap_or(Value::Null);
                    let mut s = state.write();
                    s.page = Some(Page::Plan { plan: PlanView::from_bus(&p) });
                    if let Some(e) = v["profile"]["error"].as_str() { s.toast = Some(format!("Service is on, but mobile data isn't set up yet: {e}")) }
                }
                refresh(state).await;
            }); }
            Action::SetupCarrier => { spawn(async move {
                if let Some(v) = toast(state, call("carrier", "setup", Value::Null).await) {
                    state.write().toast = Some(if v["restart_needed"] == true {
                        "Mobile data and VoLTE settings applied. Restart the phone to finish.".into()
                    } else { "Mobile data and VoLTE settings applied.".into() });
                }
            }); }
            Action::JoinWifi(ssid) => { spawn(async move {
                toast(state, call("wifi", "connect", json!({ "ssid": ssid })).await);
                refresh(state).await;
            }); }
        }
    };

    // App screens talk through data attributes (assets/apps.js), the same
    // as in the phone apps' web view.
    use_future(move || async move {
        let mut on_action = on_action;
        let mut glue = dioxus::document::eval(&format!("{APPS_JS}\n{DESKTOP_GLUE}"));
        while let Ok(a) = glue.recv::<Value>().await {
            match a["type"].as_str() {
                Some("app_call") => on_action(Action::Call { method: a["method"].as_str().unwrap_or("").into(), args: a["args"].clone() }),
                Some("open") => if let Some(id) = a["app"].as_str().and_then(static_id) { on_action(Action::Open(id)) },
                Some("ask") => on_action(Action::Ask(a["text"].as_str().unwrap_or("").into())),
                _ => {}
            }
        }
    });

    rsx! { Shell { state: state(), on_action } }
}
