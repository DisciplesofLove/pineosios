//! Offline, rule-based backend. Not smart, but it keeps the phone's agent
//! working with no network and gives the remote backends a baseline to beat.
use crate::{tools::ToolSpec, AiBackend, Msg, Step, ToolCall};
use serde_json::{json, Value};

pub struct LocalBackend;

/// What the offline assistant says when it doesn't understand the request.
pub(crate) const HELP: &str = "I can call or text your contacts, set timers and alarms, take notes, keep your calendar, \
     do math, check the weather, open web pages, find files, check Wi-Fi and the battery, \
     and answer questions about your Joy Wireless plan and data. \
     For anything bigger, connect me to JoyCreate on your computer in Settings.";

impl AiBackend for LocalBackend {
    fn name(&self) -> &str { "local" }

    fn next_step(&mut self, history: &[Msg], _tools: &[ToolSpec]) -> Result<Step, String> {
        // The request may hold several things ("set a timer for 10 minutes and
        // text Mom I'm cooking"): do them in order, then report on all of them.
        let Some(at) = history.iter().rposition(|m| matches!(m, Msg::User { .. })) else { return Ok(Step::Reply("How can I help?".into())) };
        let Msg::User { text } = &history[at] else { unreachable!() };
        let steps = plan(text);
        let done: Vec<String> = history[at + 1..].iter().filter_map(|m| match m { Msg::Tool { call, result } => Some(summarize(call, result)), _ => None }).collect();
        Ok(match steps.get(done.len()) {
            Some(next) => next.clone(),
            None => Step::Reply(done.join(" ")),
        })
    }
}

fn call(name: &str, args: Value) -> Step { Step::Call(ToolCall { name: name.into(), args }) }

/// One step per thing asked. Splits on "and"/"then" only when every piece is
/// something the phone can do on its own ("buy milk and eggs" stays whole).
fn plan(text: &str) -> Vec<Step> {
    let lower = text.to_lowercase();
    for sep in [" and then ", ", then ", " then ", "; ", " and also ", " and "] {
        let mut parts = Vec::new();
        let (mut from, mut ok) = (0, true);
        for (i, _) in lower.match_indices(sep).chain(std::iter::once((lower.len(), ""))) {
            let piece = text.get(from..i).unwrap_or("").trim();
            match parse(piece) { c @ Step::Call(_) => parts.push(c), Step::Reply(_) => { ok = false; break } }
            from = i + sep.len();
        }
        if ok && parts.len() > 1 { return parts }
    }
    vec![parse(text)]
}

fn parse(text: &str) -> Step {
    let t = text.trim();
    let lower = t.to_lowercase();
    let words: Vec<&str> = t.split_whitespace().collect();
    let first = lower.split_whitespace().next().unwrap_or("");

    // "call Mom on WhatsApp" is for the app, not the phone line.
    let in_app = [" on whatsapp", " on whats app", " on telegram"].iter().any(|w| lower.contains(w));
    if in_app { if let Some(step) = crate::apps::parse(t, &lower) { return step } }
    if (first == "text" || first == "sms") && words.len() >= 3 {
        return call("sms.send", json!({ "to": words[1], "body": words[2..].join(" ") }));
    }
    if (first == "call" || first == "dial") && words.len() >= 2 {
        return call("phone.dial", json!({ "number": words[1..].join(" ") }));
    }
    if lower.contains("hang up") { return call("phone.hangup", json!({})) }
    if let Some(step) = crate::apps::parse(t, &lower) { return step }
    if ["what time", "what's the time", "whats the time", "what day is it", "what's the date", "whats the date", "today's date"].iter().any(|w| lower.contains(w)) {
        return Step::Reply(chrono::Local::now().format("It's %-I:%M %p on %A, %B %-d.").to_string());
    }
    if lower.contains("battery") { return call("power.battery", json!({})) }
    if let Some(ssid) = lower.find("connect to ").map(|i| t[i + 11..].trim()) {
        return call("wifi.connect", json!({ "ssid": ssid }));
    }
    if lower.contains("wifi") || lower.contains("wi-fi") { return call("wifi.scan", json!({})) }
    if lower.contains("message") || lower.contains("inbox") { return call("sms.inbox", json!({})) }
    if let Some(rest) = lower.strip_prefix("remind me ").map(|_| &t[10..]) {
        return call("notify.post", json!({ "title": "Reminder", "body": rest }));
    }
    if let Some(step) = carrier(&lower) { return step }
    if lower.contains("notification") { return call("notify.list", json!({})) }
    Step::Reply(HELP.into())
}

