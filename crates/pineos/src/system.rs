//! The system service: owns the hardware, notifications and the agent, and
//! routes bus requests. Bus methods and agent tools share names
//! (`sms.send` == service "sms", method "send"), so anything the agent can
//! do, an app can do too, and vice versa.
use pine_agent::{Agent, LocalBackend, ToolCall, ToolHost};
use pine_core::bus::{Request, Response};
use pine_core::notify::{NotificationCenter, Urgency};
use pine_hal::Hal;
use serde_json::{json, Value};

#[path = "activity.rs"]
mod activity;
#[path = "hands.rs"]
pub mod hands;
#[path = "memory.rs"]
pub mod memory;

use pine_apps::routines::{Routines, Run};

pub struct Devices {
    pub hal: Hal, notes: NotificationCenter, carrier: joy_wireless::Carrier, apps: pine_apps::Apps, watch: CallWatch, settings: PhoneSettings, last_place: Option<Value>,
    /// Joy in other apps: the apps she may read and tap in (Stage 3).
    hands: hands::Hands,
    /// What Joy remembers about the owner (Stage 4).
    memory: memory::Memory,
    /// What Joy does on her own: routines and taught skills (Stages 4 and 5).
    routines: Routines,
}

/// The owner's choices for calls and location (kept in `phone-settings.json`).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct PhoneSettings {
    /// Record calls (both sides) so JoyCreate can transcribe them into the CRM.
    #[serde(default = "yes")] pub record_calls: bool,
    /// Share where the phone is with JoyCreate.
    #[serde(default = "yes")] pub share_location: bool,
}
fn yes() -> bool { true }
impl Default for PhoneSettings { fn default() -> Self { PhoneSettings { record_calls: true, share_location: true } } }

/// Calls the watcher is following, by the modem's call index.
#[derive(Default)]
struct CallWatch { calls: std::collections::HashMap<u32, Followed>, recorder: Option<(pine_hal::recorder::Recorder, Followed)>, os_log_at: i64 }

#[derive(Clone, Debug)]
struct Followed { log_id: String, incoming: bool, answered_ms: i64, number: String, name: String }

pub struct System {
    devices: Devices, agent: Agent, activity: activity::Activity,
    /// What routines did or need, for the phone screen and notifications (`routines.news`).
    news: Vec<Value>,
    /// Routines that came due while Joy was waiting on the owner's yes or no.
    queued: Vec<Run>,
    /// When the phone last looked where it is for arrive/leave routines (ms).
    placed_at: i64,
}

/// Runs Joy's tool calls on the phone and notes each one in "What Joy did".
struct Recorder<'a> { dev: &'a mut Devices, log: &'a mut activity::Activity, changed: bool }

impl ToolHost for Recorder<'_> {
    fn describe(&self, c: &ToolCall) -> Option<String> { self.dev.describe(c) }
    fn needs_ok(&self, c: &ToolCall) -> bool { self.dev.needs_ok(c) }
    fn execute(&mut self, c: &ToolCall) -> Result<Value, String> {
        let r = self.dev.execute(c);
        if self.log.note(c, &r) { self.changed = true }
        r
    }
}

impl std::ops::Deref for System {
    type Target = Devices;
    fn deref(&self) -> &Devices { &self.devices }
}

fn pick_backend() -> Box<dyn pine_agent::AiBackend> {
    #[cfg(feature = "remote")]
    // The PC first; the phone's offline helper when the PC can't be reached.
    if let Some(b) = pine_agent::RemoteBackend::from_env() { return Box::new(pine_agent::Fallback::new(b)) }
    Box::new(LocalBackend)
}

impl System {
    pub fn new() -> Self {
        let hal = if std::env::var("PINEOS_HAL").as_deref() == Ok("sim") { Hal::sim() } else { Hal::detect() };
        let apps = pine_apps::Apps::from_env();
        let settings = pine_apps::store::load(apps.data_dir(), "phone-settings");
        let activity = pine_apps::store::load(apps.data_dir(), "joy-activity");
        let hands = pine_apps::store::load(apps.data_dir(), "joy-hands");
        let memory = pine_apps::store::load(apps.data_dir(), "joy-memory");
        let routines = pine_apps::store::load(apps.data_dir(), "joy-routines");
        // A signed IPLD receipt for every AI call from here on (see pine-receipts).
        if let Err(e) = pine_receipts::install(apps.data_dir()) { eprintln!("pineos: no inference receipts: {e:#}") }
        // Model weights on the phone checked by hash on download and before every load (as JoyCreate).
        if let Err(e) = pine_receipts::weights::install(apps.data_dir()) { eprintln!("pineos: no model hash checks: {e:#}") }
        System {
            devices: Devices { hal, notes: NotificationCenter::default(), carrier: joy_wireless::Carrier::from_env(), apps, watch: CallWatch::default(), settings, last_place: None, hands, memory, routines },
            agent: Agent::new(pick_backend()), activity, news: Vec::new(), queued: Vec::new(), placed_at: 0,
        }
    }

