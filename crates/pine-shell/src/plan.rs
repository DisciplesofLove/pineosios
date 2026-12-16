//! "My plan": the Joy Wireless page. Shows the plan, phone number, data
//! used this cycle, renewal, signal and VoLTE; with no service yet, it lists
//! plans to activate. Filled from the `carrier.plan` bus call
//! ([`PlanView::from_bus`]), so the phone shell and the mobile app share it.

use crate::{act, Action};
use dioxus::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanOffer { pub id: String, pub name: String, pub price: String, pub data: String }

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PlanView {
    /// "active", "pending", "suspended", "none" (SIM without service), "no-sim", "error".
    pub status: String,
    pub plan: Option<String>,
    pub price: Option<String>,
    pub number: Option<String>,
    pub iccid: Option<String>,
    /// "2.1 GB"
    pub data_used: Option<String>,
    /// "20 GB"; `None` with `data_used` set means unlimited.
    pub data_total: Option<String>,
    /// 0-100 for the meter.
    pub data_pct: Option<u8>,
    /// "Dec 24"
    pub renews: Option<String>,
    pub days_left: Option<u64>,
    pub minutes: Option<u64>,
    pub texts: Option<u64>,
    /// "Joy Wireless · LTE · 74%"
    pub network: Option<String>,
    pub volte: Option<bool>,
    pub offers: Vec<PlanOffer>,
    /// A problem to show (SIM unreadable, ...).
    pub message: Option<String>,
    /// Activations are simulated (Reach not connected yet).
    pub test_service: bool,
}

fn gb(mb: u64) -> String {
    if mb % 1024 == 0 { format!("{} GB", mb / 1024) } else { format!("{:.1} GB", mb as f64 / 1024.0) }
}

/// `2026-12-24` → `Dec 24`
fn short_date(s: &str) -> String {
    const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let p: Vec<&str> = s.split('-').collect();
    match (p.get(1).and_then(|m| m.parse::<usize>().ok()), p.get(2).and_then(|d| d.parse::<u32>().ok())) {
        (Some(m @ 1..=12), Some(d)) => format!("{} {d}", M[m - 1]),
        _ => s.to_string(),
    }
}

impl PlanView {
    /// Build from the `carrier.plan` answer (see crates/joy-wireless).
    pub fn from_bus(r: &Value) -> Self {
        let s = |v: &Value| v.as_str().map(String::from);
        let mut v = PlanView { test_service: r["backend"] == "reach-mock", ..Default::default() };
        let sim = &r["sim"];
        v.iccid = s(&sim["iccid"]);
        if r["open"] == false {
            v.status = "soon".into();
            v.test_service = false;
            v.message = s(&r["message"]);
            if let Some(n) = r["network"].as_object() {
                v.network = Some(if n.get("registered") == Some(&Value::Bool(true)) {
                    n.get("operator").and_then(Value::as_str).unwrap_or("Mobile network").to_string()
                } else { "No signal".into() });
            }
            return v;
        }
        if let Some(e) = sim["error"].as_str() {
            v.status = "error".into();
            v.message = Some(e.into());
            return v;
        }
        if sim["present"] != true {
            v.status = "no-sim".into();
            return v;
        }
        let line = &r["line"];
        if line.is_null() {
            v.status = "none".into();
            v.offers = r["plans"].as_array().into_iter().flatten().map(|p| PlanOffer {
                id: p["id"].as_str().unwrap_or("").into(),
                name: p["name"].as_str().unwrap_or("").into(),
                price: format!("${}/mo", p["price_cents"].as_u64().unwrap_or(0) / 100),
                data: p["data_gb"].as_u64().map_or("Unlimited data".into(), |g| format!("{g} GB data")),
            }).collect();
            return v;
        }
        v.status = line["status"].as_str().unwrap_or("active").into();
        v.plan = s(&line["plan"]["name"]);
        v.price = line["plan"]["price_cents"].as_u64().map(|c| format!("${}/mo", c / 100));
        v.number = s(&line["number"]).map(|n| pretty_number(&n));
        let u = &r["usage"];
        if !u.is_null() {
            let used = u["data_used_mb"].as_u64().unwrap_or(0);
            v.data_used = Some(gb(used));
            if let Some(cap) = u["data_cap_mb"].as_u64() {
                v.data_total = Some(gb(cap));
                v.data_pct = Some(((used * 100) / cap.max(1)).min(100) as u8);
            }
            v.renews = u["cycle_ends"].as_str().map(short_date);
            v.days_left = u["days_left"].as_u64();
            v.minutes = u["minutes"].as_u64();
            v.texts = u["texts"].as_u64();
        }
        let n = &r["network"];
        if !n.is_null() {
            v.network = Some(if n["registered"] == true {
                let mut parts = vec![n["operator"].as_str().unwrap_or("Mobile network").to_string()];
                if let Some(t) = n["tech"].as_str() { parts.push(t.into()) }
                if let Some(sig) = n["signal"].as_u64() { parts.push(format!("{sig}%")) }
                parts.join(" · ")
            } else { "No signal".into() });
            v.volte = n["volte"].as_bool();
        }
        v
    }
}

