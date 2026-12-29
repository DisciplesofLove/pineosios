//! Joy mini: the small tuned model on the phone.
//!
//! The phone's simple rules know a handful of ways of asking for a timer or
//! the weather. Joy mini is the phone's own language model after a short
//! tuning run on Joy's tool calls (tools/joy-mini): it reads a short request
//! in any wording and answers with one line of JSON, either a phone tool to
//! run or "this one is for the PC". It never talks to the owner itself and
//! it never gets to run anything that needs a "Yes, do it".
//!
//! What it was taught lives in `mini/templates.json`. The prompt head here is
//! read from that same file, so the phone asks exactly the way the model was
//! trained.
use crate::{tools::ToolSpec, ToolCall};
use serde_json::Value;

const TEMPLATES: &str = include_str!("../mini/templates.json");

/// The only tools Joy mini may run: ones the phone can do alone, that change
/// nothing outside the phone and need no OK. A call, a text, another app or
/// anything paid is never on this list, whatever the model writes.
pub const TOOLS: [&str; 9] = ["clock.timer", "clock.alarm", "clock.list", "clock.stopwatch", "power.battery", "calc.eval", "weather.now", "memory.remember", "memory.here"];

/// What Joy mini decided.
#[derive(Debug, Clone, PartialEq)]
pub enum Mini {
    /// Run this tool on the phone.
    Call(ToolCall),
    /// Not a phone job: hand it to the PC or the cloud.
    Pc,
}

fn head() -> String {
    serde_json::from_str::<Value>(TEMPLATES).ok().and_then(|v| v["head"].as_str().map(String::from)).unwrap_or_default()
}

/// The exact text given to the model: the head it was trained with, the
/// request on one line, and "Joy:" for it to finish.
pub fn prompt(request: &str) -> String {
    let one_line: String = request.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{}Owner: {}\nJoy:", head(), one_line.chars().take(300).collect::<String>())
}

