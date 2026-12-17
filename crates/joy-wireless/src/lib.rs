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
//! | `carrier.topup`    | `{gb}`                     | `{line, usage, charged_cents}` (paid: the agent asks first) |
//! | `carrier.change`   | `{plan}`                   | `{line, from}` (changes the price: the agent asks first) |
//! | `carrier.setup`    | `{}`                       | `ProfileReport` (APN + VoLTE on the modem) |
//! | `carrier.network`  | `{}`                       | `NetworkInfo` |
//!
//! Configuration (environment, e.g. `~/.config/pineos/env`):
//! `JOY_APN` (overrides the APN Reach gives), `JOY_VOLTE=0` (turn VoLTE
//! off), `JOY_MBN` (EG25-G modem profile such as `Commercial-TMO`; default
//! lets the modem choose), `PINEOS_STATE` (where the mock keeps activations),
//! `JOY_WIRELESS=on` (open sign-ups; see below).
//!
//! **Closed until Reach is connected.** [`Carrier::from_env`] starts closed:
//! the SIM, network and "My plan" status still answer, but nothing that starts,
//! buys or changes service does (activate, top up, change plan, plans, APN
//! setup); those say [`NOT_OPEN`]. Set `JOY_WIRELESS=on` to open it (testing
//! with the mock, or once the real Reach backend and APN are in).

pub mod date;
pub mod reach;

use pine_hal::{cellular, CarrierProfile, Modem, SimInfo};
pub use reach::{ActivationRequest, Line, LineStatus, MockReach, Plan, ReachApi, Usage, TOPUP_CENTS_PER_GB, TOPUP_MAX_GB};
use serde_json::{json, Value};
use std::path::PathBuf;

pub const BRAND: &str = "Joy Wireless";

/// What Joy and the phone say while sign-ups are closed.
pub const NOT_OPEN: &str = "Joy Wireless isn't open for sign-ups yet. Your phone keeps working on the SIM and carrier you have now, and we'll tell you when Joy Wireless opens.";

