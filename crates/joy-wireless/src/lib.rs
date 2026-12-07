//! Joy Wireless on PineOS: read the SIM, activate it through Reach, show the
//! plan and usage, and set the phone up for the network (APN, VoLTE).
//!
//! [`Carrier::handle`] serves the `carrier.*` bus methods, which are also the
//! Joy agent's tools:
//!
//! | method             | args                       | result |
//! |--------------------|----------------------------|--------|
//! | `carrier.sim`      | `{}`                       | `{sim, line}` |
//! | `carrier.plans`    | `{}`                       | `[Plan]` |
//! | `carrier.activate` | `{plan, iccid?, zip?}`     | `{line, profile}` (starts paid service: the agent asks first) |
//! | `carrier.plan`     | `{}`                       | `{brand, backend, sim, line, usage, network, plans}` — everything "My plan" shows |
//! | `carrier.usage`    | `{}`                       | `Usage` |
//! | `carrier.setup`    | `{}`                       | `ProfileReport` (APN + VoLTE on the modem) |
//! | `carrier.network`  | `{}`                       | `NetworkInfo` |
//!
//! Configuration (environment, e.g. `~/.config/pineos/env`):
//! `JOY_APN` (overrides the APN Reach gives), `JOY_VOLTE=0` (turn VoLTE
//! off), `JOY_MBN` (EG25-G modem profile such as `Commercial-TMO`; default
//! lets the modem choose), `PINEOS_STATE` (where the mock keeps activations).

pub mod date;
pub mod reach;

use pine_hal::{cellular, CarrierProfile, Modem, SimInfo};
pub use reach::{ActivationRequest, Line, LineStatus, MockReach, Plan, ReachApi, Usage};
use serde_json::{json, Value};
use std::path::PathBuf;

pub const BRAND: &str = "Joy Wireless";

pub struct Carrier { reach: Box<dyn ReachApi> }

/// Where PineOS keeps state that must survive a reboot.
pub fn state_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("PINEOS_STATE") { return d.into() }
    if let Some(d) = std::env::var_os("XDG_STATE_HOME") { return PathBuf::from(d).join("pineos") }
    match std::env::var_os("HOME") {
        Some(h) => PathBuf::from(h).join(".local/state/pineos"),
        None => std::env::temp_dir().join("pineos-state"),
    }
}

impl Carrier {
    pub fn new(reach: Box<dyn ReachApi>) -> Self { Carrier { reach } }

    /// The Reach mock, saving to [`state_dir`]. Swap for the real client once
    /// Reach's API is known.
    pub fn from_env() -> Self {
        Carrier::new(Box::new(MockReach::persistent(state_dir().join("joy-reach-mock.json"))))
    }

    pub fn backend(&self) -> &str { self.reach.name() }