/// Read the model's answer. Anything that isn't exactly a known, safe tool
/// with arguments that tool takes is thrown away (`None`), and the request
/// goes on to the PC as if the model had not been asked.
pub fn parse(output: &str, tools: &[ToolSpec]) -> Option<Mini> {
    let line = output.lines().map(str::trim).find(|l| !l.is_empty())?;
    let line = line.strip_prefix("Joy:").unwrap_or(line).trim();
    let (from, to) = (line.find('{')?, line.rfind('}')?);
    let v: Value = serde_json::from_str(line.get(from..=to)?).ok()?;
    let o = v.as_object()?;
    if o.contains_key("pc") { return (o.len() == 1).then_some(Mini::Pc) }
    let name = o.get("tool")?.as_str()?;
    if o.keys().any(|k| k != "tool" && k != "args") || !TOOLS.contains(&name) { return None }
    let spec = tools.iter().find(|t| t.name == name && !t.sensitive)?;
    let empty = serde_json::Map::new();
    let args = match o.get("args") { None | Some(Value::Null) => &empty, Some(a) => a.as_object()? };
    let known = spec.parameters["properties"].as_object()?;
    // Every argument is one the tool takes, and a short plain string.
    for (k, a) in args {
        if !known.contains_key(k) || !a.as_str().is_some_and(|s| !s.trim().is_empty() && s.len() <= 200) { return None }
    }
    let required = spec.parameters["required"].as_array().map(|r| r.iter().filter_map(Value::as_str).collect::<Vec<_>>()).unwrap_or_default();
    if required.iter().any(|r| !args.contains_key(*r)) { return None }
    Some(Mini::Call(ToolCall { name: name.into(), args: Value::Object(args.clone()) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tools() -> Vec<ToolSpec> { let mut t = crate::tools::catalog(); t.extend(crate::apps::tools()); t }

    #[test]
    fn the_prompt_is_the_trained_one() {
        assert_eq!(prompt("set a timer\n for  5 minutes"), "Turn the owner's request into one line of JSON for Joy's phone.\nOwner: set a timer for 5 minutes\nJoy:");
    }

    #[test]
    fn reads_a_tool_call() {
        let got = parse(" {\"tool\":\"clock.timer\",\"args\":{\"duration\":\"5 minutes\"}}\nOwner: next", &tools());
        assert_eq!(got, Some(Mini::Call(ToolCall { name: "clock.timer".into(), args: json!({ "duration": "5 minutes" }) })));
        assert_eq!(parse("Joy: {\"tool\":\"power.battery\",\"args\":{}}", &tools()), Some(Mini::Call(ToolCall { name: "power.battery".into(), args: json!({}) })));
        assert_eq!(parse("{\"tool\":\"weather.now\"}", &tools()), Some(Mini::Call(ToolCall { name: "weather.now".into(), args: json!({}) })));
        assert_eq!(parse("{\"pc\":1}", &tools()), Some(Mini::Pc));
    }

    #[test]
    fn anything_else_is_thrown_away() {
        let t = tools();
        // Needs the owner's OK, or reaches outside the phone: never from Joy mini.
        assert_eq!(parse("{\"tool\":\"sms.send\",\"args\":{\"to\":\"Mom\",\"body\":\"hi\"}}", &t), None);
        assert_eq!(parse("{\"tool\":\"phone.dial\",\"args\":{\"number\":\"911\"}}", &t), None);
        assert_eq!(parse("{\"tool\":\"wifi.connect\",\"args\":{\"ssid\":\"x\"}}", &t), None);
        assert_eq!(parse("{\"tool\":\"carrier.activate\",\"args\":{\"plan\":\"joy\"}}", &t), None);
        // Made-up tools and arguments, missing ones, and non-text values.
        assert_eq!(parse("{\"tool\":\"clock.explode\",\"args\":{}}", &t), None);
        assert_eq!(parse("{\"tool\":\"clock.timer\",\"args\":{\"duration\":\"5 minutes\",\"shell\":\"rm\"}}", &t), None);
        assert_eq!(parse("{\"tool\":\"clock.timer\",\"args\":{}}", &t), None);
        assert_eq!(parse("{\"tool\":\"clock.timer\",\"args\":{\"duration\":5}}", &t), None);
        assert_eq!(parse("{\"tool\":\"clock.timer\",\"args\":{\"duration\":\"5 minutes\"},\"then\":\"x\"}", &t), None);
        assert_eq!(parse("{\"pc\":1,\"tool\":\"clock.list\"}", &t), None);
        // Chatter instead of JSON.
        assert_eq!(parse("Sure! I set a timer.", &t), None);
        assert_eq!(parse("", &t), None);
    }

    /// The teaching file only uses real tools from Joy mini's list, with
    /// arguments those tools take, so a model trained on it can pass `parse`.
    #[test]
    fn the_teaching_file_matches_the_phone() {
        let v: Value = serde_json::from_str(TEMPLATES).unwrap();
        let t = tools();
        let slots = v["slots"].as_object().unwrap();
        let mut taught = 0;
        for intent in v["intents"].as_array().unwrap() {
            assert!(!intent["say"].as_array().unwrap().is_empty());
            for say in intent["say"].as_array().unwrap() {
                // Every {slot} in a way of asking has values.
                for part in say.as_str().unwrap().split('{').skip(1) {
                    let slot = part.split('}').next().unwrap();
                    assert!(slots.contains_key(slot), "no slot {slot}");
                }
            }
            if intent.get("pc").is_some() { continue }
            // Filled with a sample value, the answer it teaches is one `parse` accepts.
            let filled = serde_json::to_string(&json!({ "tool": intent["tool"], "args": intent["args"] })).unwrap();
            let filled = slots.iter().fold(filled, |s, (k, vals)| s.replace(&format!("{{{k}}}"), vals[0].as_str().unwrap()));
            assert!(matches!(parse(&filled, &t), Some(Mini::Call(_))), "{filled}");
            taught += 1;
        }
        assert!(taught >= 10);
        // The freshly worded scoring requests ask for answers the phone accepts too.
        for f in v["fresh"].as_array().unwrap() {
            if f.get("pc").is_some() { continue }
            let want = serde_json::to_string(&json!({ "tool": f["tool"], "args": f["args"] })).unwrap();
            assert!(matches!(parse(&want, &t), Some(Mini::Call(_))), "{want}");
        }
    }
}
