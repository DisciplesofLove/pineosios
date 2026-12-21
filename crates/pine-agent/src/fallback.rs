//! Joy when the PC can't be reached.
//!
//! `Fallback` asks JoyCreate on the owner's PC first. When the PC can't be
//! reached (no signal, PC off, JoyCreate closed, the away-from-home link
//! down), it answers with the phone's offline assistant instead of failing,
//! says so once, and says plainly when a request needs the PC. Its `name()`
//! is "local" while offline, so the status bar shows "Offline AI".
//!
//! When the PC answers but the AI account behind it is out of credit, it
//! does the same, but says so ("out of credit", not "can't reach your PC"),
//! and its `name()` is "local:credit" so the status bar shows "Out of credit".
//!
//! While offline it tries the PC again on a request at most every
//! `RETRY` so each message doesn't wait for a connection timeout.
use crate::local::{LocalBackend, HELP};
use crate::remote::{is_out_of_credit, is_unreachable, RemoteBackend};
use crate::{tools::ToolSpec, AiBackend, Msg, Step};
use std::time::{Duration, Instant};

const RETRY: Duration = Duration::from_secs(20);

pub const OFFLINE_NOTE: &str = "I can't reach your PC right now, so I'm using the phone's offline helper.";
pub const NEEDS_PC: &str = "I can't reach your PC right now, and that needs it. Offline I can call and text, set timers and alarms, take notes, keep your calendar, open apps and web pages, and check the battery and Wi-Fi. Ask me again when you're back online.";

pub const PHONE_AI_NOTE: &str = "I can't reach your PC right now, so this is from the phone's own AI.";

pub const NO_CREDIT_NOTE: &str = "Joy's AI on your PC is out of credit, so I'm using the phone's offline helper.";
pub const NEEDS_CREDIT: &str = "Joy's AI on your PC is out of credit, and that needs it. Top up the AI account JoyCreate uses, or add a backup model in JoyCreate Settings. Until then I can call and text, set timers and alarms, take notes, keep your calendar, open apps and web pages, and check the battery and Wi-Fi.";
pub const PHONE_AI_CREDIT_NOTE: &str = "Joy's AI on your PC is out of credit, so this is from the phone's own AI.";

/// The PC can't answer: it can't be reached, or its AI is out of credit.
fn falls_back(err: &str) -> bool { is_unreachable(err) || is_out_of_credit(err) }

/// What the phone's own AI gave.
enum PhoneAi {
    Answer(String),
    /// Its weights file didn't match its pinned hash: Joy won't use it.
    Refused(String),
    None,
}

/// The phone's on-device language model, when it has one (platform call
/// `ai.ask`). Only words: it can't use the phone's tools.
fn phone_ai(history: &[Msg]) -> PhoneAi {
    // The weights file is checked by hash before every load, as JoyCreate
    // does on the PC (pine_receipts::weights); a mismatch refuses it.
    let weights = match phone_weights() {
        Ok(w) => w,
        Err(e) => return PhoneAi::Refused(e),
    };
    match ask_phone_ai(history, weights) {
        Some(a) => PhoneAi::Answer(a),
        None => PhoneAi::None,
    }
}

/// The phone's own AI file, checked by hash. Android keeps one (`ai.local`
/// status gives its `path` once it is downloaded); Apple Intelligence on the
/// iPhone is part of iOS, sealed and checked by Apple, so it has none here.
fn phone_weights() -> Result<Option<pine_receipts::Weights>, String> {
    let Some(host) = pine_hal::host::installed() else { return Ok(None) };
    if host.name() != "android" { return Ok(None) }
    let Ok(st) = host.call("ai.local", serde_json::json!({ "op": "status" })) else { return Ok(None) };
    let Some(path) = st["path"].as_str().filter(|p| !p.is_empty()) else { return Ok(None) };
    let model = st["id"].as_str().unwrap_or("qwen2.5-0.5b-instruct-q8");
    pine_receipts::weights::check_file(std::path::Path::new(path), Some(model), st["sha256"].as_str()).map_err(|e| e.to_string())
}

