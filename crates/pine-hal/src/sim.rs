use crate::*;

#[derive(Default)]
pub struct SimModem { state: Option<CallState>, sent: Vec<Sms>, profile: Option<CarrierProfile>, ringing: Option<String>, dialed: String }

/// The simulated SIM's ICCID (valid check digit). Override with `PINEOS_SIM_ICCID`.
pub const SIM_ICCID: &str = "89012601234567890121";

impl Modem for SimModem {
    fn dial(&mut self, number: &str) -> Result<()> {
        if number.trim().is_empty() { return Err("empty number".into()) }
        self.state = Some(CallState::Active);
        self.dialed = number.into();
        Ok(())
    }
    fn hang_up(&mut self) -> Result<()> { self.state = None; self.ringing = None; Ok(()) }
    fn calls(&mut self) -> Result<Vec<ActiveCall>> {
        Ok(match (&self.state, &self.ringing) {
            (Some(CallState::Active), Some(n)) => vec![ActiveCall { index: 1, incoming: true, state: "active".into(), number: n.clone() }],
            (Some(s), _) => vec![ActiveCall { index: 1, incoming: false, state: if *s == CallState::Active { "active".into() } else { "dialing".into() }, number: self.dialed.clone() }],
            (None, Some(n)) => vec![ActiveCall { index: 1, incoming: true, state: "incoming".into(), number: n.clone() }],
            (None, None) => vec![],
        })
    }
    fn ring_in(&mut self, number: &str) -> Result<()> { self.ringing = Some(number.into()); Ok(()) }
    fn answer(&mut self) -> Result<()> {
        if self.ringing.is_none() { return Err("Nothing is ringing.".into()) }
        self.state = Some(CallState::Active);
        Ok(())
    }
    fn location(&mut self) -> Result<Location> {
        Ok(Location { lat: 45.5231, lon: -122.6765, accuracy: Some(8.0), altitude: Some(15.0), speed_kmh: Some(0.0), source: "sim".into() })
    }
    fn call_state(&self) -> CallState { self.state.unwrap_or(CallState::Idle) }
    fn call_now(&self) -> CallNow {
        let state = match (&self.state, &self.ringing) { (Some(s), _) => *s, (None, Some(_)) => CallState::Ringing, _ => CallState::Idle };
        CallNow { state, number: self.ringing.clone().unwrap_or_else(|| self.dialed.clone()), incoming: self.ringing.is_some(), since: 0 }
    }
    fn send_sms(&mut self, to: &str, body: &str) -> Result<()> {
        self.sent.push(Sms { from: format!("me->{to}"), body: body.into() });
        Ok(())
    }
    fn inbox(&mut self) -> Result<Vec<Sms>> {
        Ok(vec![Sms { from: "+15550100".into(), body: "Welcome to PineOS (simulated modem)".into() }])
    }
    fn sim_info(&mut self) -> Result<SimInfo> {
        let iccid = std::env::var("PINEOS_SIM_ICCID").unwrap_or_else(|_| SIM_ICCID.into());
        Ok(SimInfo { present: true, iccid: Some(cellular::normalize_iccid(&iccid)?), imsi: Some("310260000000001".into()), state: "READY".into() })
    }
    fn network_info(&mut self) -> Result<NetworkInfo> {
        let volte = self.profile.as_ref().map(|p| p.volte);
        Ok(NetworkInfo {
            operator: Some(self.profile.as_ref().map_or("Simulated".into(), |p| p.name.clone())),
            registered: true, roaming: false, signal: Some(74), tech: Some("LTE".into()), volte,
        })
    }
    fn apply_profile(&mut self, p: &CarrierProfile) -> Result<ProfileReport> {
        self.profile = Some(p.clone());
        Ok(ProfileReport { steps: cellular::eg25_profile_commands(p), restart_needed: false })
    }
}

pub struct SimWifi { connected: Option<String> }
impl Default for SimWifi { fn default() -> Self { SimWifi { connected: None } } }

impl Wifi for SimWifi {
    fn scan(&mut self) -> Result<Vec<WifiNetwork>> {
        Ok(vec![
            WifiNetwork { ssid: "HomeNet".into(), signal: 82, secure: true },
            WifiNetwork { ssid: "CoffeeShop".into(), signal: 47, secure: false },
        ])
    }
    fn connect(&mut self, ssid: &str, _psk: Option<&str>) -> Result<()> {
        if self.scan()?.iter().any(|n| n.ssid == ssid) {
            self.connected = Some(ssid.into());
            Ok(())
        } else {
            Err(format!("network '{ssid}' not found"))
        }
    }
    fn current(&self) -> Option<String> { self.connected.clone() }
}

pub struct SimPower;
impl Power for SimPower {
    fn battery(&self) -> Result<Battery> { Ok(Battery { percent: 76, charging: false }) }
}
