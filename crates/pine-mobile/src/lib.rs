//! PineOS as an app on Android and iOS.
//!
//! The phone's own OS keeps the kernel, radio and drivers. This library runs
//! the PineOS system service, the Joy agent and the shell inside the app:
//!
//! * hardware actions go to the app through [`pine_hal::host::Platform`]
//!   (Kotlin on Android, Swift on iOS), so the agent's tools map onto
//!   TelephonyManager/SmsManager/WifiManager or their iOS counterparts;
//! * the shell is the same Aurora UI as on the PinePhone, rendered to HTML
//!   for the app's web view (see [`ui`]);
//! * the app talks to Rust through a small C ABI ([`ffi`], used by Swift) or
//!   JNI ([`android`], feature `android`).
//!
//! The system service is the PinePhone one, shared source with the `pineos`
//! binary, so bus methods and agent tools behave identically everywhere.

#[path = "../../pineos/src/system.rs"]
#[allow(dead_code)]
mod system;

pub mod ffi;
pub mod fun;
pub mod home;
pub mod spacetalk;
pub mod speed;
pub mod made;
pub mod joy;
pub mod ui;
#[cfg(feature = "android")]
pub mod android;

use pine_core::bus::{Request, Response};
use pine_hal::host::{self, Platform};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use system::System;

pub use pine_hal::Result;

/// The platform the app gave us most recently. Android recreates its
/// activity (rotation, theme change) and hands over a fresh bridge each time,
/// while the system service lives on, so hardware calls go through here.
static CURRENT: Mutex<Option<Arc<dyn Platform>>> = Mutex::new(None);

struct Current;
impl Platform for Current {
    fn name(&self) -> &str {
        // Names are fixed per OS, so the first platform's name is the right one.
        static NAME: OnceLock<String> = OnceLock::new();
        NAME.get_or_init(|| CURRENT.lock().unwrap().as_ref().map(|p| p.name().to_string()).unwrap_or_else(|| "host".into()))
    }
    fn call(&self, method: &str, args: Value) -> Result<Value> {
        let p = CURRENT.lock().unwrap().clone().ok_or("the PineOS app isn't connected yet")?;
        p.call(method, args)
    }
}

pub struct Runtime {
    sys: Mutex<System>,
    ui: Mutex<ui::MobileShell>,
}

static RT: OnceLock<Runtime> = OnceLock::new();

/// Held while joy.json is changed and the agent restarted, so a background
/// follow (joy_follow) can't undo a Turn off, Forget or pairing made meanwhile.
static JOY_SAVE: Mutex<()> = Mutex::new(());

/// Goes up on every change made under [`joy_lock`], so a follow that started
/// before any change (even one that later changed back) never commits.
static JOY_REV: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn joy_lock() -> std::sync::MutexGuard<'static, ()> {
    let g = JOY_SAVE.lock().unwrap_or_else(|e| e.into_inner());
    JOY_REV.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    g
}

/// How many times the Joy connection was changed (pairing, Forget, Turn off, by hand, a follow).
pub fn joy_revision() -> u64 { JOY_REV.load(std::sync::atomic::Ordering::SeqCst) }

