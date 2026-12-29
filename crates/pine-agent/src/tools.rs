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
        ToolSpec { name: "phone.dial", description: "Place a voice call for the owner, who does the talking. `number`: a contact's name or a phone number. For a business you found, also give its `name`. `about`: what the owner wants to ask or say on the call, in a few words; it is shown on the call screen as a reminder.", parameters: obj(json!({ "number": s, "name": s, "about": s }), &["number"]), sensitive: true },
        ToolSpec { name: "maps.go", description: "Start directions in the phone's maps app. `to`: 'home', a place the owner saved, a person's home when you know its address (give the address), or any address or business name.", parameters: obj(json!({ "to": s }), &["to"]), sensitive: false },
        ToolSpec { name: "sms.send_photo", description: "Text the newest picture in the phone's photos (the one the owner just took) to someone, with optional words. Use it for 'send the picture I just took to Eli'.", parameters: obj(json!({ "to": s, "body": s }), &["to"]), sensitive: true },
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
        ToolSpec { name: "carrier.activate", description: "Start Joy Wireless service on the SIM with a plan (this starts a paid plan)", parameters: obj(json!({ "plan": { "type": "string", "description": "plan id or name: joy-lite (3 GB, $15), joy (10 GB, $25), joy-data (5 GB data only, $15)" }, "iccid": { "type": "string", "description": "SIM number, only if the user typed one" }, "zip": { "type": "string", "description": "ZIP code for a local number" } }), &["plan"]), sensitive: true },
        ToolSpec { name: "carrier.setup", description: "Apply Joy Wireless mobile data (APN) and VoLTE settings to the modem; use when data or calls don't work", parameters: obj(json!({}), &[]), sensitive: false },
        // The phone link (link.rs): JoyCreate on the owner's PC.
        ToolSpec { name: "pc.look", description: "Look something up in JoyCreate on the owner's PC with one of its look-only actions: crm_find {query} (search the CRM's people), crm_contact {contact} (everything about one person: details, deals, follow-ups, the latest calls with transcripts and messages), crm_calls {contact}, crm_inbox, crm_followups, crm_brief, crm_deals, phone_status. Use for questions about the owner's customers, leads and business", parameters: obj(json!({ "action": s, "args": { "type": "object" } }), &["action"]), sensitive: false },
        ToolSpec { name: "pc.do", description: "Hand a job to the owner's PC, where Joy can use the desktop: write and send email, reschedule or book meetings, make documents, slides, sites, images or videos, build an app in App Builder (it then shows up in the Joy Store on this phone), research on the web, work with files and apps on the PC. Use it whenever the request needs the computer or more than a quick answer; describe the whole job in job, in the owner's words. The PC asks the owner before anything is sent or anyone is called. Then tell the owner briefly that you're doing it on their PC", parameters: obj(json!({ "job": s }), &["job"]), sensitive: false },
        // Saved while the PC was out of reach (crates/pineos later.rs). Only the phone's
        // offline side saves (fallback.rs); `later.save` is never offered to a model.
        ToolSpec { name: "later.save", description: "Keep a request to do when the PC can be reached again", parameters: obj(json!({ "text": s }), &["text"]), sensitive: false },
        ToolSpec { name: "later.list", description: "The requests the phone saved while the PC couldn't be reached and hasn't done yet. The phone does them by itself: never do one from this list unless the owner asks", parameters: obj(json!({}), &[]), sensitive: false },
        ToolSpec { name: "later.drop", description: "Take a saved request off that list so it isn't done: its id, or all=true for every one", parameters: obj(json!({ "id": { "type": "integer" }, "all": { "type": "boolean" } }), &[]), sensitive: false },
        ToolSpec { name: "log.list", description: "The phone's call and text log, newest first (kind: sms, call or transcript; number narrows it)", parameters: obj(json!({ "kind": s, "number": s }), &[]), sensitive: false },
        ToolSpec { name: "log.transcript", description: "Keep what was said on a phone call (the most recent call unless number is given), so it reaches the CRM", parameters: obj(json!({ "text": s, "number": s, "summary": s }), &["text"]), sensitive: false },
        ToolSpec { name: "phone.answer", description: "Pick up the call that is ringing now", parameters: obj(json!({}), &[]), sensitive: true },
        ToolSpec { name: "phone.calls", description: "The calls going on now (ringing, active, held) with who is calling", parameters: obj(json!({}), &[]), sensitive: false },
        ToolSpec { name: "location.get", description: "Where the phone is now, from its GPS (latitude, longitude, accuracy in metres)", parameters: obj(json!({}), &[]), sensitive: false },
        ToolSpec { name: "carrier.network", description: "Mobile network status: operator, signal, LTE, VoLTE", parameters: obj(json!({}), &[]), sensitive: false },
        ToolSpec { name: "carrier.topup", description: "Buy extra high-speed data for this Joy Wireless cycle (a paid add-on, $4 per GB)", parameters: obj(json!({ "gb": { "type": "integer", "description": "how many GB, 1 to 20" } }), &["gb"]), sensitive: true },
        ToolSpec { name: "carrier.change", description: "Move the Joy Wireless line to another plan (changes the monthly price); see carrier.plans for the choices", parameters: obj(json!({ "plan": { "type": "string", "description": "plan id or name" } }), &["plan"]), sensitive: true },
        // A plan the owner sees before a long job (the phone asks "Go ahead?").
        ToolSpec { name: "plan.show", description: "Show the owner your plan before a long job (three or more steps, or anything inside another app) and wait for their go. steps: one short step per line, in order", parameters: obj(json!({ "title": { "type": "string", "description": "the job in a few words" }, "steps": { "type": "string", "description": "one step per line" } }), &["steps"]), sensitive: true },
        // Joy inside the phone's other apps (Android): read what's on screen, tap, type.
        ToolSpec { name: "screen.read", description: "Read the app that is on screen now: its name and every item, numbered, with which ones can be tapped or typed in. Open the app first (store.launch). Works only in apps the owner let Joy use", parameters: obj(json!({}), &[]), sensitive: false },
        ToolSpec { name: "screen.tap", description: "Tap an item on screen, by its number from the latest screen.read (or its exact words). Read the screen again after, to see what changed", parameters: obj(json!({ "item": { "type": "integer" }, "text": s }), &[]), sensitive: false },
        ToolSpec { name: "screen.type", description: "Type text into a box on screen (item number from screen.read; omit for the box that has the cursor)", parameters: obj(json!({ "text": s, "item": { "type": "integer" } }), &["text"]), sensitive: false },
        ToolSpec { name: "screen.scroll", description: "Scroll the screen: down (more below) or up", parameters: obj(json!({ "direction": s }), &[]), sensitive: false },
        ToolSpec { name: "screen.back", description: "Press Back", parameters: obj(json!({}), &[]), sensitive: false },
        ToolSpec { name: "hands.allow", description: "Let Joy read and tap in one of the phone's apps from now on (the owner says yes first)", parameters: obj(json!({ "app": s }), &["app"]), sensitive: true },
        ToolSpec { name: "hands.list", description: "The apps Joy may read and tap in, and whether the phone's accessibility switch for Joy is on", parameters: obj(json!({}), &[]), sensitive: false },
        ToolSpec { name: "hands.setup", description: "Open the phone's settings screen where the owner turns on Joy in other apps (needed once, before screen.* tools work)", parameters: obj(json!({}), &[]), sensitive: false },
        ToolSpec { name: "hands.forbid", description: "Stop Joy from reading and tapping in an app", parameters: obj(json!({ "app": s }), &["app"]), sensitive: false },
        // What Joy remembers (kept on the phone only).
        ToolSpec { name: "memory.remember", description: "Remember something the owner tells you about themselves, a person, a place or a habit, to use later. kind: me, person, place or routine. name: who or what it's about (Mom, home, gym). fact: the thing to remember, in a short sentence", parameters: obj(json!({ "kind": s, "name": s, "fact": s }), &["name", "fact"]), sensitive: false },
        ToolSpec { name: "memory.here", description: "Remember where the phone is now as a named place (home, work, gym), so 'when I get home' routines and directions work", parameters: obj(json!({ "name": s }), &["name"]), sensitive: false },
        ToolSpec { name: "memory.recall", description: "What you remember about someone or something (empty query lists everything)", parameters: obj(json!({ "query": s }), &[]), sensitive: false },
        ToolSpec { name: "memory.forget", description: "Forget what you remember about someone or something, or one fact by id", parameters: obj(json!({ "query": s, "id": { "type": "integer" } }), &[]), sensitive: false },
        // Things Joy does on her own, when the owner set them up.
        ToolSpec { name: "routines.add", description: "Set up something to do on its own. when: a time ('every day 7am', 'weekdays 8:30am', 'every friday 5pm', 'tomorrow 9am'), a place ('when I get home', 'when I leave work'), a message ('when Mom texts'), or words the owner will say ('when I say heading home'). do: what to do then, as the owner would ask you", parameters: obj(json!({ "when": s, "do": s, "name": { "type": "string", "description": "a short name, optional" } }), &["when", "do"]), sensitive: false },
        ToolSpec { name: "routines.list", description: "The routines and skills the owner set up", parameters: obj(json!({}), &[]), sensitive: false },
        ToolSpec { name: "routines.remove", description: "Delete a routine or skill by name or id", parameters: obj(json!({ "name": s, "id": { "type": "integer" } }), &[]), sensitive: false },
        ToolSpec { name: "routines.pause", description: "Pause a routine (on=false) or turn it back on (on=true)", parameters: obj(json!({ "name": s, "id": { "type": "integer" }, "on": { "type": "boolean" } }), &[]), sensitive: false },
        // Autopilot (crates/pineos/src/autopilot.rs).
        ToolSpec { name: "autopilot.on", description: "Turn on autopilot: Joy answers the owner's calls, texts and email by herself until it's turned off. Only when the owner asks for it. until: when to stop, in the owner's words ('2 hours', '5pm', 'tonight'), empty for until they turn it off. note: what people may be told about why the owner can't answer ('driving', 'in a meeting'), only if the owner said it", parameters: obj(json!({ "until": s, "note": s }), &[]), sensitive: true },
        ToolSpec { name: "autopilot.off", description: "Turn off autopilot, and report what Joy answered while it was on", parameters: obj(json!({}), &[]), sensitive: false },
        ToolSpec { name: "autopilot.status", description: "Whether autopilot is on, and what Joy answered or left for the owner", parameters: obj(json!({}), &[]), sensitive: false },
    ]
    .into_iter()
    // Built-in apps (crates/pine-apps): notes, clock, calendar, contacts, calculator, weather, browser, files.
    .chain(crate::apps::tools())
    .collect()
}