fn ask_phone_ai(history: &[Msg], weights: Option<pine_receipts::Weights>) -> Option<String> {
    let host = pine_hal::host::installed()?;
    let at = history.iter().rposition(|m| matches!(m, Msg::User { .. }))?;
    let Msg::User { text } = &history[at] else { return None };
    let before: Vec<serde_json::Value> = history[..at].iter().rev().take(6).rev().filter_map(|m| match m {
        Msg::User { text } => Some(serde_json::json!({ "who": "owner", "text": text })),
        Msg::Assistant { text } => Some(serde_json::json!({ "who": "joy", "text": text })),
        Msg::Tool { .. } | Msg::Known { .. } => None,
    }).collect();
    let args = serde_json::json!({ "prompt": text, "history": before });
    let started = std::time::Instant::now();
    let v = host.call("ai.ask", args.clone()).ok()?;
    let answer = v["text"].as_str().map(str::trim).filter(|t| !t.is_empty()).map(String::from)?;
    let mut call = phone_ai_receipt(host.name(), &args, &v, started.elapsed().as_millis() as u64);
    call.weights = weights;
    pine_receipts::issue(&call);
    Some(answer)
}

/// The receipt for one answer from the phone's own AI. The phone says which
/// model it ran and fingerprints the exact prompt it gave it (with its own
/// instructions); without that, the question as handed over stands in.
fn phone_ai_receipt(platform: &str, args: &serde_json::Value, v: &serde_json::Value, ms: u64) -> pine_receipts::Call {
    let (provider, model) = match platform {
        "android" => ("MediaPipe", "qwen2.5-0.5b-instruct-q8"),
        "ios" => ("AppleIntelligence", "apple-on-device"),
        _ => ("PhoneAI", "on-device"),
    };
    let s = |k: &str, or: &str| v[k].as_str().filter(|x| !x.is_empty()).unwrap_or(or).to_string();
    let prompt = v["prompt_sha256"].as_str().and_then(|h| (0..32).map(|i| h.get(i * 2..i * 2 + 2).and_then(|b| u8::from_str_radix(b, 16).ok())).collect::<Option<Vec<u8>>>())
        .and_then(|b| b.try_into().ok()).unwrap_or_else(|| pine_receipts::sha(args.to_string().as_bytes()));
    let model = s("model", model);
    pine_receipts::Call {
        requested: model.clone(),
        model,
        provider: s("provider", provider),
        on_phone: true,
        kind: None,
        prompt,
        // The whole answer as the phone gave it, before Joy trims it.
        output: pine_receipts::sha(v["text"].as_str().unwrap_or("").as_bytes()),
        input_tokens: v["in"].as_u64().unwrap_or(0),
        output_tokens: v["out"].as_u64().unwrap_or(0),
        ms,
        stopped: false,
        weights: None,
    }
}

pub struct Fallback {
    remote: Box<dyn AiBackend>,
    local: LocalBackend,
    /// When the PC last failed to answer; `None` while online.
    offline_since: Option<Instant>,
    /// The offline note was already said this offline spell.
    told: bool,
    /// The current request is being answered offline.
    local_turn: bool,
    /// The PC answered, but its AI is out of credit.
    no_credit: bool,
}

impl Fallback {
    pub fn new(remote: RemoteBackend) -> Self { Self::with(Box::new(remote)) }

    pub(crate) fn with(remote: Box<dyn AiBackend>) -> Self {
        Fallback { remote, local: LocalBackend, offline_since: None, told: false, local_turn: false, no_credit: false }
    }

    pub fn offline(&self) -> bool { self.offline_since.is_some() }

    /// Offline because the AI account behind the PC is out of credit.
    pub fn out_of_credit(&self) -> bool { self.offline() && self.no_credit }

    fn notes(&self) -> (&'static str, &'static str, &'static str) {
        if self.no_credit { (NO_CREDIT_NOTE, NEEDS_CREDIT, PHONE_AI_CREDIT_NOTE) } else { (OFFLINE_NOTE, NEEDS_PC, PHONE_AI_NOTE) }
    }