/// Start PineOS inside the app, or hand an already running one a new
/// platform bridge. `runtime_dir` is a writable app directory for the bus
/// socket and state. `platform = None` uses simulated hardware (previews).
pub fn start(platform: Option<Arc<dyn Platform>>, runtime_dir: Option<PathBuf>) -> &'static Runtime {
    if let Some(p) = platform {
        let first = CURRENT.lock().unwrap().replace(p).is_none();
        if first { host::install(Arc::new(Current)) }
    }
    RT.get_or_init(|| {
        if let Some(d) = runtime_dir {
            let _ = std::fs::create_dir_all(&d);
            std::env::set_var("PINEOS_RUNTIME", d);
        }
        joy::JoyConfig::load().apply();
        #[cfg(feature = "remote")]
        start_link();
        system::start_call_watch(|service, method, params| {
            let rt = loop { match RT.get() { Some(rt) => break rt, None => std::thread::sleep(std::time::Duration::from_millis(200)) } };
            match rt.call(service, method, params) { Response::Ok { result } => Ok(result), Response::Error { message } => Err(message) }
        });
        // Quick jobs are done on the phone itself unless the owner turned that off.
        ui::load_quick();
        // Asked out loud: Joy's answer goes to the phone's voice a sentence at a time, as it arrives.
        // Each thing Joy does in a job shows on screen as it starts.
        pine_agent::stream::set_steps(|step| {
            if let Some(p) = pine_hal::host::installed() { let _ = p.call("joy.step", serde_json::json!({ "text": step })); }
        });
        pine_agent::stream::set_speaker(|words| {
            if let Some(p) = pine_hal::host::installed() { let _ = p.call("voice.part", serde_json::json!({ "text": words })); }
        });
        // Routines (Joy acting on her own): their news reaches the screen and, on Android,
        // the notifications through joy_ui atom_alerts.
        system::start_routine_watch(|service, method, params| {
            let rt = loop { match RT.get() { Some(rt) => break rt, None => std::thread::sleep(std::time::Duration::from_millis(200)) } };
            match rt.call(service, method, params) { Response::Ok { result } => Ok(result), Response::Error { message } => Err(message) }
        });
        // Autopilot: does nothing until the owner turns it on.
        system::autopilot::start(Box::new(|service, method, params| {
            let rt = loop { match RT.get() { Some(rt) => break rt, None => std::thread::sleep(std::time::Duration::from_millis(200)) } };
            match rt.call(service, method, params) { Response::Ok { result } => Ok(result), Response::Error { message } => Err(message) }
        }), joy::write, joy::mail_send, system::autopilot_line);
        #[cfg(feature = "remote")]
        std::thread::spawn(|| loop {
            // Off home Wi-Fi, back on it, PC asleep: follow to the place that answers.
            // While Joy is answering offline, look for the PC every 20 s so "Offline AI"
            // clears soon after it is back, without waiting for the owner to ask something.
            for _ in 0..9 {
                std::thread::sleep(std::time::Duration::from_secs(10));
                if pine_agent::fallback::waiting_for_pc() { std::thread::sleep(std::time::Duration::from_secs(10)); break }
            }
            if let Some(rt) = RT.get() { rt.joy_follow(); rt.later_tick() }
        });
        Runtime { sys: Mutex::new(System::new()), ui: Mutex::new(ui::MobileShell::default()) }
    })
}

/// The phone link to JoyCreate: runs while Joy is connected (it follows the
/// saved address and key, and pauses when Joy is turned off).
#[cfg(feature = "remote")]
fn start_link() {
    let link = pine_agent::link::Link { url: String::new(), key: String::new(), device: std::env::var("JOY_DEVICE").unwrap_or_else(|_| "PineOS app".into()), hardware: "host".into() };
    link.start(std::sync::Arc::new(|service: &str, method: &str, params: Value| {
        // The runtime is set right after this; jobs wait for it.
        let rt = loop {
            match RT.get() { Some(rt) => break rt, None => std::thread::sleep(std::time::Duration::from_millis(200)) }
        };
        match rt.call(service, method, params) {
            Response::Ok { result } => Ok(result),
            Response::Error { message } => Err(message),
        }
    }));
}

pub fn runtime() -> Option<&'static Runtime> { RT.get() }

impl Runtime {
    /// One bus call, the same requests the PinePhone daemon answers.
    pub fn call(&self, service: &str, method: &str, params: Value) -> Response {
        // The phone's background check for finished ATOM jobs (screen off or locked).
        if (service, method) == ("joy_ui", "atom_alerts") {
            let notify = params["notify"].as_bool().unwrap_or(false);
            let mut ui = self.ui.lock().unwrap_or_else(|e| e.into_inner());
            let mut r = ui.atom_alerts(notify);
            // What routines did on their own, or a yes/no they need: a notification each.
            let news = ui.routine_news(self);
            if notify && !news.is_empty() {
                if let Some(list) = r["finished"].as_array_mut() {
                    for n in news {
                        let title = if n["confirm"] == true { format!("{}: Joy needs your OK", n["name"].as_str().unwrap_or("Joy")) } else { n["name"].as_str().unwrap_or("Joy").to_string() };
                        list.push(serde_json::json!({ "id": n["id"], "title": title, "text": n["text"] }));
                    }
                }
            }
            return Response::Ok { result: r };
        }
        // Joy goes first: the lock screen's one thing and the nudges due now; a nudge swiped away.
        if service == "joy_ui" && (method == "first_look" || method == "first_wave") {
            let mut ui = self.ui.lock().unwrap_or_else(|e| e.into_inner());
            let r = if method == "first_look" { ui.first_look(self) } else { ui.first_wave(self, params["kind"].as_str().unwrap_or("")) };
            return Response::Ok { result: r };
        }
        // The big Stop button while Joy works. It must not wait for the job it stops, so it takes no lock.
        if (service, method) == ("joy_ui", "stop") {
            pine_agent::stream::stop();
            return Response::Ok { result: serde_json::json!({ "stopping": true }) };
        }
        // Joy's small card on top of another app (Android, JoyOverActivity): ask, and answer Yes / Not now.
        if service == "joy_ui" && (method == "ask_over" || method == "answer_over") {
            let mut ui = self.ui.lock().unwrap_or_else(|e| e.into_inner());
            let (said, open) = if method == "ask_over" {
                ui.ask_over(self, params["text"].as_str().unwrap_or(""), params["app"].as_str(), params["aloud"].as_bool().unwrap_or(false))
            } else {
                ui.answer_over(self, params["yes"].as_bool().unwrap_or(false))
            };
            let confirm = open && ui.wants_yes();
            return Response::Ok { result: serde_json::json!({ "said": ui::one_name(said), "open": open, "confirm": confirm }) };
        }
        let req = Request { service: service.into(), method: method.into(), params };
        self.sys.lock().unwrap().handle(&req)
    }