    /// Ask Joy, with what she remembers that bears on it.
    fn ask(&mut self, text: &str) -> Result<pine_agent::Outcome, String> {
        let known = self.devices.memory.relevant(text);
        let mut host = Recorder { dev: &mut self.devices, log: &mut self.activity, changed: false };
        let out = self.agent.ask_knowing(text, &known, &mut host);
        if host.changed { let _ = pine_apps::store::save(self.devices.apps.data_dir(), "joy-activity", &self.activity); }
        out
    }

    /// Do what routines came due, unless Joy is waiting on the owner's yes or no
    /// (then they wait). Each outcome goes to the news and the notifications.
    fn run_routines(&mut self, runs: Vec<Run>) {
        self.queued.extend(runs);
        if self.queued.is_empty() { return }
        let _ = pine_apps::store::save(self.devices.apps.data_dir(), "joy-routines", &self.devices.routines);
        while !self.agent.waiting() && !self.queued.is_empty() {
            let run = self.queued.remove(0);
            let (text, confirm) = match self.ask(&run.what) {
                Ok(pine_agent::Outcome::Reply { text, .. }) => (text, false),
                Ok(pine_agent::Outcome::NeedsConfirmation { prompt, .. }) => (prompt, true),
                Err(e) => (format!("I couldn't do \"{}\": {e}", run.name), false),
            };
            let title = if confirm { format!("{}: Joy needs your OK", run.name) } else { run.name.clone() };
            self.devices.notes.post("Joy", &title, &text, if confirm { Urgency::Critical } else { Urgency::Normal });
            self.news.push(json!({ "id": format!("routine:{}:{}", run.id, pine_apps::store::now_ms()), "name": run.name, "text": text, "confirm": confirm }));
        }
        self.news.truncate(20);
    }

    /// The routine watch (every 20 s or so): time routines, and arrive/leave
    /// routines (the phone looks where it is at most every 4 minutes, and
    /// only when such a routine and its place on the map exist).
    fn routines_tick(&mut self) -> Value {
        let now = pine_apps::store::now_ms();
        let mut runs = self.devices.routines.due(now);
        let places = self.devices.routines.places();
        let spots: Vec<(String, (f64, f64))> = places.iter().filter_map(|p| Some((p.clone(), self.devices.memory.spot(p)?))).collect();
        if !spots.is_empty() && now - self.placed_at > 4 * 60_000 {
            self.placed_at = now;
            if let Ok(l) = self.devices.execute(&ToolCall { name: "location.get".into(), args: json!({}) }) {
                if let (Some(lat), Some(lon)) = (l["lat"].as_f64(), l["lon"].as_f64()) {
                    for (place, spot) in &spots {
                        let m = pine_apps::routines::distance_m((lat, lon), *spot);
                        runs.extend(self.devices.routines.moved(place, m, now));
                    }
                    let _ = pine_apps::store::save(self.devices.apps.data_dir(), "joy-routines", &self.devices.routines);
                }
            }
        }
        let n = runs.len();
        self.run_routines(runs);
        json!({ "ran": n, "waiting": self.queued.len() })
    }

    pub fn agent_backend(&self) -> &str { self.agent.backend_name() }