    /// The ICCID to use: one the user typed or scanned, else the SIM in the slot.
    fn iccid(&self, args: &Value, modem: &mut dyn Modem) -> Result<String, String> {
        if let Some(i) = args.get("iccid").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
            return cellular::normalize_iccid(i);
        }
        let sim = modem.sim_info()?;
        sim.iccid.ok_or_else(|| if sim.present {
            "I can see a SIM but couldn't read its number. Type the number printed on the SIM card.".to_string()
        } else {
            "There's no SIM card in the phone. Put your Joy Wireless SIM in the slot and try again.".to_string()
        })
    }

    fn line(&mut self, modem: &mut dyn Modem) -> (Result<SimInfo, String>, Option<Line>) {
        let sim = modem.sim_info();
        let line = sim.as_ref().ok().and_then(|s| s.iccid.as_deref()).and_then(|i| self.reach.line(i).ok().flatten());
        (sim, line)
    }

    /// Carrier settings for the modem: environment overrides first, then what Reach said.
    pub fn profile(line: Option<&Line>) -> Result<CarrierProfile, String> {
        let apn = std::env::var("JOY_APN").ok().filter(|s| !s.is_empty())
            .or_else(|| line.and_then(|l| l.apn.clone()))
            .ok_or("Joy Wireless's data settings (APN) aren't known yet. Activate the SIM first, or set JOY_APN.")?;
        Ok(CarrierProfile {
            name: BRAND.into(),
            apn,
            ip_type: "IPV4V6".into(),
            volte: std::env::var("JOY_VOLTE").as_deref() != Ok("0"),
            mbn: std::env::var("JOY_MBN").ok().filter(|s| !s.is_empty() && s != "AutoSel"),
        })
    }

    fn setup(line: Option<&Line>, modem: &mut dyn Modem) -> Result<Value, String> {
        let p = Self::profile(line)?;
        Ok(serde_json::to_value(modem.apply_profile(&p)?).unwrap())
    }

    pub fn handle(&mut self, method: &str, args: &Value, modem: &mut dyn Modem) -> Result<Value, String> {
        let args = if args.is_null() { &json!({}) } else { args };
        Ok(match method {
            "sim" => {
                let (sim, line) = self.line(modem);
                json!({ "sim": sim?, "line": line })
            }
            "plans" => serde_json::to_value(self.reach.plans()?).unwrap(),
            "activate" => {
                let iccid = self.iccid(args, modem)?;
                let plans = self.reach.plans()?;
                let wanted = args.get("plan").and_then(Value::as_str).unwrap_or("").to_lowercase();
                let plan = plans.iter().find(|p| p.id == wanted || p.name.to_lowercase() == wanted
                        || (!wanted.is_empty() && p.name.to_lowercase().ends_with(&wanted)))
                    .ok_or_else(|| format!("Which plan? {}.", plans.iter().map(Plan::summary).collect::<Vec<_>>().join(", ")))?;
                let line = self.reach.activate(&ActivationRequest {
                    iccid, plan_id: plan.id.clone(), zip: args.get("zip").and_then(Value::as_str).map(String::from),
                })?;
                let profile = Self::setup(Some(&line), modem).unwrap_or_else(|e| json!({ "error": e }));
                json!({ "line": line, "profile": profile })
            }
            "plan" => {
                let (sim, line) = self.line(modem);
                let usage = line.as_ref().filter(|l| l.status == LineStatus::Active).and_then(|l| self.reach.usage(&l.iccid).ok());
                let plans = if line.is_none() { self.reach.plans().unwrap_or_default() } else { vec![] };
                json!({
                    "brand": BRAND,
                    "backend": self.reach.name(),
                    "sim": match sim { Ok(s) => serde_json::to_value(s).unwrap(), Err(e) => json!({ "error": e }) },
                    "line": line,
                    "usage": usage,
                    "network": modem.network_info().ok(),
                    "plans": plans,
                })
            }
            "usage" => {
                let iccid = self.iccid(args, modem)?;
                serde_json::to_value(self.reach.usage(&iccid)?).unwrap()
            }
            "setup" => { let (_, line) = self.line(modem); Self::setup(line.as_ref(), modem)? }
            "network" => serde_json::to_value(modem.network_info()?).unwrap(),
            m => return Err(format!("unknown carrier method '{m}'")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pine_hal::sim::{SimModem, SIM_ICCID};

    fn carrier() -> Carrier { Carrier::new(Box::new(MockReach::in_memory().at_day(20_781))) }

    #[test]
    fn activate_then_plan() {
        let mut c = carrier();
        let mut m = SimModem::default();
        let before = c.handle("plan", &Value::Null, &mut m).unwrap();
        assert_eq!(before["line"], Value::Null);
        assert_eq!(before["sim"]["iccid"], SIM_ICCID);
        assert_eq!(before["plans"].as_array().unwrap().len(), 3);

        let err = c.handle("activate", &json!({}), &mut m).unwrap_err();
        assert!(err.starts_with("Which plan?"), "{err}");

        let r = c.handle("activate", &json!({ "plan": "plus", "zip": "98101" }), &mut m).unwrap();
        assert_eq!(r["line"]["status"], "active");
        assert_eq!(r["line"]["number"], "+19815550121");
        assert_eq!(r["line"]["plan"]["id"], "joy-plus");
        assert_eq!(r["profile"]["steps"][0], "AT+CGDCONT=1,\"IPV4V6\",\"mock.joy\"");

        let after = c.handle("plan", &Value::Null, &mut m).unwrap();
        assert_eq!(after["usage"]["data_cap_mb"], 20 * 1024);
        assert_eq!(after["usage"]["days_left"], 30);
        assert_eq!(after["usage"]["cycle_ends"], "2026-12-24");
        assert_eq!(after["network"]["operator"], BRAND);
        assert_eq!(after["network"]["volte"], true);
        assert!(after["plans"].as_array().unwrap().is_empty());
    }

    #[test]
    fn typed_iccid_is_checked() {
        let mut c = carrier();
        let mut m = SimModem::default();
        let e = c.handle("activate", &json!({ "plan": "joy-start", "iccid": "89012601234567890122" }), &mut m).unwrap_err();
        assert!(e.contains("typo"), "{e}");
    }

    #[test]
    fn persists_activation() {
        let dir = std::env::temp_dir().join(format!("joy-test-{}", std::process::id()));
        let f = dir.join("mock.json");
        let mut m = SimModem::default();
        Carrier::new(Box::new(MockReach::persistent(f.clone()))).handle("activate", &json!({ "plan": "joy-unlimited" }), &mut m).unwrap();
        let again = Carrier::new(Box::new(MockReach::persistent(f))).handle("sim", &Value::Null, &mut m).unwrap();
        assert_eq!(again["line"]["plan"]["name"], "Joy Unlimited");
        let _ = std::fs::remove_dir_all(dir);
    }
}
