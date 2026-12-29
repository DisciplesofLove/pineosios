//! Host backend: PineOS runs as an app on another phone OS (Android, iOS)
//! and the app performs each hardware action with that OS's own APIs.
//!
//! The app installs a [`Platform`] once at startup (`host::install`); from
//! then on `Hal::detect()` returns host-backed parts. Methods use the same
//! names as the bus and the agent's tools (`phone.dial`, `sms.send`, ...),
//! with JSON arguments and results:
//!
//! | method         | args                  | result                                  |
//! |----------------|-----------------------|-----------------------------------------|
//! | `phone.dial`   | `{number}`            | anything (ignored)                      |
//! | `phone.hangup` | `{}`                  | anything                                |
//! | `phone.state`  | `{}`                  | `{state: "idle"/"dialing"/"ringing"/"active"}` |
//! | `sms.send`     | `{to, body}`          | anything                                |
//! | `sms.inbox`    | `{}`                  | `[{from, body}]`                        |
//! | `sms.texts`    | `{after}`             | `{items: [Text]}` or `{same: true}`     |
//! | `sms.open`     | `{to: [number]}`      | anything (opens the phone's texting app) |
//! | `wifi.scan`    | `{}`                  | `[{ssid, signal, secure}]`              |
//! | `wifi.connect` | `{ssid, psk?}`        | anything                                |
//! | `wifi.current` | `{}`                  | `{connected: ssid or null}`             |
//! | `power.battery`| `{}`                  | `{percent, charging}`                   |
//! | `sim.info`     | `{}`                  | `{present, iccid?, imsi?, state}` (see `cellular::SimInfo`) |
//! | `network.info` | `{}`                  | `{operator?, registered, roaming, signal?, tech?, volte?}` |
//! | `carrier.profile` | `{name, apn, ip_type, volte, mbn?}` | `{steps, restart_needed}`      |
//! | `clock.rings`  | `{items: [{id, kind, at, title, body}]}` | anything; every alarm and timer still to come (`at` in ms), sent when they change: the app rings these itself and forgets any others |
//!
//! A platform that can't do something (iOS has no SMS inbox, for example)
//! returns an error with a plain sentence the user can read.
use crate::*;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

pub trait Platform: Send + Sync {
    /// Short name shown as the hardware backend ("android", "ios").
    fn name(&self) -> &str;
    fn call(&self, method: &str, args: Value) -> Result<Value>;
}

static HOST: Mutex<Option<Arc<dyn Platform>>> = Mutex::new(None);

/// Make `Hal::detect()` use this platform. Replaces any earlier one.
pub fn install(p: Arc<dyn Platform>) {
    *HOST.lock().unwrap() = Some(p);
}

pub fn installed() -> Option<Arc<dyn Platform>> {
    HOST.lock().unwrap().clone()
}

fn parse<T: serde::de::DeserializeOwned>(method: &str, v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|e| format!("{method}: unexpected answer from the phone ({e})"))
}

pub struct HostModem(pub Arc<dyn Platform>);
pub struct HostWifi(pub Arc<dyn Platform>);
pub struct HostPower(pub Arc<dyn Platform>);

