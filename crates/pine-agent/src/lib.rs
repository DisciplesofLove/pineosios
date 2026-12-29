//! The PineOS agent: turns a user request into tool calls against the phone.
//!
//! * `AiBackend` decides the next step (call a tool, or reply). Backends:
//!   `LocalBackend` (offline rules, always available) and `RemoteBackend`
//!   (feature `remote`, any OpenAI-compatible chat API; the Joy/World AI
//!   adapter will slot in here once its API is known).
//! * `ToolHost` executes tools; the system daemon implements it.
//! * Tools that act on the outside world (calls, SMS) require the user's
//!   confirmation unless the policy allows them.

pub mod apps;
mod local;
pub mod mini;
pub mod stream;
#[cfg(feature = "remote")]
pub mod fallback;
#[cfg(feature = "remote")]
pub mod link;
#[cfg(feature = "remote")]
mod remote;
pub mod tools;

pub use local::LocalBackend;
#[cfg(feature = "remote")]
pub use fallback::Fallback;
#[cfg(feature = "remote")]
pub use remote::{discover_joy, is_joy_gateway, normalize_joy_url, RemoteBackend, JOY_DEFAULT_PORT};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The request being asked is a call to someone the phone knows (a contact,
/// or a number). Set by the system just before it asks; such a call can be
/// set up on the phone itself instead of waiting on the PC.
static QUICK_CALL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn set_quick_call(known: bool) { QUICK_CALL.store(known, std::sync::atomic::Ordering::Relaxed) }
pub(crate) fn quick_call() -> bool { QUICK_CALL.load(std::sync::atomic::Ordering::Relaxed) }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolCall { pub name: String, #[serde(default)] pub args: Value }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "role", rename_all = "lowercase")]
pub enum Msg {
    User { text: String },
    Assistant { text: String },
    /// A tool the agent called, and what came back.
    Tool { call: ToolCall, result: Value },
    /// What Joy remembers that bears on the next request (people, places,
    /// routines the owner told her). It comes just before that request.
    Known { text: String },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Step { Call(ToolCall), Reply(String) }

pub trait AiBackend: Send {
    fn name(&self) -> &str;
    fn next_step(&mut self, history: &[Msg], tools: &[tools::ToolSpec]) -> Result<Step, String>;
}

pub trait ToolHost {
    fn execute(&mut self, call: &ToolCall) -> Result<Value, String>;
    /// The host's own wording for a confirmation ("call Mom (+1 555 0100)").
    fn describe(&self, _call: &ToolCall) -> Option<String> { None }
    /// A call that needs the owner's OK even though its tool usually doesn't,
    /// like a tap on a "Send" or "Pay" button inside another app.
    fn needs_ok(&self, _call: &ToolCall) -> bool { false }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Outcome {
    Reply { text: String, actions: Vec<ToolCall> },
    /// The agent wants to do something sensitive; ask the user, then call
    /// `Agent::confirm`.
    NeedsConfirmation { call: ToolCall, prompt: String },
}

fn cap(s: &str) -> String { let mut c = s.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() }

pub struct Agent {
    backend: Box<dyn AiBackend>,
    history: Vec<Msg>,
    pending: Option<ToolCall>,
    pub auto_approve: bool,
    pub max_steps: usize,
}

impl Agent {
    pub fn new(backend: Box<dyn AiBackend>) -> Self {
        // Long jobs in other apps (open, read the screen, tap, type) take more steps.
        Agent { backend, history: Vec::new(), pending: None, auto_approve: false, max_steps: 16 }
    }

    /// An action is waiting for the owner's yes or no.
    pub fn waiting(&self) -> bool { self.pending.is_some() }

    pub fn backend_name(&self) -> &str { self.backend.name() }

    pub fn ask(&mut self, text: &str, host: &mut dyn ToolHost) -> Result<Outcome, String> {
        self.ask_knowing(text, "", host)
    }

    /// `ask`, with what Joy remembers that bears on it (see [`Msg::Known`]).
    pub fn ask_knowing(&mut self, text: &str, known: &str, host: &mut dyn ToolHost) -> Result<Outcome, String> {
        self.pending = None;
        // Only the newest memory note is kept: older ones are stale and cost tokens.
        self.history.retain(|m| !matches!(m, Msg::Known { .. }));
        if !known.trim().is_empty() { self.history.push(Msg::Known { text: known.trim().into() }) }
        self.history.push(Msg::User { text: text.into() });
        // Keep the conversation from growing without end: drop the oldest
        // requests whole (a request, the tools it used and the answer).
        if self.history.len() > 80 {
            let from = self.history.len() - 60;
            if let Some(cut) = self.history[from..].iter().position(|m| matches!(m, Msg::User { .. } | Msg::Known { .. })) {
                self.history.drain(..from + cut);
            }
        }
        self.run(host)
    }

    /// Answer a `NeedsConfirmation`. `approve == false` cancels the action.
    pub fn confirm(&mut self, approve: bool, host: &mut dyn ToolHost) -> Result<Outcome, String> {
        let call = self.pending.take().ok_or("nothing waiting for confirmation")?;
        if !approve {
            let text = format!("OK, I won't {}.", tools::describe(&call));
            self.history.push(Msg::Assistant { text: text.clone() });
            return Ok(Outcome::Reply { text, actions: vec![] });
        }
        let result = host.execute(&call).unwrap_or_else(|e| serde_json::json!({ "error": e }));
        self.history.push(Msg::Tool { call, result });
        self.run(host)
    }

    /// The owner pressed Stop: say what was already done, and start nothing more.
    fn stopped(&mut self, actions: Vec<ToolCall>) -> Outcome {
        let done: Vec<String> = actions.iter().filter(|c| !tools::looks_only(&c.name)).map(tools::describe).collect();
        let text = if done.is_empty() { "Stopped. I hadn't done anything yet.".to_string() }
            else if done.len() == 1 { format!("Stopped. One thing was already done ({}); nothing else was started. It's under What Joy did in Settings.", done[0]) }
            else { format!("Stopped. These were already done: {}. Nothing else was started. They're under What Joy did in Settings.", done.join("; ")) };
        self.history.push(Msg::Assistant { text: text.clone() });
        Outcome::Reply { text, actions }
    }

    fn run(&mut self, host: &mut dyn ToolHost) -> Result<Outcome, String> {
        let specs = tools::catalog();
        let mut actions = Vec::new();
        for _ in 0..self.max_steps {
            if stream::stopped() { return Ok(self.stopped(actions)) }
            let step = self.backend.next_step(&self.history, &specs);
            stream::mark(self.backend.name());
            // Stopped while the answer was on its way: nothing more is started.
            if stream::stopped() && step.is_ok() { return Ok(self.stopped(actions)) }
            match step? {
                Step::Reply(text) => {
                    self.history.push(Msg::Assistant { text: text.clone() });
                    return Ok(Outcome::Reply { text, actions });
                }
                Step::Call(call) => {
                    let spec = specs.iter().find(|s| s.name == call.name)
                        .ok_or_else(|| format!("unknown tool '{}'", call.name))?;
                    if (spec.sensitive || host.needs_ok(&call)) && !self.auto_approve {
                        let prompt = match call.name.as_str() {
                            // A plan reads as a list with its own question.
                            "plan.show" => tools::describe(&call),
                            _ => format!("Should I {}?", host.describe(&call).unwrap_or_else(|| tools::describe(&call))),
                        };
                        self.pending = Some(call.clone());
                        return Ok(Outcome::NeedsConfirmation { call, prompt });
                    }
                    // The owner follows along: each thing Joy does is shown as it starts.
                    if !tools::looks_only(&call.name) { stream::step(&cap(&host.describe(&call).unwrap_or_else(|| tools::describe(&call)))) }
                    let result = host.execute(&call).unwrap_or_else(|e| serde_json::json!({ "error": e }));
                    stream::mark(&call.name);
                    actions.push(call.clone());
                    self.history.push(Msg::Tool { call, result });
                }
            }
        }
        Err("agent gave up after too many steps".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct FakeHost(Vec<ToolCall>);
    impl ToolHost for FakeHost {
        fn execute(&mut self, call: &ToolCall) -> Result<Value, String> {
            self.0.push(call.clone());
            Ok(match call.name.as_str() {
                "power.battery" => json!({ "percent": 50, "charging": true }),
                _ => json!({ "ok": true }),
            })
        }
    }

    #[test]
    fn reads_battery_without_confirmation() {
        let mut a = Agent::new(Box::new(LocalBackend));
        let mut h = FakeHost(vec![]);
        match a.ask("how is my battery?", &mut h).unwrap() {
            Outcome::Reply { text, .. } => assert!(text.contains("50%"), "{text}"),
            o => panic!("{o:?}"),
        }
        assert_eq!(h.0.len(), 1);
    }

    #[test]
    fn sms_requires_confirmation() {
        let mut a = Agent::new(Box::new(LocalBackend));
        let mut h = FakeHost(vec![]);
        let o = a.ask("text +15551234 running late", &mut h).unwrap();
        assert!(matches!(o, Outcome::NeedsConfirmation { .. }));
        assert!(h.0.is_empty(), "nothing sent before approval");
        a.confirm(true, &mut h).unwrap();
        assert_eq!(h.0[0].name, "sms.send");
        assert_eq!(h.0[0].args["body"], "running late");
    }

    #[test]
    fn several_things_in_one_request() {
        let mut a = Agent::new(Box::new(LocalBackend));
        let mut h = FakeHost(vec![]);
        // The text needs a yes; the battery check before it just happens.
        let o = a.ask("how's my battery and text +15551234 on my way", &mut h).unwrap();
        assert!(matches!(o, Outcome::NeedsConfirmation { .. }), "{o:?}");
        assert_eq!(h.0.len(), 1);
        match a.confirm(true, &mut h).unwrap() {
            Outcome::Reply { text, .. } => assert!(text.contains("50%") && text.contains("text +15551234"), "{text}"),
            o => panic!("{o:?}"),
        }
        assert_eq!(h.0.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["power.battery", "sms.send"]);
    }

    #[test]
    fn declined_action_is_not_run() {
        let mut a = Agent::new(Box::new(LocalBackend));
        let mut h = FakeHost(vec![]);
        a.ask("call 911", &mut h).unwrap();
        a.confirm(false, &mut h).unwrap();
        assert!(h.0.is_empty());
    }
}
