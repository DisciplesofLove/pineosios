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
pub mod home;
pub mod spacetalk;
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
        let req = Request { service: service.into(), method: method.into(), params };
        self.sys.lock().unwrap().handle(&req)
    }

    /// Connect Joy to JoyCreate's gateway: check the address and key, save
    /// them, and restart the agent on it. An empty `key` keeps the saved one.
    pub fn joy_connect(&self, url: &str, key: &str, model: Option<&str>) -> Result<joy::JoyConfig> {
        let old = joy::JoyConfig::load();
        let url = joy::normalize(url);
        if url.is_empty() { return Err("Enter your PC's address, or tap Find my PC.".into()) }
        let key = if key.trim().is_empty() { old.key.clone() } else { key.trim().to_string() };
        let models = joy::check(&url, &key)?;
        let wanted = model.map(String::from).unwrap_or(old.model);
        let model = if models.contains(&wanted) { wanted } else { "joy-ai".into() };
        let cfg = joy::JoyConfig { url, key, model, models };
        cfg.save()?;
        self.restart_agent(&cfg);
        Ok(cfg)
    }

    /// Back to the offline assistant. The saved key is forgotten.
    pub fn joy_off(&self) {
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