    pub fn handle(&mut self, req: &Request) -> Response {
        // Alarms, timers and calendar reminders ring here; the shells ask
        // the bus something every few seconds, so this runs often enough.
        for a in self.devices.apps.due() {
            let urgency = if a.app == "Clock" { Urgency::Critical } else { Urgency::Normal };
            self.devices.notes.post(&a.app, &a.title, &a.body, urgency);
        }
        // New Joy chat messages (they arrive over the p2p network at any time).
        if let Ok(m) = pine_chat::get(self.devices.apps.data_dir()) {
            let now = pine_apps::store::now_ms();
            let mut runs = Vec::new();
            for (who, text) in m.take_new() {
                self.devices.notes.post("Messages", &who, &text, Urgency::Normal);
                runs.extend(self.devices.routines.heard(&who, &text, now));
            }
            if !runs.is_empty() { self.run_routines(runs) }
        }
        let r = if req.service == "system" && req.method == "info" {
            Ok(json!({ "hardware": self.devices.hal.backend, "ai": self.agent.backend_name(), "carrier": self.devices.carrier.backend(), "carrier_open": self.devices.carrier.is_open() }))
        } else if req.service == "agent" {
            let out = match req.method.as_str() {
                "ask" => match req.params["text"].as_str() {
                    // Words the owner taught Joy ("heading home") do the whole job they stand for.
                    Some(t) => match self.devices.routines.said(t, pine_apps::store::now_ms()) {
                        Some(run) => {
                            let _ = pine_apps::store::save(self.devices.apps.data_dir(), "joy-routines", &self.devices.routines);
                            self.ask(&run.what)
                        }
                        None => self.ask(t),
                    },
                    None => Err("missing 'text'".into()),
                },
                "confirm" => {
                    let mut host = Recorder { dev: &mut self.devices, log: &mut self.activity, changed: false };
                    let out = self.agent.confirm(req.params["approve"] == true, &mut host);
                    if host.changed { let _ = pine_apps::store::save(self.devices.apps.data_dir(), "joy-activity", &self.activity); }
                    out
                }
                m => Err(format!("unknown agent method '{m}'")),
            };
            // Routines that waited for this yes or no go now.
            if req.method == "confirm" && !self.queued.is_empty() { self.run_routines(Vec::new()) }
            out.map(|o| serde_json::to_value(o).unwrap())
        } else if req.service == "routines" && matches!(req.method.as_str(), "tick" | "news" | "heard") {
            match req.method.as_str() {
                "tick" => Ok(self.routines_tick()),
                // A text or message from someone, seen by the phone (Android notifications).
                "heard" => {
                    let runs = self.devices.routines.heard(req.params["from"].as_str().unwrap_or(""), req.params["text"].as_str().unwrap_or(""), pine_apps::store::now_ms());
                    let n = runs.len();
                    self.run_routines(runs);
                    Ok(json!({ "ran": n }))
                }
                _ => Ok(json!(std::mem::take(&mut self.news))),
            }
        } else if req.service == "models" {
            // Model weights checked by hash: pin (after a download), check (before a load), forget, status.
            pine_receipts::weights::handle(&req.method, &req.params)
        } else if req.service == "receipts" {
            // A receipt for every AI call: status, list, get (with its Bitcoin proof), record (native calls).
            pine_receipts::handle(&req.method, &req.params)
        } else if req.service == "activity" {
            // "What Joy did": list, and Undo where it can be taken back.
            match req.method.as_str() {
                "list" => Ok(self.activity.list(req.params["limit"].as_u64().unwrap_or(30) as usize)),
                "undo" => (|| {
                    let id = req.params["id"].as_u64().ok_or("missing 'id'")?;
                    let call = self.activity.take_undo(id)?;
                    let r = self.devices.execute(&call);
                    if r.is_err() { self.activity.put_back(id) }
                    let _ = pine_apps::store::save(self.devices.apps.data_dir(), "joy-activity", &self.activity);
                    r.map(|_| json!({ "undone": true }))
                })(),
                m => Err(format!("unknown activity method '{m}'")),
            }
        } else {
            let call = ToolCall { name: format!("{}.{}", req.service, req.method), args: req.params.clone() };
            let r = self.devices.execute(&call);
            if r.is_ok() && call.name == "messages.send" {
                self.devices.joy_reads_note(&call.args);
            }
            r
        };
        match r { Ok(v) => Response::ok(v), Err(e) => Response::err(e) }
    }
}

impl Devices {
    /// A note in Note to self that asks for something Joy can do on the
    /// phone ("add milk to my grocery list", "remind me at 5 to call Sam")
    /// gets done, and Joy answers under it. Plain notes are left alone.
    /// Calls, texts and anything else that needs an OK are not done from
    /// a note; Joy says to ask it directly.
    pub fn joy_reads_note(&mut self, a: &Value) {
        let (Some(id), Some(text)) = (a["id"].as_str(), a["body"].as_str()) else { return };
        let Ok(m) = pine_chat::get(self.apps.data_dir()) else { return };
        if !m.is_note_to_self(id) {
            return;
        }
        let Some(pine_agent::Step::Call(call)) = pine_agent::apps::parse(text.trim(), &text.trim().to_lowercase()) else { return };
        let Some(spec) = pine_agent::tools::catalog().into_iter().find(|s| s.name == call.name) else { return };
        let reply = if spec.sensitive || ["phone.", "sms.", "messages."].iter().any(|p| call.name.starts_with(p)) {
            "That needs your OK first, so ask me in Joy to do it.".to_string()
        } else {
            match self.execute(&call) {
                Ok(r) => {
                    let done = pine_agent::apps::summarize(&call.name, &r).unwrap_or_else(|| "Done.".into());
                    // A list shows what's on it now, so it reads the same on the PC.
                    match r["body"].as_str().filter(|_| call.name == "notes.append") {
                        Some(body) => format!("{done}\n{body}"),
                        None => done,
                    }
                }
                Err(e) => format!("I couldn't do that: {e}"),
            }
        };
        let _ = m.joy_note(id, &reply);
    }
}

fn arg<'a>(a: &'a Value, k: &str) -> Result<&'a str, String> {
    a.get(k).and_then(Value::as_str).ok_or_else(|| format!("missing '{k}'"))
}