/// Joy Wireless questions: plan, data, SIM, signal, activation.
fn carrier(lower: &str) -> Option<Step> {
    let has = |w: &str| lower.split(|c: char| !c.is_alphanumeric() && c != '-').any(|x| x == w);
    if has("activate") || lower.contains("sign up") || lower.contains("start service") {
        let plan = if has("unlimited") { Some("unlimited") } else if has("plus") { Some("plus") }
            else if lower.contains("joy start") || lower.contains("start plan") { Some("start") } else { None };
        return Some(match plan {
            Some(p) => call("carrier.activate", json!({ "plan": format!("joy-{p}") })),
            None => call("carrier.plans", json!({})),
        });
    }
    if has("plans") {
        return Some(call("carrier.plans", json!({})));
    }
    if has("apn") || lower.contains("fix my data") || lower.contains("set up data") || lower.contains("set up volte") {
        return Some(call("carrier.setup", json!({})));
    }
    if has("sim") || has("iccid") { return Some(call("carrier.sim", json!({}))) }
    if has("signal") || has("volte") || has("bars") || lower.contains("cell network") || lower.contains("mobile network") {
        return Some(call("carrier.network", json!({})));
    }
    if has("data") || has("plan") || has("usage") || has("bill") || has("renew") || lower.contains("my number")
        || lower.contains("joy wireless") || lower.contains("minutes") {
        return Some(call("carrier.plan", json!({})));
    }
    None
}

fn gb(mb: &Value) -> String { format!("{:.1} GB", mb.as_f64().unwrap_or(0.0) / 1024.0) }

fn plan_list(plans: &Value) -> String {
    plans.as_array().into_iter().flatten().map(|p| {
        let data = p["data_gb"].as_u64().map_or("unlimited data".to_string(), |g| format!("{g} GB"));
        format!("{} (${}/mo, {data})", p["name"].as_str().unwrap_or("?"), p["price_cents"].as_u64().unwrap_or(0) / 100)
    }).collect::<Vec<_>>().join(", ")
}

fn network_sentence(n: &Value) -> String {
    if n.is_null() { return String::new() }
    if n["registered"] != true { return "The phone isn't on a mobile network right now.".into() }
    let mut s = format!("On {}", n["operator"].as_str().unwrap_or("the network"));
    if let Some(t) = n["tech"].as_str() { s += &format!(" ({t})") }
    if let Some(sig) = n["signal"].as_u64() { s += &format!(", signal {sig}%") }
    match n["volte"].as_bool() { Some(true) => s += ", VoLTE on", Some(false) => s += ", VoLTE off", None => {} }
    s + "."
}

fn restart_note(p: &Value) -> &'static str {
    if p["restart_needed"] == true { " Restart the phone to finish." } else { "" }
}

fn summarize_carrier(name: &str, r: &Value) -> Option<String> {
    Some(match name {
        "carrier.plans" => format!("Joy Wireless plans: {}. Say \"activate Joy Plus\" (or Start, or Unlimited) to begin.", plan_list(r)),
        "carrier.plan" => {
            if let Some(e) = r["sim"]["error"].as_str() { return Some(format!("I couldn't read the SIM: {e}")) }
            if r["sim"]["present"] == false { return Some("There's no SIM card in the phone. Put your Joy Wireless SIM in and ask me again.".into()) }
            let line = &r["line"];
            if line.is_null() {
                return Some(format!("This SIM doesn't have Joy Wireless service yet. Plans: {}. Say \"activate Joy Plus\" to start.", plan_list(&r["plans"])));
            }
            let plan = &line["plan"];
            let mut s = format!("You're on {} (${}/mo), number {}.", plan["name"].as_str().unwrap_or("?"),
                plan["price_cents"].as_u64().unwrap_or(0) / 100, line["number"].as_str().unwrap_or("?"));
            let u = &r["usage"];
            if !u.is_null() {
                match u["data_cap_mb"].as_u64() {
                    Some(cap) => {
                        let left = cap.saturating_sub(u["data_used_mb"].as_u64().unwrap_or(0));
                        s += &format!(" You've used {} of {} data, {} left.", gb(&u["data_used_mb"]), gb(&json!(cap)), gb(&json!(left)));
                    }
                    None => s += &format!(" You've used {} of unlimited data.", gb(&u["data_used_mb"])),
                }
                s += &format!(" The plan renews {} ({} days).", u["cycle_ends"].as_str().unwrap_or("?"), u["days_left"]);
            } else if line["status"] != "active" {
                s += &format!(" The line is {}.", line["status"].as_str().unwrap_or("not active"));
            }
            let n = network_sentence(&r["network"]);
            if !n.is_empty() { s += " "; s += &n }
            s
        }
        "carrier.sim" => {
            let iccid = r["sim"]["iccid"].as_str().unwrap_or("(unreadable)");
            match r["line"]["plan"]["name"].as_str() {
                Some(p) => format!("SIM {iccid} has Joy Wireless service on {p}, number {}.", r["line"]["number"].as_str().unwrap_or("?")),
                None if r["sim"]["present"] == true => format!("SIM {iccid} is in the phone but doesn't have Joy Wireless service yet."),
                None => "There's no SIM card in the phone.".into(),
            }
        }
        "carrier.activate" => {
            let line = &r["line"];
            let mut s = format!("Welcome to Joy Wireless! You're on {}, and your number is {}.",
                line["plan"]["name"].as_str().unwrap_or("your plan"), line["number"].as_str().unwrap_or("?"));
            match r["profile"]["error"].as_str() {
                Some(e) => s += &format!(" I couldn't set up mobile data yet: {e}"),
                None => { s += " Mobile data and VoLTE are set up."; s += restart_note(&r["profile"]) }
            }
            s
        }
        "carrier.setup" => format!("Mobile data and VoLTE settings are on the modem.{}", restart_note(r)),
        "carrier.network" => network_sentence(r),
        _ => return None,
    })
}

