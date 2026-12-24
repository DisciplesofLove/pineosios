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
#[path = "phone_apps.rs"]
pub mod phone_apps;
#[path = "memory.rs"]
pub mod memory;
#[path = "autopilot.rs"]
pub mod autopilot;
#[path = "later.rs"]
pub mod later;

use pine_apps::routines::{Routines, Run};

pub struct Devices {
    pub hal: Hal, notes: NotificationCenter, carrier: joy_wireless::Carrier, apps: pine_apps::Apps, watch: CallWatch, settings: PhoneSettings, last_place: Option<Value>,
    /// Joy in other apps: the apps she may read and tap in (Stage 3).
    hands: hands::Hands,
    /// What Joy remembers about the owner (Stage 4).
    memory: memory::Memory,
    /// What Joy does on her own: routines and taught skills (Stages 4 and 5).
    routines: Routines,
    /// Joy answering calls, texts and email while the owner can't (off until they turn it on).
    autopilot: autopilot::Autopilot,
    /// Asked while the PC was out of reach, to do when it is back.
    later: later::Later,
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
        let autopilot = pine_apps::store::load(apps.data_dir(), "joy-autopilot");
        let later = pine_apps::store::load(apps.data_dir(), "joy-later");
        // A signed IPLD receipt for every AI call from here on (see pine-receipts).
        if let Err(e) = pine_receipts::install(apps.data_dir()) { eprintln!("pineos: no inference receipts: {e:#}") }
        // Model weights on the phone checked by hash on download and before every load (as JoyCreate).
        if let Err(e) = pine_receipts::weights::install(apps.data_dir()) { eprintln!("pineos: no model hash checks: {e:#}") }
        System {
            devices: Devices { hal, notes: NotificationCenter::default(), carrier: joy_wireless::Carrier::from_env(), apps, watch: CallWatch::default(), settings, last_place: None, hands, memory, routines, autopilot, later },
            agent: Agent::new(pick_backend()), activity, news: Vec::new(), queued: Vec::new(), placed_at: 0,
        }
    }

    /// Ask Joy, with what she remembers that bears on it.
    fn ask(&mut self, text: &str) -> Result<pine_agent::Outcome, String> { self.ask_with(text, "") }

    /// `ask`, with a note about the request itself (when it was asked, for a saved one).
    fn ask_with(&mut self, text: &str, note: &str) -> Result<pine_agent::Outcome, String> {
        let known = format!("{note}\n{}", self.devices.memory.relevant(text));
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
            let out = self.ask(&run.what);
            self.keep_pc_jobs(&out);
            let (text, confirm) = match out {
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

    /// Jobs Joy handed to the PC (tool pc.do) in a request nobody was looking at (a routine,
    /// a saved request): the phone app starts them with the saved ones (pine-mobile later_tick).
    fn keep_pc_jobs(&mut self, out: &Result<pine_agent::Outcome, String>) {
        let Ok(pine_agent::Outcome::Reply { actions, .. }) = out else { return };
        for job in actions.iter().filter(|a| a.name == "pc.do").filter_map(|a| a.args["job"].as_str()) {
            let _ = self.devices.keep_later(job, true);
        }
    }

    /// The PC answers again: ask what the owner asked meanwhile. Stops when Joy needs a yes
    /// or no, or the PC is lost again; what's left stays saved. `lost`: it was lost again.
    fn run_later(&mut self) -> Value {
        let mut ran = 0;
        let ids: Vec<u64> = self.devices.later.items.iter().filter(|j| !j.pc).map(|j| j.id).collect();
        for id in ids {
            if self.agent.waiting() { break }
            let Some(job) = self.devices.later.items.iter().find(|j| j.id == id).cloned() else { continue };
            let out = self.ask_with(&job.text, &job.note());
            // Answered by the offline side: the PC went away again, so it isn't done.
            if self.agent.backend_name().starts_with("local") { return json!({ "ran": ran, "lost": true }) }
            self.keep_pc_jobs(&out);
            let (text, confirm) = match out {
                Ok(pine_agent::Outcome::Reply { text, .. }) => (text, false),
                Ok(pine_agent::Outcome::NeedsConfirmation { prompt, .. }) => (prompt, true),
                Err(e) => {
                    let tries = job.tries + 1;
                    if tries < later::TRIES {
                        if let Some(j) = self.devices.later.items.iter_mut().find(|j| j.id == id) { j.tries = tries }
                        self.devices.save_later();
                        return json!({ "ran": ran, "lost": true });
                    }
                    (format!("I tried this {tries} times and it didn't work, so I stopped. {e}"), false)
                }
            };
            self.devices.later.remove(id);
            self.devices.save_later();
            self.tell(&job.name(), &format!("later:{id}"), &text, confirm);
            ran += 1;
        }
        json!({ "ran": ran, "lost": false })
    }

    /// News for the owner: a notification, and a line in Joy's chat.
    fn tell(&mut self, name: &str, id: &str, text: &str, confirm: bool) {
        let title = if confirm { format!("{name}: Joy needs your OK") } else { name.to_string() };
        self.devices.notes.post("Joy", &title, text, if confirm { Urgency::Critical } else { Urgency::Normal });
        self.news.push(json!({ "id": id, "name": name, "text": text, "confirm": confirm }));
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
        } else if req.service == "later" && matches!(req.method.as_str(), "run" | "take" | "tell") {
            // The phone app, once the PC answers (pine-mobile later_tick).
            match req.method.as_str() {
                "run" => Ok(self.run_later()),
                // The next job for the PC, off the list before it is sent so it can't go twice.
                "take" => {
                    let job = self.devices.later.items.iter().find(|j| j.pc).cloned();
                    if let Some(j) = &job { self.devices.later.remove(j.id); self.devices.save_later(); }
                    Ok(json!({ "job": job }))
                }
                _ => { self.tell(req.params["name"].as_str().unwrap_or("Joy"), "later", req.params["text"].as_str().unwrap_or(""), false); Ok(Value::Null) }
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
            // What autopilot sent is in "What Joy did", like anything else Joy does.
            if let Some(v) = r.as_ref().ok().filter(|v| call.name.starts_with("autopilot.") && v["answered"].is_string()) {
                self.activity.note(&ToolCall { name: "autopilot.reply".into(), args: v.clone() }, &Ok(json!({})));
                let _ = pine_apps::store::save(self.devices.apps.data_dir(), "joy-activity", &self.activity);
            }
            for (title, text) in std::mem::take(&mut self.devices.autopilot.news) {
                self.devices.notes.post("Joy", &title, &text, Urgency::Critical);
                self.news.push(json!({ "id": format!("autopilot:{}", pine_apps::store::now_ms()), "name": title, "text": text, "confirm": false }));
            }
            if r.is_ok() && call.name == "messages.send" {
                self.devices.joy_reads_note(&call.args);
            }
            r
        };
        match r { Ok(v) => Response::ok(v), Err(e) => Response::err(e) }
    }
}

impl Devices {
    fn save_later(&self) { let _ = pine_apps::store::save(self.apps.data_dir(), "joy-later", &self.later); }

    fn keep_later(&mut self, text: &str, pc: bool) -> Result<Value, String> {
        let before = self.later.clone();
        let job = self.later.save(text, pc, pine_apps::store::now_ms())?;
        // Only "saved" when it really is.
        if let Err(e) = pine_apps::store::save(self.apps.data_dir(), "joy-later", &self.later) { self.later = before; return Err(e) }
        Ok(json!({ "saved": true, "id": job.id, "note": "The phone does this by itself when the PC is back. Don't do it unless the owner asks again." }))
    }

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
            n if n.starts_with("autopilot.") => self.autopilot_call(&n["autopilot.".len()..], a)?,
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
            // The web, for Joy to read: DuckDuckGo's results, and the words on one page (pine_apps::web).
            "web.search" => {
                let q = arg(a, "query")?;
                pine_apps::web::answer(q, &pine_apps::web::search(q, 6)?)
            }
            "web.read" => pine_apps::web::read(arg(a, "url")?)?,
            // Places from the map, around the phone or a named city (pine_apps::places).
            "places.find" => {
                let what = arg(a, "what")?;
                let near = a.get("near").and_then(Value::as_str).map(str::trim)
                    .filter(|n| !n.is_empty() && !["me", "here", "nearby", "near me", "my location", "current location"].contains(&n.to_lowercase().as_str()));
                let open_only = a.get("open_now").is_some_and(|v| v == &json!(true) || v.as_str() == Some("true"));
                let here = h.modem.location().ok().map(|l| (l.lat, l.lon))
                    .or_else(|| self.last_place.as_ref().and_then(|p| Some((p["lat"].as_f64()?, p["lon"].as_f64()?))));
                let (lat, lon, label, local) = match near {
                    Some(n) => {
                        let p = pine_apps::weather::geocode(n)?;
                        // "Open now" is by the phone's clock, so only for places in about the same part of the world.
                        let local = here.is_none_or(|(a, b)| pine_apps::places::miles(a, b, p.lat, p.lon) < 300.0);
                        (p.lat, p.lon, format!("near {}", p.name), local)
                    }
                    None => match (here, self.apps.weather.place.clone()) {
                        (Some((lat, lon)), _) => (lat, lon, "near you".to_string(), true),
                        // No GPS fix: the city Weather is set to.
                        (None, Some(p)) => (p.lat, p.lon, format!("near {}", p.name), true),
                        (None, None) => return Err("I can't tell where the phone is. Turn on Location for Joy, or name the city, like \"Chinese food in Casa Grande\".".into()),
                    },
                };
                let when = local.then(pine_apps::places::now_local);
                let (found, ask) = pine_apps::places::find(what, lat, lon, open_only && local, when, 5)?;
                pine_apps::places::answer(&found, &ask, &label, open_only && local)
            }
            n if pine_apps::handles(n.split('.').next().unwrap_or("")) => {
                let (svc, method) = n.split_once('.').unwrap_or((n, ""));
                // Any app the owner wants, not only the Joy Store's (phone_apps.rs).
                if svc == "store" { if let Some(r) = phone_apps::before(&self.apps.store, method, a, h.backend)? { return Ok(r) } }
                let mut r = self.apps.handle(svc, method, a)?;
                if svc == "store" { phone_apps::after(&self.apps.store, method, a, &mut r, h.backend) }
                if let Some(url) = r["launch"].as_str().map(String::from) {
                    r["opened"] = json!(open_browser(&url, r["package"].as_str(), h.backend)?);
                }
                if n == "apps.today" { r["battery"] = h.power.battery().ok().map(|b| json!(b)).unwrap_or(Value::Null) }
                r
            }
            // The phone app starts the job on the PC once Joy has answered (pine-mobile ui.rs agent()).
            "pc.do" => json!({ "handed_to_pc": arg(a, "job")?, "note": "The PC has the job and will report back. Tell the owner briefly that you're doing it on their PC." }),
            "later.save" => self.keep_later(arg(a, "text")?, a["pc"] == true)?,
            "later.list" => self.later.list(),
            "later.drop" => {
                let text = if a["all"] == true {
                    let n = self.later.items.len();
                    self.later.items.clear();
                    match n { 0 => "Nothing was saved.".to_string(), 1 => "OK, I won't do that one.".into(), n => format!("OK, I won't do any of those {n}.") }
                } else {
                    let id = a["id"].as_u64().ok_or("missing 'id' (or all=true)")?;
                    let j = self.later.remove(id).ok_or("That one is already done or off the list.")?;
                    format!("OK, I won't do this: {}", j.text)
                };
                self.save_later();
                json!({ "text": text })
            }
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

impl Devices {
    fn autopilot_save(&self) { let _ = pine_apps::store::save(self.apps.data_dir(), "joy-autopilot", &self.autopilot); }

    /// Tells the phone autopilot went on or off, so Android shows (or takes away) its notice.
    fn autopilot_shown(&self) {
        let until = autopilot::until_text(self.autopilot.until);
        let text = if until.is_empty() { "Until you turn it off.".to_string() } else { format!("Until {}.", until.trim_start_matches("at ")) };
        if let Some(p) = pine_hal::host::installed() { let _ = p.call("autopilot.state", json!({ "on": self.autopilot.on(), "text": text })); }
    }

    fn contact_for(&self, from: &str) -> Option<autopilot::Contact> {
        let name = self.apps.name_for(from);
        // Spaces, dots and emoji around a name differ from app to app.
        let plain = |s: &str| s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
        let want = plain(if name.is_empty() { from } else { &name });
        if want.is_empty() { return None }
        let mut hits = self.apps.contacts.items.iter().filter(|c| plain(&c.name) == want);
        let c = hits.next()?;
        // Two people with one name: nobody can say which one this is.
        if hits.next().is_some() && name.is_empty() { return Some(autopilot::Contact { name: c.name.clone(), ..Default::default() }) }
        Some(autopilot::Contact { name: c.name.clone(), phone: c.phone.clone(), email: c.email.clone() })
    }

    /// The bus methods of autopilot (autopilot.rs). `due`, `finish`, `mailed` are its own
    /// watch's; `ring` comes from the phone when a call comes in.
    fn autopilot_call(&mut self, method: &str, a: &Value) -> Result<Value, String> {
        let now = pine_apps::store::now_ms();
        if let Some(report) = self.autopilot.expired(now) {
            self.autopilot.news.push(("Autopilot is off".into(), report));
            self.autopilot_save();
            self.autopilot_shown();
        }
        let id = a["id"].as_u64().unwrap_or(0);
        Ok(match method {
            "status" => {
                let access = pine_hal::host::installed().filter(|p| p.name() == "android").map(|p| p.call("notifications.list", Value::Null).is_ok_and(|v| v["enabled"] == true && v["connected"] != false));
                let mut v = self.autopilot.status();
                v["works_here"] = json!(access.is_some() || std::env::var_os("PINEOS_TEST_NOTES").is_some());
                v["access"] = json!(access.unwrap_or(true));
                v
            }
            "set" => { self.autopilot.set(a); self.autopilot_save(); self.autopilot.status() }
            "on" => {
                if !self.autopilot_works() { return Err("Autopilot works on Android phones. iPhone doesn't let an app answer your calls, texts or email.".into()) }
                let until = autopilot::parse_until(a["until"].as_str().unwrap_or(""), chrono::Local::now())?;
                self.autopilot.set(a);
                self.autopilot.turn_on(until, now);
                self.autopilot_save();
                self.autopilot_shown();
                self.autopilot_call("status", &Value::Null)?
            }
            "off" => {
                let was = self.autopilot.on();
                let report = self.autopilot.turn_off();
                self.autopilot_save();
                self.autopilot_shown();
                json!({ "on": false, "was_on": was, "report": report })
            }
            // Notifications for "Joy is handling" on the rundown, once each.
            "hand" => json!(std::mem::take(&mut self.autopilot.hand)),
            "due" => {
                if !self.autopilot.on() || !(self.autopilot.texts || self.autopilot.email) { return Ok(json!([])) }
                let list = match pine_hal::host::installed() {
                    // With the ones that already left the shade: someone opened or swiped them away.
                    Some(p) => p.call("notifications.list", json!({ "kept": true }))?,
                    // No phone (the test page): a file can stand in for the notification shade.
                    None => std::env::var("PINEOS_TEST_NOTES").ok().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null),
                };
                let msgs: Vec<_> = list["items"].as_array().into_iter().flatten().map(|n| {
                    let mut m = autopilot::Msg::from_value(n);
                    m.contact = self.contact_for(&m.from).or_else(|| self.contact_for(&m.phone));
                    m
                }).collect();
                let before = self.autopilot.events.len();
                let jobs = self.autopilot.take(msgs, now);
                if self.autopilot.events.len() != before { self.autopilot_save() }
                json!(jobs.into_iter().map(|(id, rules, message)| json!({ "id": id, "rules": rules, "message": message })).collect::<Vec<_>>())
            }
            "finish" => {
                let answer = a["answer"].as_str().ok_or_else(|| a["error"].as_str().unwrap_or("no answer"));
                let r = match self.autopilot.answer(id, answer) {
                    None => json!({}),
                    Some((autopilot::Route::Mail { to, subject }, body)) => json!({ "mail": { "to": to, "subject": subject, "body": body } }),
                    Some((route, text)) => {
                        let mut sent = match &route {
                            autopilot::Route::Notification(key) => match pine_hal::host::installed() {
                                Some(p) => p.call("notifications.reply", json!({ "key": key, "text": text })).map(drop),
                                None => std::env::var("PINEOS_TEST_NOTES").map_err(|_| "replies are sent from a phone".to_string())
                                    .and_then(|f| { use std::io::Write; std::fs::OpenOptions::new().create(true).append(true).open(format!("{f}.sent")).and_then(|mut f| writeln!(f, "{}", json!({ "key": key, "text": text }))).map_err(|e| e.to_string()) }),
                            },
                            autopilot::Route::Sms(to) => self.autopilot_text(to, &text),
                            autopilot::Route::Mail { .. } => unreachable!(),
                        };
                        if let (Err(_), autopilot::Route::Notification(_), Some(autopilot::Route::Sms(to))) = (&sent, &route, self.autopilot.other_way(id)) { sent = self.autopilot_text(&to, &text) }
                        self.autopilot_sent(id, &text, sent, now)
                    }
                };
                self.autopilot_save();
                r
            }
            "mailed" => {
                let r = self.autopilot_sent(id, a["body"].as_str().unwrap_or(""), a["error"].as_str().map_or(Ok(()), |e| Err(e.to_string())), now);
                self.autopilot_save();
                r
            }
            "ring" => {
                let number = arg(a, "number")?.to_string();
                let name = self.apps.name_for(&number);
                let emergency = self.apps.log().items.iter().any(|e| e.kind == "call" && e.direction == "out" && now - e.at < 3_600_000 && autopilot::emergency(&e.number));
                let r = match self.autopilot.ring(&number, (!name.is_empty()).then_some(name.as_str()), emergency, now) {
                    autopilot::Ring::Let(why) => json!({ "did": "rang", "why": why }),
                    // The owner picked up, or the caller gave up, while Joy was deciding.
                    autopilot::Ring::Decline { .. } if self.hal.modem.call_state() != pine_hal::CallState::Ringing => json!({ "did": "rang", "why": "it had stopped ringing" }),
                    autopilot::Ring::Decline { text } => {
                        self.hal.modem.hang_up()?;
                        let text = text.filter(|t| self.autopilot_text(&number, t).map_err(|e| eprintln!("pineos: autopilot couldn't text a caller: {e}")).is_ok());
                        self.autopilot.declined(&number, &name, text.as_deref(), now);
                        let who = if name.is_empty() { number } else { name };
                        match text { Some(_) => json!({ "did": "declined", "answered": who, "kind": "call" }), None => json!({ "did": "declined" }) }
                    }
                };
                self.autopilot_save();
                r
            }
            m => return Err(format!("unknown autopilot method '{m}'")),
        })
    }

    fn autopilot_works(&self) -> bool {
        pine_hal::host::installed().map_or(std::env::var_os("PINEOS_TEST_NOTES").is_some(), |p| p.name() == "android")
    }

    fn autopilot_sent(&mut self, id: u64, text: &str, r: Result<(), String>, now: i64) -> Value {
        let ok = r.is_ok();
        self.autopilot.sent(id, text, r, now);
        let e = self.autopilot.events.iter().find(|e| e.id == id);
        match e { Some(e) if ok => json!({ "answered": e.who, "kind": e.kind }), _ => json!({}) }
    }

    fn autopilot_text(&mut self, to: &str, body: &str) -> Result<(), String> {
        self.hal.modem.send_sms(to, body)?;
        let name = self.apps.name_for(to);
        self.apps.with_log(|l| l.push(pine_apps::log::Entry { kind: "sms".into(), direction: "out".into(), number: to.into(), name, body: body.into(), ..Default::default() }));
        Ok(())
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