impl ToolHost for Devices {
    /// A tap inside another app on something that sends, pays, buys, deletes,
    /// calls or shares (or an icon with no words) waits for the owner's OK.
    fn needs_ok(&self, c: &ToolCall) -> bool {
        c.name == "screen.tap" && hands::risky(&self.hands.label(&c.args))
    }

    fn describe(&self, c: &ToolCall) -> Option<String> {
        let a = &c.args;
        if c.name == "screen.tap" {
            let app = self.hands.last.as_ref().and_then(|s| s["app"].as_str()).unwrap_or("the app");
            let label = self.hands.label(a);
            return Some(if label.trim().is_empty() { format!("tap a button with no words on it in {app}") } else { format!("tap \"{}\" in {app}", label.chars().take(60).collect::<String>()) });
        }
        let (key, verb) = match c.name.as_str() { "phone.dial" => ("number", "call"), "sms.send" => ("to", "text"), _ => return None };
        let (name, number) = self.apps.resolve_number(a.get(key)?.as_str()?)?;
        Some(match verb {
            "call" => format!("call {name} ({number})"),
            _ => format!("text {name} ({number}) \"{}\"", a.get("body").and_then(Value::as_str).unwrap_or("")),
        })
    }

    fn execute(&mut self, c: &ToolCall) -> Result<Value, String> {
        let a = &c.args;
        let h = &mut self.hal;
        // "call Mom" / "text Sam": names go through Contacts.
        let who = |k: &str| -> Result<String, String> {
            let w = arg(a, k)?;
            Ok(self.apps.resolve_number(w).map(|(_, n)| n).unwrap_or_else(|| w.to_string()))
        };
        Ok(match c.name.as_str() {
            "phone.dial" => {
                let n = who("number")?;
                h.modem.dial(&n)?;
                let name = self.apps.resolve_number(arg(a, "number")?).map(|(name, _)| name).unwrap_or_default();
                // On Android/iOS the OS call log has it (see watch_calls).
                if h.backend != "host" {
                    self.apps.with_log(|l| l.push(pine_apps::log::Entry { kind: "call".into(), direction: "out".into(), number: n.clone(), name, live: true, ..Default::default() }));
                }
                json!({ "state": h.modem.call_state(), "number": n })
            }
            "phone.hangup" => { h.modem.hang_up()?; self.apps.with_log(|l| l.call_ended()); json!({ "state": h.modem.call_state() }) }
            "phone.state" => json!({ "state": h.modem.call_state() }),
            "phone.calls" => serde_json::to_value(h.modem.calls()?).unwrap(),
            "phone.answer" => { h.modem.answer()?; json!({ "state": h.modem.call_state() }) }
            "phone.ring" => { h.modem.ring_in(arg(a, "number")?)?; json!({ "ringing": arg(a, "number")? }) }
            "phone.watch" => self.watch_calls()?,
            "phone.settings" => {
                if let Some(on) = a.get("record_calls").and_then(Value::as_bool) { self.settings.record_calls = on }
                if let Some(on) = a.get("share_location").and_then(Value::as_bool) { self.settings.share_location = on }
                pine_apps::store::save(self.apps.data_dir(), "phone-settings", &self.settings)?;
                serde_json::to_value(&self.settings).unwrap()
            }
            "recordings.list" => json!(recordings::pending(&recordings::dir(self.apps.data_dir()))),
            "recordings.get" => recordings::get(&recordings::dir(self.apps.data_dir()), arg(a, "id")?, arg(a, "track")?)?,
            "recordings.sent" => recordings::sent(&recordings::dir(self.apps.data_dir()), arg(a, "id")?)?,
            "location.get" => {
                if !self.settings.share_location && a.get("for").and_then(Value::as_str) == Some("pc") {
                    return Err("The owner turned off sharing this phone's location.".into());
                }
                let l = h.modem.location()?;
                let mut v = serde_json::to_value(&l).unwrap();
                v["at"] = json!(pine_apps::store::now_ms());
                self.last_place = Some(v.clone());
                v
            }
            "location.last" => self.last_place.clone().ok_or("The phone hasn't found where it is yet.")?,
            // The owner said go to Joy's plan (the agent asked first: the tool is sensitive).
            "plan.show" => json!({ "approved": true, "steps": pine_agent::tools::plan_steps(a), "note": "The owner said go. Do the steps now, in order. Anything that sends, calls, pays or deletes still asks the owner by itself." }),
            // What Joy remembers (memory.rs). "here" saves where the phone is as a place.
            "memory.here" => {
                let l = h.modem.location()?;
                let r = self.memory.place_here(arg(a, "name")?, l.lat, l.lon)?;
                pine_apps::store::save(self.apps.data_dir(), "joy-memory", &self.memory)?;
                r
            }
            n if n.starts_with("memory.") => {
                let (r, changed) = self.memory.handle(&n["memory.".len()..], a)?;
                if changed { pine_apps::store::save(self.apps.data_dir(), "joy-memory", &self.memory)? }
                r
            }
            // Routines and taught skills (pine-apps routines.rs). Running them is System's.
            n if n.starts_with("routines.") => {
                let now = pine_apps::store::now_ms();
                let s = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or("");
                let id = a.get("id").and_then(Value::as_u64);
                let r = match &n["routines.".len()..] {
                    "add" => {
                        let r = self.routines.add(s("when"), s("do"), s("name"), now)?;
                        // A place routine needs the place on the map.
                        let mut r = r;
                        if let Some(p) = self.routines.places().into_iter().find(|p| self.memory.spot(p).is_none()) {
                            r["note"] = json!(format!("I don't know where {p} is on the map yet. Next time you're there, say \"remember this place as {p}\"."));
                        }
                        r
                    }
                    "list" | "view" => self.routines.list(),
                    "remove" | "delete" => self.routines.remove(id, s("name"))?,
                    "pause" => self.routines.pause(id, s("name"), a.get("on").and_then(Value::as_bool).unwrap_or(false), now)?,
                    m => return Err(format!("unknown routines method '{m}'")),
                };
                if !n.ends_with(".list") && !n.ends_with(".view") { pine_apps::store::save(self.apps.data_dir(), "joy-routines", &self.routines)? }
                r
            }
            // Joy in other apps (hands.rs; the phone side is JoyHands.kt on Android).
            "hands.list" => {
                let st = pine_hal::host::installed().map(|p| p.call("hands.status", json!({}))).transpose().ok().flatten();
                json!({ "apps": self.hands.apps, "switch_on": st.as_ref().map(|s| s["enabled"] == true), "works_here": st.is_some() })
            }
            "hands.setup" => {
                let p = pine_hal::host::installed().filter(|p| p.name() == "android").ok_or("Joy in other apps works on Android phones.")?;
                p.call("hands.settings", json!({}))?;
                json!({ "opened": true, "say": "Turn on \"PineOS: Joy in other apps\" on that screen, then come back." })
            }
            "hands.allow" => {
                let p = pine_hal::host::installed().filter(|p| p.name() == "android").ok_or("Joy in other apps works on Android phones. iPhone doesn't let one app use another.")?;
                let app = hands::Hands::pick(&p.call("apps.list", json!({}))?, arg(a, "app")?)?;
                let r = self.hands.allow(app)?;
                pine_apps::store::save(self.apps.data_dir(), "joy-hands", &self.hands)?;
                r
            }
            "hands.forbid" => {
                let r = self.hands.forbid(arg(a, "app")?)?;
                pine_apps::store::save(self.apps.data_dir(), "joy-hands", &self.hands)?;
                r
            }
            n if n.starts_with("screen.") => {
                let p = pine_hal::host::installed().filter(|p| p.name() == "android")
                    .ok_or("Joy can't use other apps on this phone yet: it works on Android (Settings > Accessibility > PineOS).")?;
                if self.hands.apps.is_empty() && n == "screen.read" {
                    return Err("The owner hasn't let Joy use any apps yet. Ask with hands.allow for the app this job needs.".into());
                }
                let mut args = if a.is_object() { a.clone() } else { json!({}) };
                args["allow"] = self.hands.packages();
                let r = p.call(n, args)?;
                if n == "screen.read" { self.hands.after_read(r)? } else { r }
            }
            "sms.send" => {
                let to = who("to")?;
                let body = arg(a, "body")?.to_string();
                h.modem.send_sms(&to, &body)?;
                let name = self.apps.resolve_number(arg(a, "to")?).map(|(name, _)| name).unwrap_or_default();
                self.apps.with_log(|l| l.push(pine_apps::log::Entry { kind: "sms".into(), direction: "out".into(), number: to.clone(), name, body, ..Default::default() }));
                json!({ "sent": true, "to": to })
            }
            "sms.inbox" => {
                let inbox = h.modem.inbox()?;
                // Kept in the call and text log too, so texts reach JoyCreate.
                self.apps.with_log(|l| for m in &inbox { l.received_sms(&m.from, &m.body, ""); });
                serde_json::to_value(inbox).unwrap()
            }
            "wifi.scan" => serde_json::to_value(h.wifi.scan()?).unwrap(),
            "wifi.connect" => {
                h.wifi.connect(arg(a, "ssid")?, a.get("psk").and_then(Value::as_str))?;
                json!({ "connected": h.wifi.current() })
            }
            "wifi.current" => json!({ "connected": h.wifi.current() }),
            "power.battery" => serde_json::to_value(h.power.battery()?).unwrap(),
            "notify.post" => {
                let id = self.notes.post(
                    a.get("app").and_then(Value::as_str).unwrap_or("Joy"),
                    arg(a, "title")?,
                    a.get("body").and_then(Value::as_str).unwrap_or(""),
                    Urgency::Normal,
                );
                json!({ "id": id })
            }
            n if n.starts_with("carrier.") => {
                let r = self.carrier.handle(&n["carrier.".len()..], a, &mut *h.modem)?;
                if n == "carrier.activate" {
                    let num = r["line"]["number"].as_str().unwrap_or("");
                    self.notes.post(joy_wireless::BRAND, "Welcome to Joy Wireless", &format!("Your number is {num}."), Urgency::Normal);
                }
                r
            }
            n if n.starts_with("messages.") => {
                let m = pine_chat::get(self.apps.data_dir())?;
                let method = &n["messages.".len()..];
                if method == "view" {
                    // Texts that came in since last time join the list (kept once).
                    if let Ok(inbox) = h.modem.inbox() {
                        if !inbox.is_empty() { self.apps.with_log(|l| for x in &inbox { l.received_sms(&x.from, &x.body, ""); }); }
                    }
                }
                let mut r = m.handle(method, a, &self.apps.log().items)?;
                // A reply in a text thread goes out through the modem.
                if let Some(to) = r["sms"]["to"].as_str().map(String::from) {
                    let body = r["sms"]["body"].as_str().unwrap_or("").to_string();
                    h.modem.send_sms(&to, &body)?;
                    let name = self.apps.name_for(&to);
                    self.apps.with_log(|l| l.push(pine_apps::log::Entry { kind: "sms".into(), direction: "out".into(), number: to.clone(), name, body, ..Default::default() }));
                    r = json!({ "sent": true, "to": to });
                }
                r
            }
            n if pine_apps::handles(n.split('.').next().unwrap_or("")) => {
                let (svc, method) = n.split_once('.').unwrap_or((n, ""));
                let mut r = self.apps.handle(svc, method, a)?;
                if let Some(url) = r["launch"].as_str().map(String::from) {
                    r["opened"] = json!(open_browser(&url, r["package"].as_str(), h.backend)?);
                }
                if n == "apps.today" { r["battery"] = h.power.battery().ok().map(|b| json!(b)).unwrap_or(Value::Null) }
                r
            }
            // The phone app starts the job on the PC once Joy has answered (pine-mobile ui.rs agent()).
            "pc.do" => json!({ "handed_to_pc": arg(a, "job")?, "note": "The PC has the job and will report back. Tell the owner briefly that you're doing it on their PC." }),
            "pc.look" => pc_look(arg(a, "action")?, a.get("args").cloned().unwrap_or(json!({})))?,
            "notify.list" => serde_json::to_value(self.notes.list()).unwrap(),
            "notify.dismiss" => json!({ "dismissed": self.notes.dismiss(a["id"].as_u64().ok_or("missing 'id'")?) }),
            other => return Err(format!("unknown method '{other}'")),
        })
    }
}