    fn answer_offline(&mut self, history: &[Msg], tools: &[ToolSpec], first_step: bool) -> Result<Step, String> {
        let at = history.iter().rposition(|m| matches!(m, Msg::User { .. }));
        // The PC already did part of this request: don't let the offline
        // helper start it over.
        let started = at.is_some_and(|i| history[i + 1..].iter().any(|m| matches!(m, Msg::Tool { .. })));
        let (offline_note, needs_pc, phone_ai_note) = self.notes();
        if first_step && started { return Ok(Step::Reply(needs_pc.into())) }
        self.local_turn = true;
        Ok(match self.local.next_step(history, tools)? {
            // Not one of the offline helper's jobs: the phone's own AI
            // (Apple Intelligence on iPhone) answers if it has one.
            Step::Reply(t) if t == HELP => match phone_ai(history) {
                PhoneAi::Answer(a) if !self.told => { self.told = true; Step::Reply(format!("{phone_ai_note} {a}")) }
                PhoneAi::Answer(a) => Step::Reply(a),
                PhoneAi::Refused(why) => Step::Reply(why),
                PhoneAi::None => Step::Reply(needs_pc.into()),
            },
            Step::Reply(t) if !self.told => { self.told = true; Step::Reply(format!("{offline_note} {t}")) }
            step => step,
        })
    }
}

impl AiBackend for Fallback {
    fn name(&self) -> &str {
        if self.out_of_credit() { "local:credit" } else if self.offline() { "local" } else { self.remote.name() }
    }