impl Modem for HostModem {
    fn dial(&mut self, number: &str) -> Result<()> {
        if number.trim().is_empty() { return Err("empty number".into()) }
        self.0.call("phone.dial", json!({ "number": number })).map(drop)
    }
    fn hang_up(&mut self) -> Result<()> { self.0.call("phone.hangup", json!({})).map(drop) }
    fn call_state(&self) -> CallState {
        self.0.call("phone.state", json!({}))
            .ok()
            .and_then(|v| serde_json::from_value(v["state"].clone()).ok())
            .unwrap_or(CallState::Idle)
    }
    fn call_now(&self) -> CallNow {
        self.0.call("phone.state", json!({})).ok().and_then(|v| serde_json::from_value(v).ok()).unwrap_or_default()
    }
    fn send_sms(&mut self, to: &str, body: &str) -> Result<()> {
        self.0.call("sms.send", json!({ "to": to, "body": body })).map(drop)
    }
    fn inbox(&mut self) -> Result<Vec<Sms>> { parse("sms.inbox", self.0.call("sms.inbox", json!({}))?) }
    fn texts(&mut self, after: i64) -> Result<Option<Vec<Text>>> {
        let mut v = self.0.call("sms.texts", json!({ "after": after }))?;
        if v["same"] == true { return Ok(None) }
        parse("sms.texts", v["items"].take()).map(Some)
    }
    fn calls(&mut self) -> Result<Vec<ActiveCall>> { parse("phone.calls", self.0.call("phone.calls", json!({}))?) }
    fn answer(&mut self) -> Result<()> { self.0.call("phone.answer", json!({})).map(drop) }
    fn location(&mut self) -> Result<Location> { parse("location.get", self.0.call("location.get", json!({}))?) }
    fn sim_info(&mut self) -> Result<SimInfo> { parse("sim.info", self.0.call("sim.info", json!({}))?) }
    fn network_info(&mut self) -> Result<NetworkInfo> { parse("network.info", self.0.call("network.info", json!({}))?) }
    fn apply_profile(&mut self, p: &CarrierProfile) -> Result<ProfileReport> {
        let args = serde_json::to_value(p).map_err(|e| e.to_string())?;
        parse("carrier.profile", self.0.call("carrier.profile", args)?)
    }
}

impl Wifi for HostWifi {
    fn scan(&mut self) -> Result<Vec<WifiNetwork>> { parse("wifi.scan", self.0.call("wifi.scan", json!({}))?) }
    fn connect(&mut self, ssid: &str, psk: Option<&str>) -> Result<()> {
        self.0.call("wifi.connect", json!({ "ssid": ssid, "psk": psk })).map(drop)
    }
    fn current(&self) -> Option<String> {
        self.0.call("wifi.current", json!({})).ok()?["connected"].as_str().map(String::from)
    }
}

impl Power for HostPower {
    fn battery(&self) -> Result<Battery> { parse("power.battery", self.0.call("power.battery", json!({}))?) }
}

impl Hal {
    /// PineOS is an app on another phone OS, which has its own dialler and call log.
    pub fn on_phone_os(&self) -> bool { matches!(self.backend, "android" | "ios" | "host") }

    /// Every part backed by the host app.
    pub fn host(p: Arc<dyn Platform>) -> Self {
        let backend: &'static str = match p.name() {
            "android" => "android",
            "ios" => "ios",
            _ => "host",
        };
        Hal {
            modem: Box::new(HostModem(p.clone())),
            wifi: Box::new(HostWifi(p.clone())),
            power: Box::new(HostPower(p)),
            backend,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(Mutex<Vec<String>>);
    impl Platform for Fake {
        fn name(&self) -> &str { "android" }
        fn call(&self, method: &str, args: Value) -> Result<Value> {
            self.0.lock().unwrap().push(format!("{method} {args}"));
            match method {
                "phone.state" => Ok(json!({ "state": "active" })),
                "sms.inbox" => Err("Reading texts needs PineOS to be your SMS app.".into()),
                "wifi.scan" => Ok(json!([{ "ssid": "HomeNet", "signal": 80, "secure": true }])),
                "wifi.current" => Ok(json!({ "connected": "HomeNet" })),
                "power.battery" => Ok(json!({ "percent": 55, "charging": true })),
                _ => Ok(Value::Null),
            }
        }
    }

    #[test]
    fn routes_to_platform() {
        let fake = Arc::new(Fake(Mutex::new(vec![])));
        let mut hal = Hal::host(fake.clone());
        assert_eq!(hal.backend, "android");
        hal.modem.dial("+15550100").unwrap();
        assert_eq!(hal.modem.call_state(), CallState::Active);
        hal.modem.send_sms("+1555", "hi").unwrap();
        assert!(hal.modem.inbox().unwrap_err().contains("SMS app"));
        assert_eq!(hal.wifi.scan().unwrap()[0].ssid, "HomeNet");
        assert_eq!(hal.wifi.current().as_deref(), Some("HomeNet"));
        assert_eq!(hal.power.battery().unwrap(), Battery { percent: 55, charging: true });
        let log = fake.0.lock().unwrap();
        assert_eq!(log[0], r#"phone.dial {"number":"+15550100"}"#);
        assert!(log.iter().any(|l| l == r#"sms.send {"body":"hi","to":"+1555"}"#));
    }
}