    /// Connect Joy to JoyCreate's gateway: check the address and key, save
    /// them, and restart the agent on it. An empty `key` keeps the saved one.
    pub fn joy_connect(&self, url: &str, key: &str, model: Option<&str>) -> Result<joy::JoyConfig> {
        let old = joy::JoyConfig::load();
        let url = joy::normalize(url);
        if url.is_empty() { return Err("Enter your PC's address, or tap Find my PC.".into()) }
        let typed = key.trim().to_string();
        let key = if typed.is_empty() { old.key.clone() } else { typed.clone() };
        let models = joy::check(&url, &key)?;
        let wanted = model.map(String::from).unwrap_or(old.model.clone());
        let model = joy::pick_model(&wanted, &models);
        // Typing an address by hand picks it: pairings stay only when it is one of theirs.
        let mut places = if old.candidates().iter().any(|(u, _)| *u == url) { old.places.clone() } else { Vec::new() };
        // A key typed for one of the paired addresses replaces that place's key.
        if !typed.is_empty() {
            for p in places.iter_mut().filter(|p| p.urls.contains(&url)) { p.key = typed.clone() }
        }
        let cfg = joy::JoyConfig { url, key, model, models, places };
        let _g = joy_lock();
        cfg.save()?;
        self.restart_agent(&cfg);
        Ok(cfg)
    }

    /// Pair with JoyCreate from its "Connect your phone" QR code: reach it,
    /// keep it as a place (a PC, a cloud workspace, or both after two
    /// scans), connect Joy to it and link Messages to the same address so
    /// chats and notes sync too. Returns what to tell the owner.
    pub fn joy_pair(&self, pair: &joy::Pair) -> Result<String> {
        let place = &pair.place;
        let mut reached = None;
        let mut why = String::new();
        for u in &place.urls {
            match joy::check(u, &place.key) {
                Ok(models) => { reached = Some((u.clone(), models)); break }
                Err(e) => if why.is_empty() { why = e },
            }
        }
        let Some((url, models)) = reached else {
            return Err(if place.kind == "cloud" {
                format!("The phone couldn't reach your cloud workspace. Check the phone is online, then scan a new code. ({why})")
            } else {
                format!("The phone couldn't reach your PC. Put the phone on the same Wi-Fi as the PC, or turn on \"from anywhere\" in JoyCreate, then scan a new code. ({why})")
            });
        };
        let g = joy_lock();
        let mut cfg = joy::JoyConfig::load();
        // A key typed in by hand before pairing stays usable as a place too.
        if cfg.places.is_empty() && cfg.connected() && !cfg.key.is_empty() && !place.urls.contains(&cfg.url) {
            cfg.places.push(joy::Place { kind: "pc".into(), name: String::new(), urls: vec![cfg.url.clone()], key: cfg.key.clone() });
        }
        cfg.remember(place.clone());
        cfg.model = joy::pick_model(&cfg.model, &models);
        cfg.url = url;
        cfg.key = place.key.clone();
        cfg.models = models;
        cfg.save()?;
        self.restart_agent(&cfg);
        drop(g);
        let here = place.label();
        let mut said = match place.kind.as_str() {
            "cloud" => format!("Connected to {here}. Joy works from anywhere through it."),
            _ if place.urls.len() > 1 => format!("Connected to {here}. Joy uses it on your Wi-Fi and from anywhere."),
            _ => format!("Connected to {here} on your Wi-Fi."),
        };
        if cfg.places.len() > 1 { said.push_str(" Your PC and the cloud are both paired: Joy uses your PC when she can reach it, and the cloud when she can't.") }
        if let Some(link) = &pair.link {
            said.push(' ');
            said.push_str(&match self.call("messages", "link", serde_json::json!({ "link": link })) {
                Response::Ok { result } if result["same"] == true => "Messages already syncs with it.".to_string(),
                Response::Ok { .. } => "Messages is linking now, so your chats and notes sync with it (up to a minute).".to_string(),
                Response::Error { message } => format!("Messages didn't link: {message}"),
            });
        }
        Ok(said)
    }