impl Devices {
    /// Looks at the modem's calls and keeps the call log right: calls that
    /// come in (with a "Call from" notification), calls missed, how long each
    /// lasted, and (when the owner allows) a recording of each answered call.
    /// The watcher thread runs this every two seconds.
    fn watch_calls(&mut self) -> Result<Value, String> {
        use pine_apps::log::Entry;
        let now = pine_apps::store::now_ms();
        if self.hal.backend == "host" { return self.import_os_calls(now) }
        let calls = self.hal.modem.calls()?;
        let mut events = Vec::new();
        for c in &calls {
            if !self.watch.calls.contains_key(&c.index) {
                let name = self.apps.name_for(&c.number);
                let who = if name.is_empty() { if c.number.is_empty() { "Unknown".to_string() } else { c.number.clone() } } else { name.clone() };
                let log_id = if c.incoming {
                    self.notes.post("Phone", &format!("Call from {who}"), if name.is_empty() { "" } else { &c.number }, Urgency::Critical);
                    events.push(json!({ "event": "incoming", "number": c.number, "name": name }));
                    self.apps.with_log(|l| l.push(Entry { kind: "call".into(), direction: "in".into(), number: c.number.clone(), name: name.clone(), live: true, ..Default::default() }))
                } else {
                    // Dialled here (phone.dial logged it already) or from another dialler.
                    match self.apps.log.recent_out(&c.number) {
                        Some(id) => id,
                        None => self.apps.with_log(|l| l.push(Entry { kind: "call".into(), direction: "out".into(), number: c.number.clone(), name: name.clone(), live: true, ..Default::default() })),
                    }
                };
                self.watch.calls.insert(c.index, Followed { log_id, incoming: c.incoming, answered_ms: 0, number: c.number.clone(), name });
            }
            let f = self.watch.calls.get_mut(&c.index).unwrap();
            if c.state == "active" && f.answered_ms == 0 {
                f.answered_ms = now;
                let f = f.clone();
                events.push(json!({ "event": "answered", "number": f.number }));
                if self.settings.record_calls && self.watch.recorder.is_none() {
                    let dir = recordings::dir(self.apps.data_dir());
                    match pine_hal::recorder::Recorder::start(&dir, &f.log_id, self.hal.backend) {
                        Ok(r) => {
                            self.notes.post("Phone", "This call is being recorded", "For the transcript in JoyCreate. Turn it off in Phone settings.", Urgency::Low);
                            self.watch.recorder = Some((r, f));
                        }
                        Err(e) => eprintln!("pineos: can't record this call: {e}"),
                    }
                }
            }
        }
        let gone: Vec<u32> = self.watch.calls.keys().copied().filter(|i| !calls.iter().any(|c| c.index == *i)).collect();
        for i in gone {
            let f = self.watch.calls.remove(&i).unwrap();
            if f.incoming && f.answered_ms == 0 {
                self.apps.with_log(|l| l.update(&f.log_id, |e| { e.direction = "missed".into(); e.secs = 0; e.live = false }));
                let who = if f.name.is_empty() { if f.number.is_empty() { "Unknown".to_string() } else { f.number.clone() } } else { f.name.clone() };
                self.notes.post("Phone", &format!("Missed call from {who}"), "", Urgency::Normal);
                events.push(json!({ "event": "missed", "number": f.number }));
            } else {
                let secs = if f.answered_ms > 0 { ((now - f.answered_ms).max(0) / 1000) as u64 } else { 0 };
                self.apps.with_log(|l| l.update(&f.log_id, |e| { e.secs = if f.answered_ms > 0 { secs.max(1) } else { 0 }; e.live = false }));
                events.push(json!({ "event": "ended", "number": f.number, "secs": secs }));
            }
        }
        if self.watch.calls.is_empty() && calls.is_empty() && self.apps.log.items.iter().any(|e| e.live) {
            // Nothing is up: no call stays "going on" (after a restart, say).
            self.apps.with_log(|l| l.items.iter_mut().for_each(|e| e.live = false));
        }
        if self.watch.calls.is_empty() {
            if let Some((r, f)) = self.watch.recorder.take() {
                let tracks = r.stop();
                let secs = ((now - f.answered_ms).max(0) / 1000) as u64;
                let at = self.apps.log.items.iter().find(|e| e.id == f.log_id).map(|e| e.at).unwrap_or(now);
                if let Err(e) = recordings::finish(&recordings::dir(self.apps.data_dir()), &f.log_id, &f.number, &f.name, if f.incoming { "in" } else { "out" }, at, secs, &tracks) {
                    eprintln!("pineos: couldn't keep the call recording: {e}");
                }
                events.push(json!({ "event": "recorded", "call": f.log_id, "tracks": tracks.len() }));
            }
        }
        Ok(json!({ "calls": calls, "events": events, "recording": self.watch.recorder.is_some() }))
    }
}

