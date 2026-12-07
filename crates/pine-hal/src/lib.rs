//! Hardware abstraction for the PinePhone.
//!
//! Each subsystem is a trait with two backends:
//! * `sim`   – in-memory fakes, used on desktops, in CI and under QEMU.
//! * `linux` – real hardware: Quectel EG25-G modem over AT commands, sysfs
//!             power supply, NetworkManager for Wi-Fi.
//! * `host`  – PineOS running as an app on Android or iOS; the app does the
//!             work with that OS's APIs (see `host::Platform`).
//! `Hal::detect()` picks real backends when the hardware is present.

pub mod cellular;
pub mod host;
pub mod linux;
pub mod recorder;
pub mod sim;

use serde::{Deserialize, Serialize};
pub use cellular::{CarrierProfile, NetworkInfo, ProfileReport, SimInfo};

pub type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Sms { pub from: String, pub body: String }

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CallState { Idle, Dialing, Ringing, Active }

/// One call the modem has now (`AT+CLCC`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ActiveCall {
    /// The modem's number for the call.
    pub index: u32,
    /// Someone called this phone (false: this phone dialled).
    pub incoming: bool,
    /// active, held, dialing, alerting, incoming, waiting.
    pub state: String,
    #[serde(default)]
    pub number: String,
}

/// Where the phone is, from its GPS.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Location {
    pub lat: f64,
    pub lon: f64,
    /// Metres, roughly.
    #[serde(default)]
    pub accuracy: Option<f64>,
    #[serde(default)]
    pub altitude: Option<f64>,
    #[serde(default)]
    pub speed_kmh: Option<f64>,
    /// gps, network, sim.
    #[serde(default)]
    pub source: String,
}

pub trait Modem: Send {
    fn dial(&mut self, number: &str) -> Result<()>;
    fn hang_up(&mut self) -> Result<()>;
    fn call_state(&self) -> CallState;
    fn send_sms(&mut self, to: &str, body: &str) -> Result<()>;
    fn inbox(&mut self) -> Result<Vec<Sms>>;

    /// The calls going on now, with who is calling. The default only knows
    /// whether a call is up.
    fn calls(&mut self) -> Result<Vec<ActiveCall>> {
        Ok(match self.call_state() {
            CallState::Idle => vec![],
            s => vec![ActiveCall { index: 1, incoming: s == CallState::Ringing, state: format!("{s:?}").to_lowercase(), number: String::new() }],
        })
    }
    /// Pick up a ringing call.
    fn answer(&mut self) -> Result<()> { Err("This phone can't answer calls yet.".into()) }
    /// Simulated hardware only: make a call come in from `number`.
    fn ring_in(&mut self, _number: &str) -> Result<()> { Err("Only simulated phones can fake a call.".into()) }
    /// Where the phone is (its GPS).
    fn location(&mut self) -> Result<Location> { Err("This phone has no GPS here.".into()) }

    /// The SIM card in the slot (ICCID, IMSI). See [`cellular`].
    fn sim_info(&mut self) -> Result<SimInfo> { Err("This phone can't read its SIM card yet.".into()) }
    /// The mobile network: operator, signal, VoLTE.
    fn network_info(&mut self) -> Result<NetworkInfo> { Err("This phone can't read the mobile network yet.".into()) }
    /// Put a carrier's data APN and VoLTE settings on the modem.
    fn apply_profile(&mut self, _p: &CarrierProfile) -> Result<ProfileReport> {
        Err("This phone can't change its mobile data settings yet.".into())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WifiNetwork { pub ssid: String, pub signal: u8, pub secure: bool }

pub trait Wifi: Send {
    fn scan(&mut self) -> Result<Vec<WifiNetwork>>;
    fn connect(&mut self, ssid: &str, psk: Option<&str>) -> Result<()>;
    fn current(&self) -> Option<String>;
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Battery { pub percent: u8, pub charging: bool }

pub trait Power: Send {
    fn battery(&self) -> Result<Battery>;
}

pub struct Hal {
    pub modem: Box<dyn Modem>,
    pub wifi: Box<dyn Wifi>,
    pub power: Box<dyn Power>,
    pub backend: &'static str,
}

impl Hal {
    pub fn sim() -> Self {
        Hal {
            modem: Box::new(sim::SimModem::default()),
            wifi: Box::new(sim::SimWifi::default()),
            power: Box::new(sim::SimPower),
            backend: "sim",
        }
    }

    /// Use real hardware where it is found, simulated parts elsewhere.
    pub fn detect() -> Self {
        if let Some(p) = host::installed() { return Hal::host(p) }
        let mut hal = Hal::sim();
        let mut real = false;
        if let Some(m) = linux::AtModem::open_default() {
            hal.modem = Box::new(m);
            real = true;
        }
        if let Some(p) = linux::SysfsPower::detect() {
            hal.power = Box::new(p);
            real = true;
        }
        if linux::NmWifi::available() {
            hal.wifi = Box::new(linux::NmWifi::default());
            real = true;
        }
        if real { hal.backend = "linux" }
        hal
    }
}