/// Tools that only read or look: not a step worth showing or listing.
pub fn looks_only(tool: &str) -> bool {
    let m = tool.rsplit('.').next().unwrap_or("");
    matches!(m, "list" | "search" | "find" | "read" | "now" | "today" | "upcoming" | "catalog" | "inbox" | "scan"
        | "battery" | "eval" | "calls" | "get" | "plan" | "plans" | "sim" | "network" | "transcript" | "look" | "state"
        | "recall" | "show" | "status" | "setup" | "scroll" | "back")
}

/// Human wording for a tool call, used in confirmation prompts.
pub fn describe(c: &ToolCall) -> String {
    let a = |k: &str| c.args.get(k).and_then(Value::as_str).unwrap_or("?").to_string();
    match c.name.as_str() {
        "phone.dial" => match c.args.get("name").and_then(Value::as_str).filter(|n| !n.trim().is_empty() && *n != a("number")) {
            Some(name) => format!("call {name} ({})", a("number")),
            None => format!("call {}", a("number")),
        },
        "maps.go" => format!("start directions to {}", a("to")),
        "sms.send_photo" => format!("text {} the picture you just took", a("to")),
        "sms.send" => format!("text {} \"{}\"", a("to"), a("body")),
        "phone.answer" => "answer the call that is ringing".to_string(),
        "wifi.connect" => format!("join Wi-Fi {}", a("ssid")),
        "notify.post" => format!("set a reminder: {}", a("body")),
        "carrier.activate" => format!("start Joy Wireless on this SIM with the {} plan", a("plan")),
        "carrier.topup" => {
            let gb = c.args.get("gb").and_then(|g| g.as_u64().or_else(|| g.as_str().and_then(|s| s.trim().trim_end_matches("GB").trim().parse().ok()))).unwrap_or(0);
            format!("buy {gb} GB of extra data for ${} on Joy Wireless", gb * 4)
        }
        "carrier.change" => format!("move your Joy Wireless line to the {} plan", a("plan")),
        "autopilot.on" => {
            let s = |k: &str| c.args.get(k).and_then(Value::as_str).map(str::trim).filter(|v| !v.is_empty());
            let until = s("until").map(|u| if u.starts_with(|c: char| c.is_ascii_digit()) && !u.contains("am") && !u.contains("pm") && !u.contains(':') { format!(" for {u}") } else { format!(" until {}", u.trim_start_matches("until ")) }).unwrap_or_else(|| " until you turn it off".into());
            format!("turn on autopilot{until}, and answer your calls, texts and email without asking you each time{}", s("note").map(|n| format!(" (people will be told \"{n}\")")).unwrap_or_default())
        }
        "hands.allow" => format!("let Joy read and tap in {} for you from now on", a("app")),
        "screen.tap" => match c.args.get("text").and_then(Value::as_str) {
            Some(t) => format!("tap \"{t}\""),
            None => format!("tap item {}", c.args.get("item").map(|v| v.to_string()).unwrap_or("?".into())),
        },
        "plan.show" => {
            let steps: Vec<String> = plan_steps(&c.args).iter().enumerate().map(|(i, s)| format!("{}. {s}", i + 1)).collect();
            let title = c.args.get("title").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty());
            format!("{}\n{}\nGo ahead?", title.map(|t| format!("Here's my plan for {t}:")).unwrap_or_else(|| "Here's my plan:".into()), steps.join("\n"))
        }
        _ if crate::apps::describe(c).is_some() => crate::apps::describe(c).unwrap(),
        other => format!("run {other}"),
    }
}

/// The steps of a `plan.show` call, one per line or as a list, without
/// numbers or bullets the model put in front.
pub fn plan_steps(args: &Value) -> Vec<String> {
    let lines: Vec<String> = match args.get("steps") {
        Some(Value::Array(a)) => a.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
        Some(Value::String(s)) => s.lines().map(String::from).collect(),
        _ => vec![],
    };
    lines.iter().map(|l| l.trim().trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | ')' | '-' | '*' | '•')).trim().to_string())
        .filter(|l| !l.is_empty()).take(12).collect()
}