pub struct Carrier { reach: Box<dyn ReachApi>, open: bool }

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
    pub fn new(reach: Box<dyn ReachApi>) -> Self { Carrier { reach, open: true } }

    /// The same carrier with sign-ups closed (see the crate docs).
    pub fn closed(mut self) -> Self { self.open = false; self }

    pub fn is_open(&self) -> bool { self.open }

    /// The Reach mock, saving to [`state_dir`]. Swap for the real client once
    /// Reach's API is known.
    pub fn from_env() -> Self {
        let c = Carrier::new(Box::new(MockReach::persistent(state_dir().join("joy-reach-mock.json"))));
        let on = std::env::var("JOY_WIRELESS").map(|v| matches!(v.trim().to_lowercase().as_str(), "on" | "1" | "open" | "yes")).unwrap_or(false);
        if on { c } else { c.closed() }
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

    /// The plan `wanted` names: its id, its name, or the end of its name ("lite").
    fn pick_plan(&mut self, wanted: &str) -> Result<Plan, String> {
        let plans = self.reach.plans()?;
        let w = wanted.trim().to_lowercase();
        let w = w.trim_end_matches(" plan").trim();
        plans.iter().find(|p| p.id == w || p.name.to_lowercase() == w)
            .or_else(|| plans.iter().find(|p| !w.is_empty() && (p.name.to_lowercase().ends_with(w) || p.id.ends_with(w))))
            .cloned()
            .ok_or_else(|| format!("Which plan? {}.", plans.iter().map(Plan::summary).collect::<Vec<_>>().join(", ")))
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
        if !self.open {
            return match method {
                "sim" => Ok(json!({ "sim": modem.sim_info()?, "line": Value::Null, "open": false })),
                "network" => Ok(serde_json::to_value(modem.network_info()?).unwrap()),
                "plan" => Ok(json!({
                    "brand": BRAND, "backend": self.reach.name(), "open": false, "message": NOT_OPEN,
                    "sim": match modem.sim_info() { Ok(s) => serde_json::to_value(s).unwrap(), Err(e) => json!({ "error": e }) },
                    "line": Value::Null, "usage": Value::Null, "network": modem.network_info().ok(), "plans": [],
                })),
                _ => Err(NOT_OPEN.into()),
            };
        }
        Ok(match method {
            "sim" => {
                let (sim, line) = self.line(modem);
                json!({ "sim": sim?, "line": line })
            }
            "plans" => serde_json::to_value(self.reach.plans()?).unwrap(),
            "activate" => {
                let iccid = self.iccid(args, modem)?;
                let plan = self.pick_plan(args.get("plan").and_then(Value::as_str).unwrap_or(""))?;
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
            "topup" => {
                let gb = args.get("gb").and_then(|g| g.as_u64().or_else(|| g.as_str().and_then(|s| s.trim().trim_end_matches("GB").trim().parse().ok()))).unwrap_or(0) as u32;
                let iccid = self.iccid(args, modem)?;
                let line = self.reach.topup(&iccid, gb)?;
                let usage = self.reach.usage(&iccid).ok();
                json!({ "line": line, "usage": usage, "added_gb": gb, "charged_cents": gb * TOPUP_CENTS_PER_GB })
            }
            "change" => {
                let iccid = self.iccid(args, modem)?;
                let plan = self.pick_plan(args.get("plan").and_then(Value::as_str).unwrap_or(""))?;
                let from = self.reach.line(&iccid)?.map(|l| l.plan.name);
                let line = self.reach.change_plan(&iccid, &plan.id)?;
                json!({ "line": line, "from": from })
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

        let r = c.handle("activate", &json!({ "plan": "joy", "zip": "98101" }), &mut m).unwrap();
        assert_eq!(r["line"]["status"], "active");
        assert_eq!(r["line"]["number"], "+19815550121");
        assert_eq!(r["line"]["plan"]["id"], "joy");
        assert_eq!(r["line"]["plan"]["price_cents"], 2500);
        assert_eq!(r["profile"]["steps"][0], "AT+CGDCONT=1,\"IPV4V6\",\"mock.joy\"");

        let after = c.handle("plan", &Value::Null, &mut m).unwrap();
        assert_eq!(after["usage"]["data_cap_mb"], 10 * 1024);
        assert_eq!(after["usage"]["days_left"], 30);
        assert_eq!(after["usage"]["cycle_ends"], "2026-12-24");
        assert_eq!(after["network"]["operator"], BRAND);
        assert_eq!(after["network"]["volte"], true);
        assert!(after["plans"].as_array().unwrap().is_empty());
    }

    #[test]
    fn closed_until_reach_is_in() {
        let mut c = carrier().closed();
        let mut m = SimModem::default();
        for (method, args) in [("activate", json!({ "plan": "joy" })), ("topup", json!({ "gb": 1 })), ("change", json!({ "plan": "joy" })), ("plans", json!({})), ("setup", json!({}))] {
            assert_eq!(c.handle(method, &args, &mut m).unwrap_err(), NOT_OPEN, "{method}");
        }
        let r = c.handle("plan", &Value::Null, &mut m).unwrap();
        assert_eq!(r["open"], false);
        assert!(r["line"].is_null() && r["plans"].as_array().unwrap().is_empty());
        assert!(c.handle("network", &Value::Null, &mut m).is_ok());
        assert!(c.handle("sim", &Value::Null, &mut m).is_ok());
    }

    #[test]
    fn top_up_and_change_plan_by_asking() {
        let mut c = carrier();
        let mut m = SimModem::default();
        assert!(c.handle("topup", &json!({ "gb": 2 }), &mut m).is_err(), "no service yet");
        c.handle("activate", &json!({ "plan": "lite" }), &mut m).unwrap();
        let r = c.handle("topup", &json!({ "gb": "2 GB" }), &mut m).unwrap();
        assert_eq!(r["charged_cents"], 800);
        assert_eq!(r["usage"]["data_cap_mb"], 5 * 1024, "3 GB plan + 2 GB");
        assert!(c.handle("topup", &json!({ "gb": 50 }), &mut m).is_err());
        let r = c.handle("change", &json!({ "plan": "Joy plan" }), &mut m).unwrap();
        assert_eq!(r["from"], "Joy Lite");
        assert_eq!(r["line"]["plan"]["name"], "Joy");
        assert!(c.handle("change", &json!({ "plan": "joy" }), &mut m).is_err(), "already on it");
        assert!(c.handle("change", &json!({ "plan": "unlimited" }), &mut m).unwrap_err().starts_with("Which plan?"));
    }

    #[test]
    fn typed_iccid_is_checked() {
        let mut c = carrier();
        let mut m = SimModem::default();
        let e = c.handle("activate", &json!({ "plan": "joy-lite", "iccid": "89012601234567890122" }), &mut m).unwrap_err();
        assert!(e.contains("typo"), "{e}");
    }

    #[test]
    fn persists_activation() {
        let dir = std::env::temp_dir().join(format!("joy-test-{}", std::process::id()));
        let f = dir.join("mock.json");
        let mut m = SimModem::default();
        Carrier::new(Box::new(MockReach::persistent(f.clone()))).handle("activate", &json!({ "plan": "Joy Data" }), &mut m).unwrap();
        let again = Carrier::new(Box::new(MockReach::persistent(f))).handle("sim", &Value::Null, &mut m).unwrap();
        assert_eq!(again["line"]["plan"]["name"], "Joy Data");
        let _ = std::fs::remove_dir_all(dir);
    }
}