/// `+12065550121` → `(206) 555-0121`
fn pretty_number(n: &str) -> String {
    let d: String = n.chars().filter(char::is_ascii_digit).collect();
    let d = d.strip_prefix('1').filter(|r| r.len() == 10).unwrap_or(&d);
    if d.len() == 10 { format!("({}) {}-{}", &d[..3], &d[3..6], &d[6..]) } else { n.to_string() }
}

fn sim_tail(iccid: &Option<String>) -> String {
    iccid.as_deref().map(|i| format!("•••• {}", &i[i.len().saturating_sub(4)..])).unwrap_or_else(|| "Hidden by this phone".into())
}

#[component]
pub fn PlanPage(plan: PlanView) -> Element {
    let p = plan;
    rsx! {
        div { class: "p-plan-page",
            match p.status.as_str() {
                "soon" => rsx! {
                    div { class: "p-plan-hero p-glass",
                        b { "Joy Wireless is coming soon" }
                        span { {p.message.clone().unwrap_or_default()} }
                    }
                    if let Some(n) = &p.network { div { class: "p-row p-glass", b { "Network now" } span { "{n}" } } }
                },
                "no-sim" => rsx! {
                    div { class: "p-plan-hero p-glass",
                        b { "No SIM card" }
                        span { "Put your Joy Wireless SIM in the slot, then come back here to start service." }
                    }
                },
                "error" => rsx! {
                    div { class: "p-plan-hero p-glass",
                        b { "Can't read the SIM" }
                        span { {p.message.clone().unwrap_or_default()} }
                    }
                },
                "none" => rsx! {
                    div { class: "p-plan-hero p-glass",
                        b { "Start Joy Wireless" }
                        span { if p.iccid.is_some() { "Your SIM is ready. Pick a plan to get a number and turn on calls, texts and data." } else { "Pick a plan to get a number and turn on calls, texts and data." } }
                    }
                    h4 { "Plans" }
                    for o in p.offers.iter() {
                        button { key: "{o.id}", class: "p-row p-glass p-offer", "data-plan": "{o.id}",
                            onclick: { let id = o.id.clone(); move |_| act(Action::Activate(id.clone())) },
                            b { "{o.name}" }
                            span { "{o.price} · {o.data}" }
                        }
                    }
                    div { class: "p-row p-glass", b { "SIM" } span { {sim_tail(&p.iccid)} } }
                },
                _ => rsx! {
                    div { class: "p-plan-hero p-glass",
                        div { class: "p-plan-name",
                            b { {p.plan.clone().unwrap_or_else(|| "Joy Wireless".into())} }
                            if let Some(pr) = &p.price { span { "{pr}" } }
                        }
                        if let Some(n) = &p.number { div { class: "p-plan-number", "{n}" } }
                        if p.status != "active" { span { class: "p-plan-warn", "Line is {p.status}" } }
                        if let Some(used) = &p.data_used {
                            div { class: "p-meter-label",
                                span { "Data" }
                                span { if let Some(t) = &p.data_total { "{used} of {t}" } else { "{used} · Unlimited" } }
                            }
                            div { class: "p-meter", role: "meter", aria_label: "Data used",
                                i { style: format!("width: {}%", p.data_pct.unwrap_or(8)) }
                            }
                        }
                    }
                    if let Some(r) = &p.renews {
                        div { class: "p-row p-glass", b { "Renews" }
                            span { if let Some(d) = p.days_left { "{r} · {d} days left" } else { "{r}" } } }
                    }
                    if let (Some(m), Some(t)) = (p.minutes, p.texts) {
                        div { class: "p-row p-glass", b { "This cycle" } span { "{m} min · {t} texts" } }
                    }
                    if let Some(n) = &p.network { div { class: "p-row p-glass", b { "Network" } span { "{n}" } } }
                    if let Some(v) = p.volte {
                        div { class: "p-row p-glass", b { "VoLTE calling" } span { if v { "On" } else { "Off" } } }
                    }
                    div { class: "p-row p-glass", b { "SIM" } span { {sim_tail(&p.iccid)} } }
                    button { class: "p-wide", onclick: move |_| act(Action::SetupCarrier), "Fix mobile data & VoLTE" }
                    button { class: "primary p-wide", onclick: move |_| act(Action::OpenJoy), "Ask Joy about my plan" }
                },
            }
            if p.test_service { p { class: "p-plan-test", "Test service: plans and activation are simulated until Joy Wireless is connected to Reach." } }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn active() -> Value {
        json!({
            "brand": "Joy Wireless", "backend": "reach-mock",
            "sim": { "present": true, "iccid": "89012601234567890121", "state": "READY" },
            "line": { "number": "+12065550121", "status": "active", "plan": { "name": "Joy Plus", "price_cents": 3000 } },
            "usage": { "data_used_mb": 5120, "data_cap_mb": 20480, "minutes": 6, "texts": 14, "cycle_ends": "2026-12-24", "days_left": 30 },
            "network": { "registered": true, "operator": "Joy Wireless", "tech": "LTE", "signal": 74, "volte": true },
            "plans": [],
        })
    }

    #[test]
    fn closed_shows_coming_soon() {
        let v = PlanView::from_bus(&json!({ "brand": "Joy Wireless", "backend": "reach-mock", "open": false, "message": "not yet",
            "sim": { "present": true }, "line": null, "network": { "registered": true, "operator": "T-Mobile" }, "plans": [] }));
        assert_eq!(v.status, "soon");
        assert!(!v.test_service && v.offers.is_empty());
        assert_eq!(v.network.as_deref(), Some("T-Mobile"));
    }

    #[test]
    fn view_from_bus() {
        let v = PlanView::from_bus(&active());
        assert_eq!(v.status, "active");
        assert_eq!(v.number.as_deref(), Some("(206) 555-0121"));
        assert_eq!((v.data_used.as_deref(), v.data_total.as_deref(), v.data_pct), (Some("5 GB"), Some("20 GB"), Some(25)));
        assert_eq!(v.renews.as_deref(), Some("Dec 24"));
        assert_eq!(v.network.as_deref(), Some("Joy Wireless · LTE · 74%"));
        assert!(v.test_service);

        let none = PlanView::from_bus(&json!({ "sim": { "present": true, "iccid": "89012601234567890121" }, "line": null,
            "plans": [{ "id": "joy-start", "name": "Joy Start", "price_cents": 1500, "data_gb": 5 }, { "id": "joy-unlimited", "name": "Joy Unlimited", "price_cents": 4500, "data_gb": null }] }));
        assert_eq!(none.status, "none");
        assert_eq!(none.offers[1].data, "Unlimited data");
        assert_eq!(PlanView::from_bus(&json!({ "sim": { "present": false } })).status, "no-sim");
    }

    #[test]
    fn renders() {
        let mut s = crate::sample(false);
        s.page = Some(crate::Page::Plan { plan: PlanView::from_bus(&active()) });
        let html = crate::render_html(s);
        assert!(html.contains("Joy Plus") && html.contains("5 GB of 20 GB") && html.contains("Dec 24 · 30 days left"), "{html}");
        assert!(html.contains("width: 25%"));
    }
}