    fn next_step(&mut self, history: &[Msg], tools: &[ToolSpec]) -> Result<Step, String> {
        // A new request starts after the user's message, with no tool results yet.
        let fresh = matches!(history.last(), Some(Msg::User { .. }));
        if fresh { self.local_turn = false }
        if self.local_turn { return self.answer_offline(history, tools, false) }
        if self.offline_since.is_some_and(|t| t.elapsed() < RETRY) { return self.answer_offline(history, tools, !fresh) }
        // One more try before going offline: the first connection after the
        // app starts or the network changes often fails once.
        let mut r = self.remote.next_step(history, tools);
        if matches!(&r, Err(e) if is_unreachable(e)) && self.offline_since.is_none() {
            r = self.remote.next_step(history, tools);
        }
        match r {
            Ok(step) => { self.offline_since = None; self.told = false; self.no_credit = false; Ok(step) }
            Err(e) if falls_back(&e) => {
                let no_credit = is_out_of_credit(&e);
                // A new reason is said again: "can't reach" then "out of credit".
                if no_credit != self.no_credit { self.told = false }
                self.no_credit = no_credit;
                self.offline_since = Some(Instant::now());
                self.answer_offline(history, tools, !fresh)
            }
            Err(e) => Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Agent, Outcome, ToolCall, ToolHost};
    use serde_json::{json, Value};
    use std::sync::{atomic::{AtomicBool, Ordering}, Arc};

    /// A PC that can be switched off.
    struct Pc(Arc<AtomicBool>);
    impl AiBackend for Pc {
        fn name(&self) -> &str { "joy-ai" }
        fn next_step(&mut self, _h: &[Msg], _t: &[ToolSpec]) -> Result<Step, String> {
            if self.0.load(Ordering::SeqCst) { Ok(Step::Reply("Hi from your PC.".into())) }
            else { Err("Can't reach JoyCreate. Is your PC on? (connection refused)".into()) }
        }
    }

    struct Phone(Vec<ToolCall>);
    impl ToolHost for Phone {
        fn execute(&mut self, c: &ToolCall) -> Result<Value, String> { self.0.push(c.clone()); Ok(json!({ "ok": true })) }
    }

    fn reply(o: Outcome) -> String { match o { Outcome::Reply { text, .. } => text, o => panic!("{o:?}") } }

    fn agent(on: bool) -> (Agent, Arc<AtomicBool>) {
        let flag = Arc::new(AtomicBool::new(on));
        (Agent::new(Box::new(Fallback::with(Box::new(Pc(flag.clone()))))), flag)
    }

    #[test]
    fn online_uses_the_pc() {
        let (mut a, _) = agent(true);
        assert_eq!(reply(a.ask("hello", &mut Phone(vec![])).unwrap()), "Hi from your PC.");
        assert_eq!(a.backend_name(), "joy-ai");
    }

    #[test]
    fn offline_does_simple_jobs_and_says_so_once() {
        let (mut a, _) = agent(false);
        let mut p = Phone(vec![]);
        let t = reply(a.ask("set a timer for 10 minutes", &mut p).unwrap());
        assert!(t.starts_with(OFFLINE_NOTE), "{t}");
        assert_eq!(p.0[0].name, "clock.timer");
        assert_eq!(a.backend_name(), "local", "status bar shows Offline AI");
        let t = reply(a.ask("take a note buy milk", &mut p).unwrap());
        assert!(!t.contains(OFFLINE_NOTE), "said once: {t}");
    }

    #[test]
    fn offline_says_plainly_what_needs_the_pc() {
        let (mut a, _) = agent(false);
        let t = reply(a.ask("write an email to the supplier about the flower order", &mut Phone(vec![])).unwrap());
        assert_eq!(t, NEEDS_PC);
    }

    #[test]
    fn texts_still_ask_first_when_offline() {
        let (mut a, _) = agent(false);
        let mut p = Phone(vec![]);
        assert!(matches!(a.ask("text +15551234 running late", &mut p).unwrap(), Outcome::NeedsConfirmation { .. }));
        assert!(p.0.is_empty());
    }

    #[test]
    fn other_errors_are_not_hidden() {
        struct BadKey;
        impl AiBackend for BadKey {
            fn name(&self) -> &str { "joy-ai" }
            fn next_step(&mut self, _h: &[Msg], _t: &[ToolSpec]) -> Result<Step, String> { Err("That key was switched off in JoyCreate.".into()) }
        }
        let mut a = Agent::new(Box::new(Fallback::with(Box::new(BadKey))));
        assert_eq!(a.ask("hello", &mut Phone(vec![])).unwrap_err(), "That key was switched off in JoyCreate.");
    }

    #[test]
    fn back_online_after_the_retry_wait() {
        let flag = Arc::new(AtomicBool::new(false));
        let mut f = Fallback::with(Box::new(Pc(flag.clone())));
        let h = [Msg::User { text: "hello".into() }];
        f.next_step(&h, &[]).unwrap();
        assert!(f.offline());
        flag.store(true, Ordering::SeqCst);
        // Within the wait the PC isn't asked again...
        f.next_step(&h, &[]).unwrap();
        assert!(f.offline());
        // ...after it, it is.
        f.offline_since = Some(Instant::now() - RETRY);
        assert_eq!(f.next_step(&h, &[]).unwrap(), Step::Reply("Hi from your PC.".into()));
        assert!(!f.offline());
    }

    /// The real gateway client, against a PC that is off and a tunnel with nothing behind it.
    #[test]
    fn real_client_falls_back() {
        use std::io::{Read, Write};
        // Nothing listening: connection refused.
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let mut a = Agent::new(Box::new(Fallback::new(RemoteBackend::joy(&format!("http://127.0.0.1:{port}/v1"), "k", "joy-ai"))));
        assert!(reply(a.ask("set a timer for 5 minutes", &mut Phone(vec![])).unwrap()).starts_with(OFFLINE_NOTE));
        // The away-from-home link is up but JoyCreate is closed: 502.
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || for s in l.incoming().flatten() {
            let mut s = s; let mut b = [0u8; 4096]; let _ = s.read(&mut b);
            let _ = s.write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        });
        let mut a = Agent::new(Box::new(Fallback::new(RemoteBackend::joy(&format!("http://127.0.0.1:{port}/v1"), "k", "joy-ai"))));
        assert_eq!(reply(a.ask("what's the meaning of life", &mut Phone(vec![])).unwrap()), NEEDS_PC);
    }