impl Devices {
    /// On Android/iOS the OS keeps the call log (with who called, missed
    /// calls and lengths): its new calls are copied in every 30 seconds.
    fn import_os_calls(&mut self, now: i64) -> Result<Value, String> {
        if now - self.watch.os_log_at < 30_000 { return Ok(json!({ "events": [] })) }
        self.watch.os_log_at = now;
        let p = pine_hal::host::installed().ok_or("No phone app here.")?;
        let since = self.apps.log.items.iter().filter(|e| e.id.starts_with("android-")).map(|e| e.at).max().unwrap_or(now - 7 * 24 * 3600_000);
        let list = p.call("calllog.recent", json!({ "since": since }))?;
        let mut events = Vec::new();
        for c in list.as_array().cloned().unwrap_or_default() {
            let s = |k: &str| c[k].as_str().unwrap_or("").to_string();
            let number = s("number");
            let name = if s("name").is_empty() { self.apps.name_for(&number) } else { s("name") };
            let e = pine_apps::log::Entry { id: s("id"), kind: "call".into(), direction: s("direction"), number: number.clone(), name: name.clone(), at: c["at"].as_i64().unwrap_or(0), secs: c["secs"].as_u64().unwrap_or(0), ..Default::default() };
            if e.id.is_empty() || self.apps.log.items.iter().any(|x| x.id == e.id) { continue }
            if e.direction == "missed" && now - e.at < 10 * 60_000 {
                self.notes.post("Phone", &format!("Missed call from {}", if name.is_empty() { &number } else { &name }), "", Urgency::Normal);
            }
            events.push(json!({ "event": e.direction, "number": number }));
            self.apps.with_log(|l| l.push(e));
        }
        Ok(json!({ "events": events }))
    }
}

