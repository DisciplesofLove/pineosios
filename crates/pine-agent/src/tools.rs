use crate::ToolCall;
use serde::Serialize;
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize)]
pub struct ToolSpec {
    pub name: &'static str,
    pub description: &'static str,
    /// JSON Schema for the arguments.
    pub parameters: Value,
    /// Acts on the outside world; needs the user's OK.
    pub sensitive: bool,
}

fn obj(props: Value, required: &[&str]) -> Value {
    json!({ "type": "object", "properties": props, "required": required })
}

pub fn catalog() -> Vec<ToolSpec> {
    let s = json!({ "type": "string" });
    vec![
        ToolSpec { name: "phone.dial", description: "Place a voice call", parameters: obj(json!({ "number": s }), &["number"]), sensitive: true },
        ToolSpec { name: "phone.hangup", description: "End the current call", parameters: obj(json!({}), &[]), sensitive: false },
        ToolSpec { name: "sms.send", description: "Send a text message", parameters: obj(json!({ "to": s, "body": s }), &["to", "body"]), sensitive: true },
        ToolSpec { name: "sms.inbox", description: "List received text messages", parameters: obj(json!({}), &[]), sensitive: false },
        ToolSpec { name: "wifi.scan", description: "List nearby Wi-Fi networks", parameters: obj(json!({}), &[]), sensitive: false },
        ToolSpec { name: "wifi.connect", description: "Join a Wi-Fi network", parameters: obj(json!({ "ssid": s, "psk": s }), &["ssid"]), sensitive: false },
        ToolSpec { name: "power.battery", description: "Battery level and charging state", parameters: obj(json!({}), &[]), sensitive: false },
        ToolSpec { name: "notify.post", description: "Show a notification / reminder", parameters: obj(json!({ "title": s, "body": s }), &["title"]), sensitive: false },
        ToolSpec { name: "notify.list", description: "List current notifications", parameters: obj(json!({}), &[]), sensitive: false },
        // Joy Wireless (crates/joy-wireless).
        ToolSpec { name: "carrier.plan", description: "The user's Joy Wireless phone plan: plan name, phone number, data used and left this cycle, minutes, texts, renewal date, signal and VoLTE. Use for any question about data, plan, bill cycle or service", parameters: obj(json!({}), &[]), sensitive: false },
        ToolSpec { name: "carrier.plans", description: "Joy Wireless plans the user can pick, with prices", parameters: obj(json!({}), &[]), sensitive: false },
        ToolSpec { name: "carrier.sim", description: "Read the SIM card (its ICCID number) and whether it has Joy Wireless service", parameters: obj(json!({}), &[]), sensitive: false },
        ToolSpec { name: "carrier.activate", description: "Start Joy Wireless service on the SIM with a plan (this starts a paid plan)", parameters: obj(json!({ "plan": { "type": "string", "description": "plan id or name: joy-start, joy-plus, joy-unlimited" }, "iccid": { "type": "string", "description": "SIM number, only if the user typed one" }, "zip": { "type": "string", "description": "ZIP code for a local number" } }), &["plan"]), sensitive: true },
        ToolSpec { name: "carrier.setup", description: "Apply Joy Wireless mobile data (APN) and VoLTE settings to the modem; use when data or calls don't work", parameters: obj(json!({}), &[]), sensitive: false },
        // The phone link (link.rs): JoyCreate on the owner's PC.
        ToolSpec { name: "pc.look", description: "Look something up in JoyCreate on the owner's PC with one of its look-only actions: crm_find {query} (search the CRM's people), crm_contact {contact} (everything about one person: details, deals, follow-ups, the latest calls with transcripts and messages), crm_calls {contact}, crm_inbox, crm_followups, crm_brief, crm_deals, phone_status. Use for questions about the owner's customers, leads and business", parameters: obj(json!({ "action": s, "args": { "type": "object" } }), &["action"]), sensitive: false },
        ToolSpec { name: "pc.do", description: "Hand a job to the owner's PC, where Joy can use the desktop: write and send email, reschedule or book meetings, make documents, slides, sites, images or videos, research on the web, work with files and apps on the PC. Use it whenever the request needs the computer or more than a quick answer; describe the whole job in job, in the owner's words. The PC asks the owner before anything is sent or anyone is called. Then tell the owner briefly that you're doing it on their PC", parameters: obj(json!({ "job": s }), &["job"]), sensitive: false },
        ToolSpec { name: "log.list", description: "The phone's call and text log, newest first (kind: sms, call or transcript; number narrows it)", parameters: obj(json!({ "kind": s, "number": s }), &[]), sensitive: false },
        ToolSpec { name: "log.transcript", description: "Keep what was said on a phone call (the most recent call unless number is given), so it reaches the CRM", parameters: obj(json!({ "text": s, "number": s, "summary": s }), &["text"]), sensitive: false },
        ToolSpec { name: "phone.answer", description: "Pick up the call that is ringing now", parameters: obj(json!({}), &[]), sensitive: true },
        ToolSpec { name: "phone.calls", description: "The calls going on now (ringing, active, held) with who is calling", parameters: obj(json!({}), &[]), sensitive: false },
        ToolSpec { name: "location.get", description: "Where the phone is now, from its GPS (latitude, longitude, accuracy in metres)", parameters: obj(json!({}), &[]), sensitive: false },
        ToolSpec { name: "carrier.network", description: "Mobile network status: operator, signal, LTE, VoLTE", parameters: obj(json!({}), &[]), sensitive: false },
    ]
    .into_iter()
    // Built-in apps (crates/pine-apps): notes, clock, calendar, contacts, calculator, weather, browser, files.
    .chain(crate::apps::tools())
    .collect()
}

/// Human wording for a tool call, used in confirmation prompts.
pub fn describe(c: &ToolCall) -> String {
    let a = |k: &str| c.args.get(k).and_then(Value::as_str).unwrap_or("?").to_string();
    match c.name.as_str() {
        "phone.dial" => format!("call {}", a("number")),
        "sms.send" => format!("text {} \"{}\"", a("to"), a("body")),
        "phone.answer" => "answer the call that is ringing".to_string(),
        "wifi.connect" => format!("join Wi-Fi {}", a("ssid")),
        "notify.post" => format!("set a reminder: {}", a("body")),
        "carrier.activate" => format!("start Joy Wireless on this SIM with the {} plan", a("plan")),
        _ if crate::apps::describe(c).is_some() => crate::apps::describe(c).unwrap(),
        other => format!("run {other}"),
    }
}