    /// Joy on the best paired place that answers: the PC on home Wi-Fi,
    /// then the PC from anywhere, then the cloud. Called now and then from
    /// a background thread; switches only when the best one changed.
    pub fn joy_follow(&self) {
        let rev = joy_revision();
        let before = joy::JoyConfig::load();
        if !before.connected() { return }
        // An address typed by hand has no saved places: just see whether it answers again.
        if before.places.is_empty() {
            if pine_agent::fallback::waiting_for_pc() && joy::check(&before.url, &before.key).is_ok() { pine_agent::fallback::pc_answered() }
            return;
        }
        // Under the lock: nothing else changed since this follow began (the lock itself counts one).
        let unchanged = |cfg: &joy::JoyConfig| joy_revision() == rev + 1 && *cfg == before;
        for (url, key) in before.candidates() {
            if url == before.url && key == before.key {
                // Still on the best one that answers. Keep what its key may use up to
                // date (a Forget while it was out of reach saved an empty list).
                if let Ok(models) = joy::check(&url, &key) {
                    pine_agent::fallback::pc_answered();
                    if models != before.models {
                        let _g = joy_lock();
                        let mut cfg = joy::JoyConfig::load();
                        if !unchanged(&cfg) { return }
                        let model = joy::pick_model(&cfg.model, &models);
                        let fix = model != cfg.model;
                        cfg.model = model;
                        cfg.models = models;
                        if cfg.save().is_ok() && fix { self.restart_agent(&cfg) }
                    }
                    return;
                }
                continue;
            }
            if let Ok(models) = joy::check(&url, &key) {
                // Checked without the lock; only switch if nothing changed meanwhile
                // (Turn off, Forget, a new pairing or a by-hand connect).
                let _g = joy_lock();
                let mut cfg = joy::JoyConfig::load();
                if !unchanged(&cfg) { return }
                cfg.url = url;
                cfg.key = key;
                cfg.model = joy::pick_model(&cfg.model, &models);
                cfg.models = models;
                if cfg.save().is_ok() { self.restart_agent(&cfg) }
                return;
            }
        }
    }

    /// Do what was saved while the PC was out of reach, once it answers: Joy's requests
    /// are asked again, and jobs for the PC go to ATOM there. Called after each `joy_follow`.
    pub fn later_tick(&self) {
        use std::time::{Duration, Instant};
        // After a try that lost the PC (or its credit) again, wait longer each time, up to an hour.
        static WAIT: Mutex<(Option<Instant>, u32)> = Mutex::new((None, 0));
        // One at a time: a second look must not send the same jobs.
        static ONE: Mutex<()> = Mutex::new(());
        let Ok(_one) = ONE.try_lock() else { return };
        let get = |method: &str, params: Value| match self.call("later", method, params) { Response::Ok { result } => result, Response::Error { .. } => Value::Null };
        if get("list", Value::Null)["jobs"].as_array().is_none_or(|j| j.is_empty()) { return }
        if WAIT.lock().unwrap_or_else(|e| e.into_inner()).0.is_some_and(|t| Instant::now() < t) { return }
        let cfg = joy::JoyConfig::load();
        if !cfg.connected() || joy::check(&cfg.url, &cfg.key).is_err() { return }
        let mut lost = get("run", Value::Null)["lost"] == true;
        // Jobs for the owner's PC wait for the PC itself.
        while !lost && !joy::on_cloud() {
            let next = get("take", Value::Null);
            let Some(job) = next["job"]["text"].as_str().map(String::from) else { break };
            let said = match joy::atom_start(&job) {
                Ok(id) => {
                    self.ui.lock().unwrap_or_else(|e| e.into_inner()).pc_started(id, &job);
                    "Your PC is back, so I've started this on it. I'll tell you when it's done.".to_string()
                }
                Err(e) if joy::never_reached(&e) => { get("save", serde_json::json!({ "text": job, "pc": true })); lost = true; continue }
                Err(e) => format!("I couldn't start this on your PC. {e}"),
            };
            get("tell", serde_json::json!({ "name": format!("You asked \"{}\"", job.chars().take(60).collect::<String>()), "text": said }));
        }
        let mut w = WAIT.lock().unwrap_or_else(|e| e.into_inner());
        *w = if lost { (Some(Instant::now() + Duration::from_secs((120 << w.1.min(5)).min(3600))), w.1 + 1) } else { (None, 0) };
    }