/// Call recordings waiting to go to JoyCreate: `<data>/recordings/<call>.json`
/// next to `<call>-you.wav` and `<call>-them.wav`. Once the PC has them the
/// sound files go and the note becomes `<call>.sent.json`.
pub mod recordings {
    use serde_json::{json, Value};
    use std::path::{Path, PathBuf};

    pub fn dir(data: &Path) -> PathBuf { data.join("recordings") }

    fn safe(id: &str) -> Result<&str, String> {
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') { return Err("bad recording id".into()) }
        Ok(id)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn finish(dir: &Path, call: &str, number: &str, name: &str, direction: &str, at: i64, secs: u64, tracks: &[(String, PathBuf)]) -> Result<(), String> {
        if tracks.is_empty() { return Ok(()) }
        let meta = json!({ "id": call, "call": call, "number": number, "name": name, "direction": direction, "at": at, "secs": secs,
            "tracks": tracks.iter().map(|(t, p)| json!({ "track": t, "file": p.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default() })).collect::<Vec<_>>() });
        std::fs::write(dir.join(format!("{}.json", safe(call)?)), meta.to_string()).map_err(|e| e.to_string())
    }

    /// Recordings the PC doesn't have yet, oldest first.
    pub fn pending(dir: &Path) -> Vec<Value> {
        let mut out: Vec<Value> = std::fs::read_dir(dir).into_iter().flatten().flatten()
            .filter(|e| { let n = e.file_name().to_string_lossy().to_string(); n.ends_with(".json") && !n.ends_with(".sent.json") })
            .filter_map(|e| std::fs::read(e.path()).ok().and_then(|b| serde_json::from_slice(&b).ok())).collect();
        out.sort_by_key(|v: &Value| v["at"].as_i64().unwrap_or(0));
        out
    }

    /// One track as base64.
    pub fn get(dir: &Path, id: &str, track: &str) -> Result<Value, String> {
        let p = dir.join(format!("{}-{}.wav", safe(id)?, safe(track)?));
        let b = std::fs::read(&p).map_err(|_| format!("No {track} track for call {id}."))?;
        Ok(json!({ "id": id, "track": track, "bytes": b.len(), "data": pine_apps::b64::encode(&b) }))
    }

    pub fn sent(dir: &Path, id: &str) -> Result<Value, String> {
        let id = safe(id)?;
        let meta = dir.join(format!("{id}.json"));
        if !meta.exists() { return Err(format!("No recording {id} waiting.")) }
        for t in ["you", "them"] { let _ = std::fs::remove_file(dir.join(format!("{id}-{t}.wav"))); }
        std::fs::rename(&meta, dir.join(format!("{id}.sent.json"))).map_err(|e| e.to_string())?;
        Ok(json!({ "sent": id }))
    }
}

/// Runs `phone.watch` every two seconds, for the life of the process, so
/// calls that come in, are missed or end are logged even with no screen open.
pub fn start_call_watch(bus: impl Fn(&str, &str, Value) -> Result<Value, String> + Send + 'static) {
    let _ = std::thread::Builder::new().name("call-watch".into()).spawn(move || {
        let mut quiet = 0u32;
        loop {
            // A phone with no call support answers an error: look less often.
            let wait = if bus("phone", "watch", Value::Null).is_err() { quiet = (quiet + 1).min(15); 2 * quiet as u64 } else { quiet = 0; 2 };
            std::thread::sleep(std::time::Duration::from_secs(wait.max(2)));
        }
    });
}

/// Runs `routines.tick` every 20 seconds for the life of the process: routines
/// at their time, and arriving at or leaving a place.
pub fn start_routine_watch(bus: impl Fn(&str, &str, Value) -> Result<Value, String> + Send + 'static) {
    let _ = std::thread::Builder::new().name("routine-watch".into()).spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(20));
        let _ = bus("routines", "tick", Value::Null);
    });
}

