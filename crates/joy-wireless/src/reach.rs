//! The carrier back end. Joy Wireless runs on Reach Platform; until Reach's
//! API docs arrive, [`ReachApi`] is the contract PineOS needs and
//! [`MockReach`] stands in for it. A real `ReachHttp` client will implement
//! the same trait, so nothing above this file changes when it lands.
use crate::date;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Plan {
    pub id: String,
    pub name: String,
    /// Monthly price in US cents.
    pub price_cents: u32,
    /// High-speed data per month; `None` is unlimited.
    pub data_gb: Option<u32>,
    pub hotspot_gb: u32,
    pub talk_text: String,
}

impl Plan {
    pub fn price(&self) -> String {
        if self.price_cents % 100 == 0 { format!("${}/mo", self.price_cents / 100) } else { format!("${:.2}/mo", self.price_cents as f64 / 100.0) }
    }
    pub fn data(&self) -> String { self.data_gb.map_or("Unlimited data".into(), |g| format!("{g} GB data")) }
    pub fn summary(&self) -> String { format!("{} ({}, {})", self.name, self.price(), self.data()) }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LineStatus { Pending, Active, Suspended, Cancelled }

/// A SIM with service on it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Line {
    pub iccid: String,
    pub number: String,
    pub plan: Plan,
    pub status: LineStatus,
    /// YYYY-MM-DD
    pub activated: String,
    /// The day the current billing cycle ends (YYYY-MM-DD).
    pub cycle_ends: String,
    /// Mobile data APN the network wants, when the back end says.
    pub apn: Option<String>,
    /// Extra high-speed data bought this cycle (top-ups), in GB.
    #[serde(default)]
    pub extra_gb: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Usage {
    pub data_used_mb: u64,
    /// `None` when the plan is unlimited.
    pub data_cap_mb: Option<u64>,
    pub minutes: u32,
    pub texts: u32,
    pub cycle_ends: String,
    pub days_left: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ActivationRequest {
    pub iccid: String,
    pub plan_id: String,
    /// ZIP code for picking a local number.
    pub zip: Option<String>,
}

pub trait ReachApi: Send {
    /// "reach" for the real service, "reach-mock" for the stand-in.
    fn name(&self) -> &str;
    fn plans(&mut self) -> Result<Vec<Plan>>;
    /// The line on this SIM, if it has service.
    fn line(&mut self, iccid: &str) -> Result<Option<Line>>;
    fn activate(&mut self, req: &ActivationRequest) -> Result<Line>;
    fn usage(&mut self, iccid: &str) -> Result<Usage>;
    /// Buy `gb` more high-speed data for this cycle (a paid add-on).
    fn topup(&mut self, iccid: &str, gb: u32) -> Result<Line>;
    /// Move the line to another plan.
    fn change_plan(&mut self, iccid: &str, plan_id: &str) -> Result<Line>;
}

/// Price of one GB of top-up data, in US cents (Terry, 2026-12-07).
pub const TOPUP_CENTS_PER_GB: u32 = 400;
/// The most top-up data one request can buy.
pub const TOPUP_MAX_GB: u32 = 20;

/// In-memory Reach with sample plans. Activations are saved to a JSON file
/// (when given one) so they survive a restart of the daemon.
pub struct MockReach { lines: BTreeMap<String, Line>, file: Option<PathBuf>, today: u32 }

impl MockReach {
    pub fn in_memory() -> Self { MockReach { lines: BTreeMap::new(), file: None, today: date::today() } }

    pub fn persistent(file: PathBuf) -> Self {
        let lines = std::fs::read_to_string(&file).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        MockReach { lines, file: Some(file), today: date::today() }
    }

    /// Pretend it's this many days since 1970 (tests).
    pub fn at_day(mut self, day: u32) -> Self { self.today = day; self }

    fn save(&self) {
        if let Some(f) = &self.file {
            if let Some(d) = f.parent() { let _ = std::fs::create_dir_all(d); }
            let _ = std::fs::write(f, serde_json::to_string_pretty(&self.lines).unwrap_or_default());
        }
    }

    pub fn sample_plans() -> Vec<Plan> {
        let p = |id: &str, name: &str, price_cents, data_gb, hotspot_gb| Plan {
            id: id.into(), name: name.into(), price_cents, data_gb, hotspot_gb, talk_text: "Unlimited talk & text".into(),
        };
        // The launch lineup Terry approved on 2026-12-07 (joymarketplace /#/wireless).
        // Plus 30 GB ($35) and Unlimited ($45) are waitlist-only, so not offered here.
        // Hotspot: assumed to be the plan's own data until Reach says otherwise.
        let mut data_only = p("joy-data", "Joy Data", 1500, Some(5), 5);
        data_only.talk_text = "Data only".into();
        vec![
            p("joy-lite", "Joy Lite", 1500, Some(3), 3),
            p("joy", "Joy", 2500, Some(10), 10),
            data_only,
        ]
    }
}

impl ReachApi for MockReach {
    fn name(&self) -> &str { "reach-mock" }

    fn plans(&mut self) -> Result<Vec<Plan>> { Ok(Self::sample_plans()) }

    fn line(&mut self, iccid: &str) -> Result<Option<Line>> { Ok(self.lines.get(iccid).cloned()) }

    fn activate(&mut self, req: &ActivationRequest) -> Result<Line> {
        let iccid = pine_hal::cellular::normalize_iccid(&req.iccid)?;
        if let Some(l) = self.lines.get(&iccid) {
            if l.status == LineStatus::Active { return Ok(l.clone()) }
        }
        let plan = Self::sample_plans().into_iter().find(|p| p.id == req.plan_id)
            .ok_or_else(|| format!("there's no plan called '{}'", req.plan_id))?;
        // 555-01xx numbers are reserved for fiction, so the mock can't hand out a real one.
        let tail: u32 = iccid[iccid.len() - 2..].parse().unwrap_or(0);
        let area = req.zip.as_deref().and_then(|z| z.get(..3)).filter(|a| a.bytes().all(|b| b.is_ascii_digit()) && !a.starts_with(['0', '1'])).unwrap_or("555");
        let line = Line {
            number: format!("+1{area}55501{tail:02}"),
            iccid: iccid.clone(),
            plan,
            status: LineStatus::Active,
            activated: date::format(self.today),
            cycle_ends: date::format(self.today + 30),
            apn: Some("mock.joy".into()),
            extra_gb: 0,
        };
        self.lines.insert(iccid, line.clone());
        self.save();
        Ok(line)
    }

    fn usage(&mut self, iccid: &str) -> Result<Usage> {
        let line = self.lines.get(iccid).ok_or("this SIM doesn't have Joy Wireless service yet")?;
        let start = date::parse(&line.activated).unwrap_or(self.today);
        let days = self.today.saturating_sub(start);
        let in_cycle = days % 30;
        let cap = line.plan.data_gb.map(|g| (g + line.extra_gb) as u64 * 1024);
        let used = 120 + in_cycle as u64 * 410;
        Ok(Usage {
            data_used_mb: cap.map_or(used, |c| used.min(c)),
            data_cap_mb: cap,
            minutes: 6 + in_cycle * 9,
            texts: 14 + in_cycle * 23,
            cycle_ends: date::format(start + (days / 30 + 1) * 30),
            days_left: 30 - in_cycle,
        })
    }

    fn topup(&mut self, iccid: &str, gb: u32) -> Result<Line> {
        if gb == 0 || gb > TOPUP_MAX_GB { return Err(format!("Top-ups are 1 to {TOPUP_MAX_GB} GB at a time.")) }
        let line = self.lines.get_mut(iccid).filter(|l| l.status == LineStatus::Active).ok_or("this SIM doesn't have Joy Wireless service yet")?;
        if line.plan.data_gb.is_none() { return Err("Your plan's data is already unlimited.".into()) }
        line.extra_gb += gb;
        let l = line.clone();
        self.save();
        Ok(l)
    }

    fn change_plan(&mut self, iccid: &str, plan_id: &str) -> Result<Line> {
        let plan = Self::sample_plans().into_iter().find(|p| p.id == plan_id).ok_or_else(|| format!("there's no plan called '{plan_id}'"))?;
        let line = self.lines.get_mut(iccid).filter(|l| l.status == LineStatus::Active).ok_or("this SIM doesn't have Joy Wireless service yet")?;
        if line.plan.id == plan.id { return Err(format!("You're already on {}.", plan.name)) }
        line.plan = plan;
        let l = line.clone();
        self.save();
        Ok(l)
    }
}