    /// JoyCreate answers, but the AI account behind it ran out of credit.
    #[test]
    fn out_of_credit_says_so_not_offline() {
        use std::io::Write;
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || for s in l.incoming().flatten() {
            let mut s = s; crate::remote::read_request(&s);
            let body = r#"{"error":{"message":"Anthropic API error 400: Your credit balance is too low to access the Anthropic API.","type":"server_error"}}"#;
            let _ = s.write_all(format!("HTTP/1.1 502 Bad Gateway\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
        });
        let mut a = Agent::new(Box::new(Fallback::new(RemoteBackend::joy(&format!("http://127.0.0.1:{port}/v1"), "k", "joy-ai"))));
        let t = reply(a.ask("set a timer for 5 minutes", &mut Phone(vec![])).unwrap());
        assert!(t.starts_with(NO_CREDIT_NOTE), "{t}");
        assert!(!t.contains("can't reach"), "{t}");
        assert_eq!(a.backend_name(), "local:credit", "status bar shows Out of credit");
        let mut a = Agent::new(Box::new(Fallback::new(RemoteBackend::joy(&format!("http://127.0.0.1:{port}/v1"), "k", "joy-ai"))));
        assert_eq!(reply(a.ask("what's the meaning of life", &mut Phone(vec![])).unwrap()), NEEDS_CREDIT);
    }

    /// JoyCreate's own spending cap for the gateway counts as out of credit too.
    #[test]
    fn spending_cap_is_out_of_credit() {
        struct Capped;
        impl AiBackend for Capped {
            fn name(&self) -> &str { "joy-ai" }
            fn next_step(&mut self, _h: &[Msg], _t: &[ToolSpec]) -> Result<Step, String> {
                Err("Joy's AI is out of credit. The AI account JoyCreate uses needs topping up, or add a backup model in JoyCreate Settings. (Monthly budget reached)".into())
            }
        }
        let mut f = Fallback::with(Box::new(Capped));
        let t = match f.next_step(&[Msg::User { text: "what's the meaning of life".into() }], &[]).unwrap() { Step::Reply(t) => t, s => panic!("{s:?}") };
        assert_eq!(t, NEEDS_CREDIT);
        assert!(f.out_of_credit());
        assert_eq!(f.name(), "local:credit");
    }

    #[test]
    fn the_phones_own_ai_gets_a_receipt_with_what_the_phone_ran() {
        let args = json!({ "prompt": "hi", "history": [] });
        // Android says nothing extra: its model by platform, the question as handed over.
        let r = phone_ai_receipt("android", &args, &json!({ "text": "Hello!" }), 800);
        assert_eq!((r.provider.as_str(), r.model.as_str(), r.on_phone, r.ms), ("MediaPipe", "qwen2.5-0.5b-instruct-q8", true, 800));
        assert_eq!(r.prompt, pine_receipts::sha(args.to_string().as_bytes()));
        assert_eq!(r.output, pine_receipts::sha(b"Hello!"));
        // The phone fingerprinted the exact prompt it ran and named its model.
        let h = "ab".repeat(32);
        let r = phone_ai_receipt("ios", &args, &json!({ "text": "Hi", "model": "apple-foundation-3b", "prompt_sha256": h }), 1);
        assert_eq!((r.provider.as_str(), r.model.as_str()), ("AppleIntelligence", "apple-foundation-3b"));
        assert_eq!(r.prompt, [0xab; 32]);
    }

    #[test]
    fn a_first_failed_connection_is_tried_again() {
        struct Flaky(u32);
        impl AiBackend for Flaky {
            fn name(&self) -> &str { "joy-ai" }
            fn next_step(&mut self, _h: &[Msg], _t: &[ToolSpec]) -> Result<Step, String> {
                self.0 += 1;
                if self.0 == 1 { Err("Can't reach JoyCreate. (timed out)".into()) } else { Ok(Step::Reply("Hi from your PC.".into())) }
            }
        }
        let mut a = Agent::new(Box::new(Fallback::with(Box::new(Flaky(0)))));
        assert_eq!(reply(a.ask("hello", &mut Phone(vec![])).unwrap()), "Hi from your PC.");
    }
}

#[cfg(all(test, not(feature = "remote-tls")))]
mod no_tls {
    use super::*;
    /// A build without https says so instead of pretending the PC is off.
    #[test]
    fn https_without_tls_is_explained() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let e = RemoteBackend::joy(&format!("https://{}/v1", l.local_addr().unwrap()), "k", "joy-ai").models().unwrap_err();
        assert!(e.contains("can't open secure (https) links"), "{e}");
        assert!(!is_unreachable(&e));
    }
}