    /// Back to the offline assistant. The saved key is forgotten.
    pub fn joy_off(&self) {
        let _g = joy_lock();
        let cfg = joy::JoyConfig::default();
        let _ = cfg.save();
        self.restart_agent(&cfg);
    }

    fn restart_agent(&self, cfg: &joy::JoyConfig) {
        cfg.apply();
        // The agent picks its backend when the system service starts.
        *self.sys.lock().unwrap() = System::new();
    }

    /// Full HTML page for the app's web view.
    pub fn ui_page(&self) -> String {
        let mut ui = self.ui.lock().unwrap();
        ui::one_name(ui::page(&ui.render(self)))
    }

    /// Ask Joy from outside the screen (Siri): `{"said": "...", "open": bool}`.
    pub fn ask_aloud(&self, text: &str) -> String {
        let (said, open) = self.ui.lock().unwrap().ask_aloud(self, text);
        serde_json::json!({ "said": ui::one_name(said), "open": open }).to_string()
    }

    /// Apply one UI action (JSON from the web view) and return the new screen.
    pub fn ui_action(&self, action: &str) -> String {
        // Data the page asks for (pdf.js, a PDF's bytes): answered as JSON, the screen stays.
        if action.contains("\"blob\"") {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(action) { if v["type"] == "blob" { return ui::blob(self, &v) } }
        }
        let mut ui = self.ui.lock().unwrap();
        match serde_json::from_str::<ui::UiAction>(action) {
            Ok(a) => ui.act(self, a),
            Err(e) => ui.toast = Some(format!("bad action: {e}")),
        }
        ui::one_name(ui.render(self))
    }

    /// Also serve the bus on `$PINEOS_RUNTIME/bus.sock`, so tools built for
    /// the PinePhone (`pineos ctl`, the desktop shell) can attach.
    #[cfg(unix)]
    pub fn serve_bus(&'static self) -> std::io::Result<()> {
        use std::io::{BufRead, BufReader, Write};
        let path = pine_core::bus_socket();
        let _ = std::fs::remove_file(&path);
        let listener = std::os::unix::net::UnixListener::bind(&path)?;
        std::thread::spawn(move || {
            for conn in listener.incoming().flatten() {
                std::thread::spawn(move || {
                    let Ok(mut w) = conn.try_clone() else { return };
                    for line in BufReader::new(conn).lines().map_while(std::result::Result::ok) {
                        let resp = match serde_json::from_str::<Request>(&line) {
                            Ok(req) => self.sys.lock().unwrap().handle(&req),
                            Err(e) => Response::err(format!("bad request: {e}")),
                        };
                        let mut out = serde_json::to_string(&resp).unwrap();
                        out.push('\n');
                        if w.write_all(out.as_bytes()).is_err() { break }
                    }
                });
            }
        });
        Ok(())
    }
}

/// A platform implemented as "JSON in, JSON out", which is what both the
/// Swift and the Kotlin side speak. The reply is `{"ok": value}` or
/// `{"error": "message"}`.
pub(crate) fn parse_reply(method: &str, reply: Option<String>) -> Result<Value> {
    let reply = reply.ok_or_else(|| format!("{method}: no answer from the app"))?;
    let v: Value = serde_json::from_str(&reply).map_err(|e| format!("{method}: bad answer from the app ({e})"))?;
    if let Some(e) = v.get("error").and_then(Value::as_str) { return Err(e.to_string()) }
    Ok(v.get("ok").cloned().unwrap_or(Value::Null))
}
