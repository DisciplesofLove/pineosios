//! The phone link: this phone as a two-way extension of JoyCreate on the
//! owner's PC, through the same API Gateway (and key) Joy already uses.
//! The key must be marked "act for me" on the Gateway page.
//!
//! Two background threads:
//! * **Jobs** (PC to phone). Long-polls `GET /phone/jobs?wait=25`. Each job
//!   is one bus call (`contacts.add`, `notes.add`, `files.write`,
//!   `sms.send`...), run here exactly as if an app or Joy had asked, and the
//!   answer goes back to `POST /phone/jobs/<id>`. A few calls are never
//!   taken from the PC ([`refused`]). A job arrives within a second when the
//!   phone is online.
//! * **Data** (phone to PC). Every 30 seconds, and right after a job, it
//!   reads contacts, notes, calendar, alarms, files, the call and text log,
//!   transcripts, notifications and status from the bus and posts the kinds
//!   that changed to `POST /phone/data`.
//!
//! Neither thread ever holds the system lock while waiting on the network.
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Runs one bus call on this phone: (service, method, params).
pub type Bus = Arc<dyn Fn(&str, &str, Value) -> Result<Value, String> + Send + Sync>;

#[derive(Clone, Debug)]
pub struct Link {
    /// The gateway with `/v1` (as in JOY_GATEWAY_URL).
    pub url: String,
    pub key: String,
    /// What the PC shows this phone as.
    pub device: String,
    /// "linux", "host" (Android/iOS), "sim".
    pub hardware: String,
}

/// Bus calls the PC may never make on this phone, whatever the PC says:
/// the phone's own agent, starting paid service, and changing Wi-Fi.
/// Also the owner's own switches for call recording and location, and the
/// phone's bookkeeping of what the PC already has.
pub fn refused(service: &str, method: &str) -> bool {
    matches!(service, "agent" | "system" | "recordings")
        // Autopilot answers people for the owner: only the phone turns it on (the PC may turn it off).
        || (service == "autopilot" && !matches!(method, "off" | "status"))
        || matches!((service, method), ("carrier", "activate") | ("wifi", "connect") | ("phone", "settings") | ("phone", "ring") | ("phone", "watch") | ("phone", "show") | ("phone", "setup") | ("phone", "later")
            // Pictures in texts stay on the phone: the PC has the words, and never opens, saves or attaches files here.
            | ("messages", "picture") | ("messages", "media") | ("messages", "attach") | ("messages", "attached") | ("messages", "detach"))
}

/// What the data thread reads: (kind, service, method, params).
const READS: &[(&str, &str, &str, &str)] = &[
    ("contacts", "contacts", "list", "{}"),
    ("notes", "notes", "list", "{}"),
    ("calendar", "calendar", "all", "{}"),
    ("alarms", "clock", "list", "{}"),
    ("files", "files", "index", "{\"limit\":3000}"),
    ("notifications", "notify", "list", "{}"),
    ("messages", "log", "list", "{\"kind\":\"sms\",\"limit\":1000}"),
    ("calls", "log", "list", "{\"kind\":\"call\",\"limit\":1000,\"finished\":true}"),
    ("transcripts", "log", "list", "{\"kind\":\"transcript\",\"limit\":500}"),
];

impl Link {
    /// From JOY_GATEWAY_URL / JOY_GATEWAY_KEY, unless JOY_PHONE_LINK=0.
    pub fn from_env(hardware: &str) -> Option<Link> {
        if std::env::var("JOY_PHONE_LINK").as_deref() == Ok("0") { return None }
        let url = std::env::var("JOY_GATEWAY_URL").ok().filter(|u| !u.trim().is_empty())?;
        let key = std::env::var("JOY_GATEWAY_KEY").unwrap_or_default();
        Some(Link { url: crate::normalize_joy_url(&url), key, device: device_name(), hardware: hardware.into() })
    }

    fn base(&self) -> String { self.url.trim_end_matches('/').to_string() }

    fn req(&self, r: ureq::Request) -> ureq::Request {
        r.set("Authorization", &format!("Bearer {}", self.key))
            .set("X-Joy-Device", &self.device)
            .set("X-PineOS-Version", env!("CARGO_PKG_VERSION"))
            .set("X-PineOS-Hardware", &self.hardware)
    }