fn summarize(call: &ToolCall, r: &Value) -> String {
    if let Some(e) = r.get("error").and_then(Value::as_str) {
        return format!("That didn't work: {e}");
    }
    if let Some(s) = summarize_carrier(&call.name, r) { return s }
    if let Some(s) = crate::apps::summarize(&call.name, r) { return s }
    match call.name.as_str() {
        "power.battery" => format!(
            "Battery is at {}%{}.",
            r["percent"],
            if r["charging"] == true { " and charging" } else { "" }
        ),
        "wifi.scan" => {
            let names: Vec<String> = r.as_array().into_iter().flatten()
                .map(|n| format!("{} ({}%)", n["ssid"].as_str().unwrap_or("?"), n["signal"]))
                .collect();
            format!("Nearby networks: {}.", names.join(", "))
        }
        "sms.inbox" => {
            let n = r.as_array().map_or(0, |a| a.len());
            let latest = r.as_array().and_then(|a| a.last())
                .map(|m| format!(" Latest from {}: \"{}\"", m["from"].as_str().unwrap_or("?"), m["body"].as_str().unwrap_or("")))
                .unwrap_or_default();
            format!("You have {n} message(s).{latest}")
        }
        "notify.list" => format!("You have {} notification(s).", r.as_array().map_or(0, |a| a.len())),
        _ => format!("Done: {}.", crate::tools::describe(call)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(t: &str) -> String { match parse(t) { Step::Call(c) => c.name, Step::Reply(_) => "reply".into() } }

    #[test]
    fn carrier_questions() {
        assert_eq!(name("how much data do I have left?"), "carrier.plan");
        assert_eq!(name("what plan am I on"), "carrier.plan");
        assert_eq!(name("when does my plan renew"), "carrier.plan");
        assert_eq!(name("what plans do you have"), "carrier.plans");
        assert_eq!(name("activate my sim"), "carrier.plans");
        assert_eq!(name("start service"), "carrier.plans");
        assert_eq!(name("what's my SIM number"), "carrier.sim");
        assert_eq!(name("is VoLTE on?"), "carrier.network");
        assert_eq!(name("fix my data"), "carrier.setup");
        assert_eq!(name("scan wifi"), "wifi.scan");
        match parse("activate Joy Plus") {
            Step::Call(c) => assert_eq!(c.args["plan"], "joy-plus"),
            s => panic!("{s:?}"),
        }
    }

    #[test]
    fn in_app_call_after_another_step() {
        let steps = plan("add mom 555 0100 to contacts and call mom on whatsapp");
        let names: Vec<_> = steps.iter().map(|s| match s { Step::Call(c) => c.name.clone(), _ => "reply".into() }).collect();
        assert_eq!(names, ["contacts.add", "store.run"]);
    }

    #[test]
    fn plan_summary() {
        let r = json!({
            "sim": { "present": true, "iccid": "89012601234567890121" },
            "line": { "number": "+15555550121", "status": "active", "plan": { "name": "Joy Plus", "price_cents": 3000 } },
            "usage": { "data_used_mb": 2170, "data_cap_mb": 20480, "cycle_ends": "2026-12-24", "days_left": 30 },
            "network": { "registered": true, "operator": "Joy Wireless", "tech": "LTE", "signal": 74, "volte": true },
        });
        let s = summarize_carrier("carrier.plan", &r).unwrap();
        assert_eq!(s, "You're on Joy Plus ($30/mo), number +15555550121. You've used 2.1 GB of 20.0 GB data, 17.9 GB left. \
                       The plan renews 2026-12-24 (30 days). On Joy Wireless (LTE), signal 74%, VoLTE on.");
    }
}