/// One of JoyCreate's look-only actions, through the phone link.
#[cfg(feature = "remote")]
fn pc_look(action: &str, args: Value) -> Result<Value, String> {
    let link = pine_agent::link::Link::from_env("").ok_or("Joy isn't connected to JoyCreate on your PC yet.")?;
    link.act(action, args)
}

#[cfg(not(feature = "remote"))]
fn pc_look(_: &str, _: Value) -> Result<Value, String> { Err("This build of PineOS doesn't include the JoyCreate connection.".into()) }

/// Open a web page in Chromium: the phone app's browser view on Android/iOS,
/// Chromium itself on the PinePhone. Simulated hardware opens nothing.
/// `package` is an Android app to prefer when the phone has it (Joy Store apps).
fn open_browser(url: &str, package: Option<&str>, backend: &str) -> Result<bool, String> {
    if let Some(p) = pine_hal::host::installed() {
        p.call("browser.open", json!({ "url": url, "package": package }))?;
        return Ok(true);
    }
    if backend == "sim" { return Ok(false) }
    for cmd in ["chromium", "chromium-browser", "xdg-open"] {
        if let Ok(mut child) = std::process::Command::new(cmd).arg(url).spawn() {
            std::thread::spawn(move || { let _ = child.wait(); });
            return Ok(true);
        }
    }
    Err("Chromium isn't installed. On the PinePhone run: sudo apt install chromium".into())
}