    fn agent(read_secs: u64) -> ureq::Agent {
        ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(12)).timeout_read(Duration::from_secs(read_secs)).timeout_write(Duration::from_secs(120)).build()
    }

    /// Waits up to `wait` seconds for jobs.
    pub fn jobs(&self, wait: u64) -> Result<Vec<Value>, String> {
        let v: Value = self.req(Self::agent(wait + 20).get(&format!("{}/phone/jobs?wait={wait}", self.base())))
            .call().map_err(crate::remote::explain)?.into_json().map_err(|e| e.to_string())?;
        Ok(v["jobs"].as_array().cloned().unwrap_or_default())
    }

    pub fn answer(&self, id: &str, r: &Result<Value, String>) -> Result<(), String> {
        let body = match r { Ok(v) => json!({ "ok": true, "result": v }), Err(e) => json!({ "ok": false, "error": e }) };
        self.req(Self::agent(60).post(&format!("{}/phone/jobs/{id}", self.base()))).send_json(body).map_err(crate::remote::explain)?;
        Ok(())
    }

    pub fn send_data(&self, kinds: &serde_json::Map<String, Value>) -> Result<Value, String> {
        self.req(Self::agent(60).post(&format!("{}/phone/data", self.base())))
            .send_json(json!({ "kinds": kinds })).map_err(crate::remote::explain)?
            .into_json().map_err(|e| e.to_string())
    }

    /// Hands one call recording (both tracks) to the PC, which transcribes it.
    pub fn send_recording(&self, meta: &Value, tracks: Vec<Value>) -> Result<Value, String> {
        let mut body = meta.clone();
        body["tracks"] = Value::Array(tracks);
        // A long call is big: give slow mobile data time to send it.
        let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(12)).timeout_read(Duration::from_secs(300)).timeout_write(Duration::from_secs(3600)).build();
        self.req(agent.post(&format!("{}/phone/recording", self.base()))).send_json(body).map_err(crate::remote::explain)?
            .into_json().map_err(|e| e.to_string())
    }

    /// Runs one of JoyCreate's look-only actions (crm_find, crm_contact...).
    pub fn act(&self, action: &str, args: Value) -> Result<Value, String> {
        let v: Value = self.req(Self::agent(60).post(&format!("{}/phone/act", self.base())))
            .send_json(json!({ "action": action, "args": args })).map_err(crate::remote::explain)?
            .into_json().map_err(|e| e.to_string())?;
        match v.get("error").and_then(Value::as_str) { Some(e) => Err(e.to_string()), None => Ok(v["result"].clone()) }
    }

    /// Autopilot: Joy taking this phone's calls on JoyCreate's phone line (`do`: ready, expect, calls).
    /// A call may be ringing meanwhile, so it gives up soon.
    pub fn autopilot(&self, body: Value) -> Result<Value, String> {
        let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(3)).timeout(Duration::from_secs(4)).build();
        match self.req(agent.post(&format!("{}/phone/autopilot", self.base()))).send_json(body) {
            Err(ureq::Error::Status(404, _)) => Err("JoyCreate on your PC needs an update before Joy can talk to callers.".into()),
            r => r.map_err(crate::remote::explain)?.into_json().map_err(|e| e.to_string()),
        }
    }

    /// Starts both threads. They run for the life of the process.
    pub fn start(self, bus: Bus) {
        let push_now = Arc::new(AtomicBool::new(true));
        {
            let (link, bus, push_now) = (self.clone(), bus.clone(), push_now.clone());
            std::thread::Builder::new().name("phone-link-jobs".into()).spawn(move || link.jobs_loop(bus, push_now)).ok();
        }
        std::thread::Builder::new().name("phone-link-data".into()).spawn(move || self.data_loop(bus, push_now)).ok();
    }

    /// The settings as they are now: the Android/iOS app changes them when
    /// the owner connects Joy again, and turning Joy off pauses the link.
    fn now(&self) -> Option<Link> {
        Link::from_env(&self.hardware).map(|l| Link { device: self.device.clone(), ..l })
    }

    fn jobs_loop(&self, bus: Bus, push_now: Arc<AtomicBool>) {
        let mut backoff = 2u64;
        loop {
            let Some(link) = self.now() else { std::thread::sleep(Duration::from_secs(5)); continue };
            match link.jobs(25) {
                Ok(jobs) => {
                    backoff = 2;
                    for j in jobs {
                        let id = j["id"].as_str().unwrap_or("").to_string();
                        let (service, method) = (j["service"].as_str().unwrap_or(""), j["method"].as_str().unwrap_or(""));
                        let r = if refused(service, method) {
                            Err(format!("This phone doesn't take {service}.{method} from the PC."))
                        } else if (service, method) == ("sync", "now") {
                            push_now.store(true, Ordering::SeqCst);
                            Ok(json!({ "sending": "everything" }))
                        } else {
                            bus(service, method, j["params"].clone())
                        };
                        if let Err(e) = link.answer(&id, &r) { eprintln!("pineos: phone link couldn't answer job {id}: {e}") }
                        push_now.store(true, Ordering::SeqCst);
                    }
                }
                Err(e) => {
                    if backoff == 2 { eprintln!("pineos: phone link: {e}") }
                    std::thread::sleep(Duration::from_secs(backoff));
                    backoff = (backoff * 2).min(60);
                }
            }
        }
    }

    fn data_loop(&self, bus: Bus, push_now: Arc<AtomicBool>) {
        let mut sent: HashMap<String, u64> = HashMap::new();
        let mut last = Instant::now() - Duration::from_secs(3600);
        let mut place = Place::default();
        // After a failed recording upload, wait before the next try (up to an hour).
        let (mut rec_next, mut rec_wait) = (Instant::now(), 60u64);
        loop {
            let due = push_now.swap(false, Ordering::SeqCst) || last.elapsed() >= Duration::from_secs(30);
            let link = if due { self.now() } else { None };
            if let Some(link) = link {
                last = Instant::now();
                // Fresh texts from the modem go into the log first.
                let _ = bus("sms", "inbox", Value::Null);
                let mut kinds = gather(&bus);
                if let Some(p) = place.due(&bus) { kinds.insert("location".into(), json!([p])); }
                if Instant::now() >= rec_next {
                    if send_recordings(&link, &bus) { rec_wait = 60 } else { rec_next = Instant::now() + Duration::from_secs(rec_wait); rec_wait = (rec_wait * 2).min(3600) }
                }
                let changed: serde_json::Map<String, Value> = kinds.into_iter().filter(|(k, v)| sent.get(k) != Some(&hash(v))).collect();
                if !changed.is_empty() {
                    match link.send_data(&changed) {
                        Ok(_) => { for (k, v) in &changed { sent.insert(k.clone(), hash(v)); } }
                        Err(e) => eprintln!("pineos: phone link couldn't send data: {e}"),
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}

/// Where the phone is, sent every 5 minutes when it moved more than 50 m,
/// and at least every 30 minutes, while the owner shares location.
#[derive(Default)]
struct Place { checked: Option<Instant>, sent: Option<(f64, f64, Instant)> }

impl Place {
    fn due(&mut self, bus: &Bus) -> Option<Value> {
        if self.checked.is_some_and(|c| c.elapsed() < Duration::from_secs(300)) { return None }
        self.checked = Some(Instant::now());
        let v = bus("location", "get", json!({ "for": "pc" })).ok()?;
        let (lat, lon) = (v["lat"].as_f64()?, v["lon"].as_f64()?);
        let moved = match self.sent { None => true, Some((a, b, at)) => metres(a, b, lat, lon) > 50.0 || at.elapsed() >= Duration::from_secs(1800) };
        if !moved { return None }
        self.sent = Some((lat, lon, Instant::now()));
        let mut p = v.clone();
        p["id"] = json!(format!("loc-{}", v["at"].as_i64().unwrap_or(0)));
        Some(p)
    }
}

/// Distance between two places on Earth, in metres.
pub fn metres(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let r = 6_371_000.0f64;
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let (dp, dl) = ((lat2 - lat1).to_radians(), (lon2 - lon1).to_radians());
    let a = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    2.0 * r * a.sqrt().asin()
}

/// Call recordings the PC doesn't have yet go now, one by one. False when
/// one couldn't go.
fn send_recordings(link: &Link, bus: &Bus) -> bool {
    let Ok(Value::Array(list)) = bus("recordings", "list", Value::Null) else { return true };
    for meta in list {
        let id = meta["id"].as_str().unwrap_or("").to_string();
        let tracks: Vec<Value> = meta["tracks"].as_array().cloned().unwrap_or_default().iter()
            .filter_map(|t| t["track"].as_str())
            .filter_map(|t| bus("recordings", "get", json!({ "id": id, "track": t })).ok())
            .map(|v| json!({ "track": v["track"], "data": v["data"] })).collect();
        if tracks.is_empty() { let _ = bus("recordings", "sent", json!({ "id": id })); continue }
        match link.send_recording(&meta, tracks) {
            Ok(_) => { let _ = bus("recordings", "sent", json!({ "id": id })); }
            Err(e) => { eprintln!("pineos: phone link couldn't send call recording {id}: {e}"); return false }
        }
    }
    true
}

/// Everything the phone shares, by kind.
pub fn gather(bus: &Bus) -> serde_json::Map<String, Value> {
    let mut out = serde_json::Map::new();
    for (kind, service, method, params) in READS {
        if let Ok(v) = bus(service, method, serde_json::from_str(params).unwrap_or(Value::Null)) {
            let items = match v { Value::Array(a) => Value::Array(a), Value::Object(ref o) if o.contains_key("events") => o["events"].clone(), other => json!([other]) };
            out.insert(kind.to_string(), items);
        }
    }
    let battery = bus("power", "battery", Value::Null).unwrap_or(Value::Null);
    let wifi = bus("wifi", "current", Value::Null).ok().and_then(|v| v.get("connected").cloned()).unwrap_or(Value::Null);
    let info = bus("system", "info", Value::Null).unwrap_or(Value::Null);
    out.insert("status".into(), json!([{ "battery": battery, "wifi": wifi, "system": info }]));
    out
}

fn hash(v: &Value) -> u64 {
    v.to_string().bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3))
}

fn device_name() -> String {
    if let Ok(d) = std::env::var("JOY_DEVICE") { if !d.trim().is_empty() { return d.trim().into() } }
    if let Ok(m) = std::fs::read_to_string("/proc/device-tree/model") {
        let m = m.trim_matches(char::from(0)).trim();
        if !m.is_empty() { return m.into() }
    }
    std::fs::read_to_string("/etc/hostname").ok().map(|h| h.trim().to_string()).filter(|h| !h.is_empty()).unwrap_or_else(|| "PineOS phone".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_what_stays_on_the_phone() {
        assert!(refused("agent", "ask"));
        assert!(refused("carrier", "activate"));
        assert!(refused("wifi", "connect"));
        assert!(!refused("contacts", "add"));
        assert!(!refused("sms", "send"));
        assert!(refused("phone", "settings"));
        assert!(refused("recordings", "sent"));
        assert!(!refused("phone", "answer"));
        assert!(!refused("location", "get"));
    }

    #[test]
    fn distance() {
        assert!(metres(45.5231, -122.6765, 45.5231, -122.6765) < 0.01);
        let d = metres(45.5231, -122.6765, 45.5240, -122.6765);
        assert!((90.0..110.0).contains(&d), "{d}");
    }

    #[test]
    fn gathers_every_kind() {
        let bus: Bus = Arc::new(|s: &str, m: &str, _p: Value| -> Result<Value, String> {
            Ok(match (s, m) {
                ("calendar", "all") => json!([{ "id": 1, "title": "Dentist" }]),
                ("power", "battery") => json!({ "percent": 80, "charging": false }),
                ("wifi", "current") => json!({ "connected": "Home" }),
                _ => json!([]),
            })
        });
        let k = gather(&bus);
        for kind in ["contacts", "notes", "calendar", "alarms", "files", "notifications", "messages", "calls", "transcripts", "status"] {
            assert!(k.contains_key(kind), "{kind}");
        }
        assert_eq!(k["calendar"][0]["title"], "Dentist");
        assert_eq!(k["status"][0]["wifi"], "Home");
    }
}
