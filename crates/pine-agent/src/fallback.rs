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
//! Joy never just says no. In order, a request the PC can't take is:
//! 1. answered by another place the owner paired (the PC from anywhere, then
//!    the cloud), in the middle of a job too: it gets the whole story so far;
//! 2. done on the phone, when the phone's rules or its tuned model know how;
//! 3. saved for later (tool `later.save`), when it is a job for the PC;
//! 4. looked up on the web, when it is a general question;
//! 5. answered by the phone's own AI, if it has one;
//! 6. saved for later.
//!
//! While offline it tries the PC again on a request at most every
//! `RETRY` so each message doesn't wait for a connection timeout.
use crate::local::{LocalBackend, HELP};
use crate::remote::{is_maybe, is_out_of_credit, is_unreachable, RemoteBackend, UNREACHABLE};
use crate::{tools::ToolSpec, AiBackend, Msg, Step, ToolCall};
use std::time::{Duration, Instant};

const RETRY: Duration = Duration::from_secs(20);

/// Counts each time something other than a request found the PC answering (the app's
/// regular look at its saved places). An offline spell that began before the latest one is
/// over: the status bar goes back to "World AI" by itself, and the next request goes to the
/// PC, instead of both waiting for a request to succeed first.
static REACHED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// True while a `Fallback` is in an offline spell, so the app knows to look for the PC sooner.
static OFFLINE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// The PC answered a look that wasn't a request.
pub fn pc_answered() {
    REACHED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    #[cfg(test)]
    REACHED_HERE.with(|c| c.set(c.get() + 1));
}
/// Joy is answering offline because the PC didn't answer a request (not for being out of credit).
pub fn waiting_for_pc() -> bool { OFFLINE.load(std::sync::atomic::Ordering::SeqCst) }
#[cfg(not(test))]
fn reached() -> u64 { REACHED.load(std::sync::atomic::Ordering::SeqCst) }
// Tests run side by side: each counts only its own.
#[cfg(test)]
thread_local! { static REACHED_HERE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; }
#[cfg(test)]
fn reached() -> u64 { REACHED_HERE.with(|c| c.get()) }

/// "Quick things on the phone": a short, plain request the phone's own helper
/// knows how to do and that needs no OK (a timer, a note, the battery) is done right on the phone,
/// with nothing sent to the PC or the cloud. Everything else goes to the PC,
/// then the cloud, and the phone's own AI only when neither answers.
static QUICK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn set_quick(on: bool) { QUICK.store(on, std::sync::atomic::Ordering::Relaxed) }
pub fn quick() -> bool { QUICK.load(std::sync::atomic::Ordering::Relaxed) }

/// The newest request was a quick one that the phone took itself.
static WAS_QUICK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn was_quick() -> bool { WAS_QUICK.load(std::sync::atomic::Ordering::Relaxed) }

/// Short and one job: safe for the phone's helper to take without the PC.
/// Anything with several parts ("... and then ...") or a question for an AI
/// ("why", "explain", "write") is left for the PC.
fn is_quick(text: &str) -> bool {
    let t = text.trim().to_lowercase();
    let words = t.split_whitespace().count();
    if words == 0 || words > 9 { return false }
    if [" and ", " then ", " after ", " before ", " if ", " unless ", ";", " because "].iter().any(|w| t.contains(w)) { return false }
    !["why ", "how ", "explain", "write ", "draft ", "summar", "plan ", "help me", "should ", "what do you think", "tell me about", "on my pc", "atom"].iter().any(|w| t.starts_with(w) || t.contains(&format!(" {w}")))
}

pub const OFFLINE_NOTE: &str = "I can't reach your PC right now, so I'm using the phone's offline helper.";
pub const NEEDS_PC: &str = "I'm here, but I can't reach your PC right now. I can still call and text, set timers and alarms, take notes, keep your calendar, look things up on the web, and open your apps. Ask me for something bigger and I'll save it for when your PC is back.";
pub const PHONE_AI_NOTE: &str = "I can't reach your PC right now, so this is from the phone's own AI.";
pub const WEB_NOTE: &str = "I can't reach your PC right now, so here's what the web says:";
pub const SAVED: &str = "I can't reach your PC right now, so I saved that. I'll do it when your PC is back and tell you here. It's in My day if you change your mind.";
pub const PARTWAY: &str = "I lost your PC partway through that, so only some of it may be done. Check what's there, then ask me for the rest when your PC is back.";

pub const NO_CREDIT_NOTE: &str = "Joy's AI on your PC is out of credit, so I'm using the phone's offline helper.";
pub const NEEDS_CREDIT: &str = "I'm here, but Joy's AI on your PC is out of credit. Top up the AI account JoyCreate uses, or add a backup model in JoyCreate Settings. Until then I can call and text, set timers and alarms, take notes, keep your calendar, look things up on the web, open your apps, and save bigger jobs for later.";
pub const PHONE_AI_CREDIT_NOTE: &str = "Joy's AI on your PC is out of credit, so this is from the phone's own AI.";
pub const WEB_CREDIT_NOTE: &str = "Joy's AI on your PC is out of credit, so here's what the web says:";
pub const SAVED_CREDIT: &str = "Joy's AI on your PC is out of credit, so I saved that. I'll do it once it's topped up and tell you here. It's in My day if you change your mind.";
pub const PARTWAY_CREDIT: &str = "Joy's AI on your PC ran out of credit partway through that, so only some of it may be done. Check what's there, then ask me for the rest once it's topped up.";

/// What Joy says while the PC can't answer, for one reason or the other.
struct Notes { offline: &'static str, needs: &'static str, phone_ai: &'static str, web: &'static str, saved: &'static str, partway: &'static str }
const UNREACHED: Notes = Notes { offline: OFFLINE_NOTE, needs: NEEDS_PC, phone_ai: PHONE_AI_NOTE, web: WEB_NOTE, saved: SAVED, partway: PARTWAY };
const UNPAID: Notes = Notes { offline: NO_CREDIT_NOTE, needs: NEEDS_CREDIT, phone_ai: PHONE_AI_CREDIT_NOTE, web: WEB_CREDIT_NOTE, saved: SAVED_CREDIT, partway: PARTWAY_CREDIT };

/// Everywhere the owner paired Joy with, best first: (address, key). When the
/// one in use doesn't answer, a request goes to the next that does (the PC
/// from anywhere, then the cloud) instead of to the offline helper.
#[cfg(not(test))]
static PLACES: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());
#[cfg(not(test))]
pub fn set_places(p: Vec<(String, String)>) { *PLACES.lock().unwrap_or_else(|e| e.into_inner()) = p }
#[cfg(not(test))]
fn places() -> Vec<(String, String)> { PLACES.lock().unwrap_or_else(|e| e.into_inner()).clone() }
// Tests run side by side: each has its own.
#[cfg(test)]
thread_local! { static PLACES_HERE: std::cell::RefCell<Vec<(String, String)>> = const { std::cell::RefCell::new(Vec::new()) }; }
#[cfg(test)]
pub fn set_places(p: Vec<(String, String)>) { PLACES_HERE.with(|c| *c.borrow_mut() = p) }
#[cfg(test)]
fn places() -> Vec<(String, String)> { PLACES_HERE.with(|c| c.borrow().clone()) }

/// Asks every place at once whether it answers; the best one that does, with
/// what its key may use. No better place is waited for once it has failed.
fn first_answering(places: &[(String, String)]) -> Option<(usize, Vec<String>)> {
    let (tx, rx) = std::sync::mpsc::channel();
    for (i, (url, key)) in places.iter().cloned().enumerate() {
        let tx = tx.clone();
        std::thread::spawn(move || { let _ = tx.send((i, RemoteBackend::joy(&url, &key, "joy-ai").models_soon().ok())); });
    }
    drop(tx);
    let until = Instant::now() + Duration::from_secs(10);
    let mut got: Vec<Option<Option<Vec<String>>>> = vec![None; places.len()];
    while let Ok((i, r)) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) {
        got[i] = Some(r);
        for (i, g) in got.iter().enumerate() {
            match g { Some(Some(m)) => return Some((i, m.clone())), Some(None) => continue, None => break }
        }
    }
    // Out of time: the best of those that did answer.
    got.into_iter().enumerate().find_map(|(i, g)| g.flatten().map(|m| (i, m)))
}

/// Where a request can go when the place in use didn't answer.
enum Elsewhere { Same, Other(Box<dyn AiBackend>), Nowhere }

/// The job couldn't be handed over because the PC was never reached: safe to keep and send later.
pub fn never_reached(err: &str) -> bool { is_unreachable(err) }
/// The PC may have the job already: don't send it again by itself.
pub fn may_have_it(err: &str) -> bool { is_maybe(err) }

/// The request without "Joy, can you please".
fn bare(text: &str) -> String {
    let mut t = text.trim().to_lowercase().replace('\u{2019}', "'");
    while let Some(r) = ["hey joy", "joy", "please", "can you", "could you", "would you", "will you", "i need you to", "i want you to", ","].iter()
        .find_map(|p| t.strip_prefix(p).filter(|r| *p == "," || r.starts_with([' ', ','])).map(|r| r.trim_start().to_string())) { t = r }
    t
}

/// Work for the PC rather than a question: something to write, make, plan or
/// look up in the owner's own things. The phone's small AI would do it badly.
fn is_big_job(text: &str) -> bool {
    let t = bare(text);
    let first = t.split_whitespace().next().unwrap_or("");
    ["write", "rewrite", "draft", "email", "create", "build", "design", "generate", "research", "summarize", "summarise", "analyze", "analyse", "book",
     "schedule", "reschedule", "organize", "organise", "prepare", "edit", "update", "publish", "post", "invoice"].contains(&first)
        || ["make me a", "make a", "make the", "plan a", "plan my", "plan the", "put together", "work on", "set up a"].iter().any(|p| t.starts_with(p))
        || ["on my pc", "on my computer", "crm", "my customers", "my leads", "my deals", "my emails", "my email", "my invoices", "spreadsheet", "my website", "atom"].iter()
            .any(|w| t.match_indices(w).any(|(i, _)| {
                let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
                edge(t[..i].chars().next_back()) && edge(t[i + w.len()..].chars().next())
            }))
}

/// A general question the web can answer, as the words to search for. Nothing
/// about the owner or their people ("my", "me", "we") goes to a search engine.
fn web_question(text: &str) -> Option<String> {
    let t = bare(text);
    let t = t.trim_end_matches(['?', '.', '!']).trim();
    let asked = ["search the web for ", "search for ", "look up ", "google ", "find out "].iter().find_map(|p| t.strip_prefix(p));
    let q = asked.unwrap_or(t).trim();
    let words: Vec<&str> = q.split(|c: char| c.is_whitespace() || c == ',').filter(|w| !w.is_empty()).collect();
    let question = ["who", "who's", "what", "what's", "whats", "when", "when's", "where", "where's", "which", "how", "is", "are", "does", "do", "did", "was", "were", "can", "why"];
    if asked.is_none() && (words.len() < 3 || !question.contains(&words[0])) { return None }
    let personal = ["i", "i'm", "i've", "i'd", "i'll", "me", "my", "mine", "we", "we're", "us", "our", "you", "you're", "your", "he", "she", "they", "him", "her", "them", "his", "their"];
    if words.is_empty() || words.iter().any(|w| personal.contains(w)) { return None }
    Some(q.chars().take(200).collect())
}

/// A hello or a thank-you: answered, never saved.
fn is_chat(text: &str) -> bool {
    let t = bare(text);
    t.split_whitespace().count() < 3
        || ["hello", "hi ", "hey", "thank", "good morning", "good afternoon", "good evening", "good night", "how are you", "how's it going", "who are you", "what can you do", "are you there", "i love you"].iter().any(|p| t.starts_with(p))
}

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
    let weights = match phone_weights(false) {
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
fn phone_weights(mini: bool) -> Result<Option<pine_receipts::Weights>, String> {
    let Some(host) = pine_hal::host::installed() else { return Ok(None) };
    if host.name() != "android" { return Ok(None) }
    let Ok(st) = host.call("ai.local", serde_json::json!({ "op": "status" })) else { return Ok(None) };
    // The tuned model is a file of its own, with its own pinned hash.
    let (path, id, sha, default) = if mini { ("mini_path", "mini_id", "mini_sha256", "joy-mini") } else { ("path", "id", "sha256", "qwen2.5-0.5b-instruct-q8") };
    let Some(path) = st[path].as_str().filter(|p| !p.is_empty()) else { return Ok(None) };
    let model = st[id].as_str().unwrap_or(default);
    pine_receipts::weights::check_file(std::path::Path::new(path), Some(model), st[sha].as_str()).map_err(|e| e.to_string())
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

/// Joy mini (see `crate::mini`): the phone's own model after its tuning run,
/// asked for one tool call. `None` when this phone has no tuned model, its
/// file fails the hash check, or its answer isn't a safe phone tool.
fn ask_mini(request: &str, tools: &[ToolSpec], stand_in: Option<fn(&str) -> Option<String>>) -> Option<crate::mini::Mini> {
    if let Some(f) = stand_in { return crate::mini::parse(&f(request)?, tools) }
    let host = pine_hal::host::installed()?;
    let st = host.call("ai.local", serde_json::json!({ "op": "status" })).ok()?;
    if st["mini"].as_bool() != Some(true) { return None }
    let weights = phone_weights(true).ok()?;
    let args = serde_json::json!({ "raw": crate::mini::prompt(request), "max_tokens": 64 });
    let started = Instant::now();
    let v = host.call("ai.ask", args.clone()).ok()?;
    let mut call = phone_ai_receipt(host.name(), &args, &v, started.elapsed().as_millis() as u64);
    call.weights = weights;
    pine_receipts::issue(&call);
    crate::mini::parse(v["text"].as_str()?, tools)
}

pub struct Fallback {
    remote: Box<dyn AiBackend>,
    local: LocalBackend,
    /// When the PC last failed to answer; `None` while online.
    offline_since: Option<Instant>,
    /// `REACHED` when that happened: a later look that found the PC ends the spell.
    reached_then: u64,
    /// The offline note was already said this offline spell.
    told: bool,
    /// The current request is being answered offline.
    local_turn: bool,
    /// The PC answered, but its AI is out of credit.
    no_credit: bool,
    /// The current request is a quick one the phone took itself (see `QUICK`).
    quick_turn: bool,
    /// This request went to the web or the saved list: the next step reads what came back.
    asked: Option<&'static str>,
    /// Where the owner set Joy up (address, key), when it is a JoyCreate.
    home: Option<(String, String)>,
    /// Another paired place answering while that one doesn't, and `REACHED` when it began:
    /// once a look finds the first one again, requests go back to it.
    stand_in: Option<(Box<dyn AiBackend>, u64)>,
    /// Tests: quick on or off for this one, whatever the app-wide switch says.
    quick_for_test: Option<bool>,
    /// Tests: stands in for the tuned model on the phone (request -> its raw answer).
    mini_for_test: Option<fn(&str) -> Option<String>>,
}

impl Fallback {
    pub fn new(remote: RemoteBackend) -> Self {
        let home = remote.place();
        Fallback { home: Some(home), ..Self::with(Box::new(remote)) }
    }

    pub(crate) fn with(remote: Box<dyn AiBackend>) -> Self {
        Fallback { remote, local: LocalBackend, offline_since: None, reached_then: 0, told: false, local_turn: false, no_credit: false, quick_turn: false, asked: None, home: None, stand_in: None, quick_for_test: None, mini_for_test: None }
    }

    /// Out of credit lasts until a request succeeds: the PC answering a look says nothing about credit.
    pub fn offline(&self) -> bool { self.offline_since.is_some() && (self.no_credit || reached() == self.reached_then) }

    /// Offline because the AI account behind the PC is out of credit.
    pub fn out_of_credit(&self) -> bool { self.offline() && self.no_credit }

    fn notes(&self) -> &'static Notes { if self.no_credit { &UNPAID } else { &UNREACHED } }

    /// Another place that answers now. `None`: only one place is set up, so there is nowhere to look.
    fn elsewhere(&self) -> Option<Elsewhere> {
        let home = self.home.as_ref()?;
        let mut all = places();
        // Out of credit is the whole JoyCreate's trouble, whichever address it is reached by.
        if self.no_credit { all.retain(|(_, key)| *key != home.1) }
        if all.is_empty() || !self.no_credit && all.len() < 2 { return None }
        Some(match first_answering(&all) {
            Some((i, _)) if all[i] == *home => Elsewhere::Same,
            Some((i, models)) => {
                let model = if models.is_empty() || models.iter().any(|m| m == "joy-ai") { "joy-ai" } else { models[0].as_str() };
                Elsewhere::Other(Box::new(RemoteBackend::joy(&all[i].0, &all[i].1, model)))
            }
            None => Elsewhere::Nowhere,
        })
    }

    /// A place answered: not offline (any more).
    fn online(&mut self) {
        self.offline_since = None; self.told = false; self.no_credit = false;
        OFFLINE.store(false, std::sync::atomic::Ordering::SeqCst);
    }

    /// Keep the request for when the PC is back, if the phone can.
    fn save(&mut self, text: &str, tools: &[ToolSpec]) -> Step {
        if !tools.iter().any(|t| t.name == "later.save") { return Step::Reply(self.notes().needs.into()) }
        self.asked = Some("later.save");
        Step::Call(ToolCall { name: "later.save".into(), args: serde_json::json!({ "text": text }) })
    }

    /// The phone's own AI, or the saved list when it has none.
    fn phone_ai_or_save(&mut self, history: &[Msg], text: &str, tools: &[ToolSpec]) -> Step {
        match phone_ai(history) {
            PhoneAi::Answer(a) if !self.told => { self.told = true; Step::Reply(format!("{} {a}", self.notes().phone_ai)) }
            PhoneAi::Answer(a) => Step::Reply(a),
            PhoneAi::Refused(why) => Step::Reply(why),
            PhoneAi::None if is_chat(text) => Step::Reply(self.notes().needs.into()),
            PhoneAi::None => self.save(text, tools),
        }
    }

    fn answer_offline(&mut self, history: &[Msg], tools: &[ToolSpec], first_step: bool) -> Result<Step, String> {
        let at = history.iter().rposition(|m| matches!(m, Msg::User { .. }));
        let text = at.and_then(|i| match &history[i] { Msg::User { text } => Some(text.clone()), _ => None }).unwrap_or_default();
        // The PC already did part of this request: don't let the offline
        // helper start it over, or save it to be done twice.
        let started = at.is_some_and(|i| history[i + 1..].iter().any(|m| matches!(m, Msg::Tool { .. })));
        let notes = self.notes();
        if first_step && started { return Ok(Step::Reply(notes.partway.into())) }
        // What came back from the web, or from saving.
        if let (Some(asked), Some(Msg::Tool { call, result })) = (self.asked.take(), history.last()) {
            if call.name == asked {
                let failed = result["error"].as_str();
                return Ok(match asked {
                    "web.search" => match result["text"].as_str().filter(|_| failed.is_none() && result["results"].as_array().is_some_and(|r| !r.is_empty())) {
                        Some(t) => { self.told = true; Step::Reply(format!("{}\n{}", notes.web, t.lines().take(3).collect::<Vec<_>>().join("\n"))) }
                        None => self.phone_ai_or_save(history, &text, tools),
                    },
                    _ => match failed {
                        None => { self.told = true; Step::Reply(notes.saved.into()) }
                        Some(e) => Step::Reply(format!("{} I couldn't save that one: {e}", notes.needs)),
                    },
                });
            }
        }
        self.local_turn = true;
        let step = self.local.next_step(history, tools)?;
        let mini_call = match (&step, at) {
            (Step::Reply(t), Some(i)) if t == HELP && !started => match &history[i] {
                Msg::User { text } => match ask_mini(text, tools, self.mini_for_test) { Some(crate::mini::Mini::Call(c)) => Some(c), _ => None },
                _ => None,
            },
            _ => None,
        };
        Ok(match step {
            // The tuned model may know which phone tool this wording means.
            Step::Reply(t) if t == HELP && !started && mini_call.is_some() => Step::Call(mini_call.unwrap()),
            // Not one of the offline helper's jobs: see the order at the top.
            Step::Reply(t) if t == HELP && is_big_job(&text) => self.save(&text, tools),
            Step::Reply(t) if t == HELP => match web_question(&text).filter(|_| tools.iter().any(|t| t.name == "web.search")) {
                Some(q) => { self.asked = Some("web.search"); Step::Call(ToolCall { name: "web.search".into(), args: serde_json::json!({ "query": q }) }) }
                None => self.phone_ai_or_save(history, &text, tools),
            },
            Step::Reply(t) if !self.told => { self.told = true; Step::Reply(format!("{} {t}", notes.offline)) }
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
        if fresh { self.local_turn = false; self.quick_turn = false; self.asked = None; WAS_QUICK.store(false, std::sync::atomic::Ordering::Relaxed) }
        if self.quick_turn { return self.local.next_step(history, tools) }
        if self.local_turn { return self.answer_offline(history, tools, false) }
        // A quick job for the phone itself: no trip to the PC or the cloud.
        if fresh && self.quick_for_test.unwrap_or_else(quick) && self.offline_since.is_none() {
            if let Some(Msg::User { text }) = history.last() {
                if is_quick(text) {
                    // Only a short list of jobs the phone's simple rules can't get
                    // wrong and that need no "Yes, do it". A call, a text, another
                    // app or anything paid goes to the PC, which reads the whole request.
                    match self.local.next_step(history, tools) {
                        Ok(Step::Call(c)) => {
                            if crate::mini::TOOLS.contains(&c.name.as_str()) && tools.iter().any(|t| t.name == c.name && !t.sensitive) {
                                self.quick_turn = true; WAS_QUICK.store(true, std::sync::atomic::Ordering::Relaxed);
                                return Ok(Step::Call(c));
                            }
                            // "Open TikTok", "call Mom": just as plain. The app is opened by
                            // name, and the call is to someone in the contacts and still
                            // waits for a tap on Yes.
                            let words = text.split_whitespace().count();
                            let plain = match c.name.as_str() {
                                "store.launch" => words <= 4,
                                "phone.dial" => words <= 4 && crate::quick_call(),
                                _ => false,
                            };
                            if plain && tools.iter().any(|t| t.name == c.name) {
                                self.quick_turn = true; WAS_QUICK.store(true, std::sync::atomic::Ordering::Relaxed);
                                return Ok(Step::Call(c));
                            }
                        }
                        // The simple rules don't know this wording: the tuned
                        // model on the phone, when there is one, may. It can
                        // only pick from the same short list.
                        Ok(Step::Reply(t)) if t == HELP => {
                            if let Some(crate::mini::Mini::Call(c)) = ask_mini(text, tools, self.mini_for_test) {
                                self.quick_turn = true; WAS_QUICK.store(true, std::sync::atomic::Ordering::Relaxed);
                                return Ok(Step::Call(c));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        if self.offline() && self.offline_since.is_some_and(|t| t.elapsed() < RETRY) { return self.answer_offline(history, tools, !fresh) }
        // Saving for later is the phone's own doing, never a model's.
        let offered: Vec<ToolSpec> = tools.iter().filter(|t| t.name != "later.save").cloned().collect();
        // Another place has been answering for the one that doesn't.
        if let Some((mut other, since)) = self.stand_in.take() {
            if since == reached() {
                match other.next_step(history, &offered) {
                    Err(e) if falls_back(&e) => {}
                    r => { self.stand_in = Some((other, since)); return r }
                }
            }
        }
        // Known to be out of reach: look everywhere at once instead of waiting on it first.
        let look = if self.offline() && !self.no_credit { self.elsewhere() } else { None };
        let mut r = match look {
            None | Some(Elsewhere::Same) => self.remote.next_step(history, &offered),
            Some(Elsewhere::Nowhere) => Err(UNREACHABLE.into()),
            Some(Elsewhere::Other(b)) => return self.stand_in_step(b, history, tools, &offered, fresh),
        };
        if let Err(e) = &r {
            if falls_back(e) && self.offline_since.is_none() {
                let was = std::mem::replace(&mut self.no_credit, is_out_of_credit(e));
                let look = self.elsewhere();
                let no_credit = std::mem::replace(&mut self.no_credit, was);
                match look {
                    // One more try before going offline: the first connection after the
                    // app starts or the network changes often fails once.
                    None if !no_credit => r = self.remote.next_step(history, &offered),
                    Some(Elsewhere::Same) => r = self.remote.next_step(history, &offered),
                    Some(Elsewhere::Other(b)) => return self.stand_in_step(b, history, tools, &offered, fresh),
                    _ => {}
                }
            }
        }
        self.settle(r, history, tools, fresh)
    }
}

impl Fallback {
    /// This step from another paired place, which then keeps answering until the first one is back.
    fn stand_in_step(&mut self, mut other: Box<dyn AiBackend>, history: &[Msg], tools: &[ToolSpec], offered: &[ToolSpec], fresh: bool) -> Result<Step, String> {
        let since = reached();
        match other.next_step(history, offered) {
            Err(e) if falls_back(&e) => self.settle(Err(e), history, tools, fresh),
            r => { self.online(); self.stand_in = Some((other, since)); r }
        }
    }

    /// What the request comes to: the answer, or the offline side when nothing answered.
    fn settle(&mut self, r: Result<Step, String>, history: &[Msg], tools: &[ToolSpec], fresh: bool) -> Result<Step, String> {
        match r {
            Ok(step) => { self.online(); Ok(step) }
            Err(e) if falls_back(&e) => {
                let no_credit = is_out_of_credit(&e);
                // A new reason is said again: "can't reach" then "out of credit".
                if no_credit != self.no_credit { self.told = false }
                self.no_credit = no_credit;
                // A spell the PC's answer to a look had ended starts over, note and all.
                if self.offline_since.is_some() && !self.offline() { self.told = false }
                self.offline_since = Some(Instant::now());
                self.reached_then = reached();
                OFFLINE.store(!no_credit, std::sync::atomic::Ordering::SeqCst);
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
    fn quick_jobs_stay_on_the_phone() {
        assert!(is_quick("set a timer for 10 minutes") && is_quick("call Mom"));
        assert!(!is_quick("set a timer for 10 minutes and then text Sam I'm late"));
        assert!(!is_quick("explain how timers work") && !is_quick("on my PC, find the invoice"));
        let on = |quick: bool| {
            let mut f = Fallback::with(Box::new(Pc(Arc::new(AtomicBool::new(true)))));
            f.quick_for_test = Some(quick);
            Agent::new(Box::new(f))
        };
        // Off: the PC is asked even for a timer.
        assert_eq!(reply(on(false).ask("set a timer for 10 minutes", &mut Phone(vec![])).unwrap()), "Hi from your PC.");
        let mut a = on(true);
        let mut p = Phone(vec![]);
        let t = reply(a.ask("set a timer for 10 minutes", &mut p).unwrap());
        assert!(!t.contains("PC"), "{t}");
        assert_eq!(p.0.len(), 1, "the phone set the timer itself");
        assert_eq!(a.backend_name(), "joy-ai", "still online");
        // Not one of the phone's jobs: the PC answers.
        assert_eq!(reply(a.ask("hello", &mut p).unwrap()), "Hi from your PC.");
    }

    /// Opening an app and calling someone in the contacts are set up on the phone too;
    /// the call still waits for Yes, and a call to anyone else goes to the PC.
    #[test]
    fn opening_an_app_and_calling_a_contact_stay_on_the_phone() {
        let asked = |text: &str, known: bool| {
            /// A PC that notes when it is asked.
            struct Asked(Arc<AtomicBool>);
            impl AiBackend for Asked {
                fn name(&self) -> &str { "joy-ai" }
                fn next_step(&mut self, _h: &[Msg], _t: &[ToolSpec]) -> Result<Step, String> { self.0.store(true, Ordering::SeqCst); Ok(Step::Reply("From your PC.".into())) }
            }
            let (mut f, pc) = { let pc = Arc::new(AtomicBool::new(false)); (Fallback::with(Box::new(Asked(pc.clone()))), pc) };
            f.quick_for_test = Some(true);
            crate::set_quick_call(known);
            let step = f.next_step(&[Msg::User { text: text.into() }], &crate::tools::catalog());
            crate::set_quick_call(false);
            (step, pc.load(Ordering::SeqCst))
        };
        let (step, pc) = asked("open TikTok", false);
        assert!(matches!(step, Ok(Step::Call(ref c)) if c.name == "store.launch") && !pc, "{step:?}");
        let (step, pc) = asked("call Mom", true);
        assert!(matches!(step, Ok(Step::Call(ref c)) if c.name == "phone.dial") && !pc, "{step:?}");
        assert!(asked("call the pharmacy", false).1, "nobody the phone knows: the PC works it out");
    }

    /// The tuned model on the phone ("Joy mini") takes a quick job the simple
    /// rules don't know the wording of, and nothing it writes can reach past
    /// the short list of safe phone tools.
    #[test]
    fn the_tuned_model_takes_quick_jobs_in_other_words() {
        fn mini(request: &str) -> Option<String> {
            Some(match request {
                r if r.contains("countdown") => r#" {"tool":"clock.timer","args":{"duration":"10 minutes"}}"#.into(),
                r if r.contains("ping") => r#" {"tool":"sms.send","args":{"to":"Mom","body":"hi"}}"#.into(),
                _ => r#" {"pc":1}"#.into(),
            })
        }
        let online = Arc::new(AtomicBool::new(true));
        let mut f = Fallback::with(Box::new(Pc(online.clone())));
        f.quick_for_test = Some(true);
        f.mini_for_test = Some(mini);
        let mut a = Agent::new(Box::new(f));
        let mut p = Phone(vec![]);
        let t = reply(a.ask("give me a ten minute countdown", &mut p).unwrap());
        assert!(!t.contains("PC"), "{t}");
        assert_eq!(p.0.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["clock.timer"], "the phone set it, the PC was not asked");
        // A text is never the tuned model's to send: the PC gets the request.
        assert_eq!(reply(a.ask("ping Mom for me", &mut p).unwrap()), "Hi from your PC.");
        assert_eq!(reply(a.ask("how are you today", &mut p).unwrap()), "Hi from your PC.");
        assert_eq!(p.0.len(), 1);
        // Once the PC is known to be out of reach, the offline helper asks it too.
        online.store(false, Ordering::SeqCst);
        let t = reply(a.ask("how are you today", &mut p).unwrap());
        assert!(t.contains("can't reach your PC"), "{t}");
        assert_eq!(a.backend_name(), "local");
        let t = reply(a.ask("give me a ten minute countdown", &mut p).unwrap());
        assert_eq!(p.0.len(), 2, "{t}");
        assert_eq!(p.0[1].name, "clock.timer");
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
        assert_eq!(reply(a.ask("hello there Joy", &mut Phone(vec![])).unwrap()), NEEDS_PC);
        // A bigger job is kept for later, word for word, not refused.
        let mut p = Phone(vec![]);
        let t = reply(a.ask("write an email to the supplier about the flower order", &mut p).unwrap());
        assert_eq!(t, SAVED);
        assert_eq!((p.0[0].name.as_str(), p.0[0].args["text"].as_str()), ("later.save", Some("write an email to the supplier about the flower order")));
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
    fn the_badge_clears_when_the_pc_answers_a_look() {
        let flag = Arc::new(AtomicBool::new(false));
        let mut f = Fallback::with(Box::new(Pc(flag.clone())));
        let h = [Msg::User { text: "hello".into() }];
        f.next_step(&h, &[]).unwrap();
        assert_eq!(f.name(), "local", "Offline AI");
        // The PC comes back and the app's regular look finds it: no request needed.
        flag.store(true, Ordering::SeqCst);
        pc_answered();
        assert!(!f.offline());
        assert_ne!(f.name(), "local");
        // And the next request goes straight to the PC, inside the retry wait.
        assert_eq!(f.next_step(&h, &[]).unwrap(), Step::Reply("Hi from your PC.".into()));
        // A look answering says nothing about credit: that waits for a request.
        f.offline_since = Some(Instant::now());
        f.reached_then = reached();
        f.no_credit = true;
        pc_answered();
        assert_eq!(f.name(), "local:credit");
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
        assert_eq!(reply(a.ask("what's the meaning of life", &mut Phone(vec![])).unwrap()), SAVED);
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
        assert_eq!(reply(a.ask("what's the meaning of life", &mut Phone(vec![])).unwrap()), SAVED_CREDIT);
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
    fn sorts_jobs_questions_and_small_talk() {
        for t in ["Joy, can you please write a poem for Mom", "Draft a reply to Sam", "make me a flyer for Saturday", "look at my CRM and find late payers", "reschedule Friday's meeting", "plan a trip to Tucson"] { assert!(is_big_job(t), "{t}") }
        for t in ["who won the World Series in 2019", "what's the capital of Peru?", "how are pearls made", "why is the sky blue"] { assert!(!is_big_job(t), "{t}"); assert!(web_question(t).is_some(), "{t}") }
        assert_eq!(web_question("Joy, look up tamale recipes").as_deref(), Some("tamale recipes"));
        // Nothing about the owner or their people goes to a search engine.
        for t in ["what did my doctor say", "when is our anniversary", "what does Sam owe me", "how are you today", "look up my ex", "What\u{2019}s he like at work"] { assert_eq!(web_question(t), None, "{t}") }
        assert!(is_chat("Hello Joy!") && is_chat("thanks so much for that") && !is_chat("tell me a long story"));
    }

    /// A phone whose web search works, or has no signal at all.
    struct Web { up: bool, calls: Vec<ToolCall> }
    impl ToolHost for Web {
        fn execute(&mut self, c: &ToolCall) -> Result<Value, String> {
            self.calls.push(c.clone());
            match c.name.as_str() {
                "web.search" if self.up => Ok(json!({ "text": "1. Lima (example.org): Capital of Peru.\n2. b\n3. c\n4. d", "results": [{ "title": "Lima" }] })),
                "web.search" => Err("no signal".into()),
                _ => Ok(json!({ "saved": true })),
            }
        }
    }

    #[test]
    fn questions_go_to_the_web_then_are_saved() {
        let (mut a, _) = agent(false);
        let mut w = Web { up: true, calls: vec![] };
        let t = reply(a.ask("what's the capital of Peru?", &mut w).unwrap());
        assert!(t.starts_with(WEB_NOTE) && t.contains("Lima (example.org)") && !t.contains("4. d"), "{t}");
        assert_eq!(w.calls[0].args["query"], "what's the capital of peru");
        assert_eq!(w.calls.len(), 1);
        w = Web { up: false, calls: vec![] };
        assert_eq!(reply(a.ask("what's the capital of Peru?", &mut w).unwrap()), SAVED);
        assert_eq!(w.calls.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["web.search", "later.save"]);
    }

    #[test]
    fn a_job_lost_partway_is_not_done_twice() {
        let mut f = Fallback::with(Box::new(Pc(Arc::new(AtomicBool::new(false)))));
        let h = [Msg::User { text: "write a note and text Sam".into() }, Msg::Tool { call: ToolCall { name: "sms.send".into(), args: json!({}) }, result: json!({ "ok": true }) }];
        assert_eq!(f.next_step(&h, &crate::tools::catalog()).unwrap(), Step::Reply(PARTWAY.into()));
    }

    /// A JoyCreate that answers every chat with `says`, or is up with its AI out of credit.
    fn place(says: &'static str) -> String {
        use std::io::Write;
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || for s in l.incoming().flatten() {
            let mut s = s;
            let mut first = [0u8; 4]; let _ = s.peek(&mut first);
            crate::remote::read_request(&s);
            let (status, body) = if &first == b"GET " { ("200 OK", json!({ "data": [{ "id": "joy-ai" }] })) }
                else if says.is_empty() { ("402 Payment Required", json!({ "error": { "message": "Your credit balance is too low." } })) }
                else { ("200 OK", json!({ "choices": [{ "message": { "content": says } }] })) };
            let body = body.to_string();
            let _ = s.write_all(format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
        });
        format!("http://127.0.0.1:{port}/v1")
    }
    fn dead() -> String { format!("http://127.0.0.1:{}/v1", std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()) }

    #[test]
    fn the_cloud_answers_when_the_pc_cannot() {
        let (pc, cloud) = (dead(), place("Hi from the cloud."));
        set_places(vec![(pc.clone(), "pc".into()), (dead(), "pc".into()), (cloud, "cloud".into())]);
        let mut a = Agent::new(Box::new(Fallback::new(RemoteBackend::joy(&pc, "pc", "joy-ai"))));
        assert_eq!(reply(a.ask("write a poem", &mut Phone(vec![])).unwrap()), "Hi from the cloud.");
        assert_eq!(a.backend_name(), "joy-ai", "not offline");
        assert_eq!(reply(a.ask("another", &mut Phone(vec![])).unwrap()), "Hi from the cloud.");
    }

    #[test]
    fn the_cloud_takes_over_when_the_pc_is_out_of_credit() {
        let (pc, cloud) = (place(""), place("Hi from the cloud."));
        set_places(vec![(pc.clone(), "pc".into()), (cloud, "cloud".into())]);
        let mut a = Agent::new(Box::new(Fallback::new(RemoteBackend::joy(&pc, "pc", "joy-ai"))));
        assert_eq!(reply(a.ask("write a poem", &mut Phone(vec![])).unwrap()), "Hi from the cloud.");
        // With no cloud there is nowhere else to go.
        set_places(vec![(pc.clone(), "pc".into())]);
        let mut a = Agent::new(Box::new(Fallback::new(RemoteBackend::joy(&pc, "pc", "joy-ai"))));
        assert_eq!(reply(a.ask("write a poem", &mut Phone(vec![])).unwrap()), SAVED_CREDIT);
    }

    #[test]
    fn goes_back_to_the_pc_once_a_look_finds_it() {
        let mut f = Fallback::with(Box::new(Pc(Arc::new(AtomicBool::new(true)))));
        struct Cloud;
        impl AiBackend for Cloud {
            fn name(&self) -> &str { "joy-ai" }
            fn next_step(&mut self, _h: &[Msg], t: &[ToolSpec]) -> Result<Step, String> { assert!(!t.iter().any(|t| t.name == "later.save")); Ok(Step::Reply("cloud".into())) }
        }
        f.stand_in = Some((Box::new(Cloud), reached()));
        let h = [Msg::User { text: "write a poem".into() }];
        let t = crate::tools::catalog();
        assert_eq!(f.next_step(&h, &t).unwrap(), Step::Reply("cloud".into()));
        pc_answered();
        assert_eq!(f.next_step(&h, &t).unwrap(), Step::Reply("Hi from your PC.".into()));
    }

    /// A job that may have arrived is never sent again by itself; one that surely didn't is kept.
    #[test]
    fn a_job_that_may_have_arrived_is_told_apart() {
        let e = RemoteBackend::joy(&dead(), "k", "joy-ai").atom_start("x").unwrap_err();
        assert!(never_reached(&e) && !may_have_it(&e), "{e}");
        // The PC takes the request, then the connection drops.
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", l.local_addr().unwrap());
        std::thread::spawn(move || for s in l.incoming().flatten() { crate::remote::read_request(&s) });
        let e = RemoteBackend::joy(&url, "k", "joy-ai").atom_start("x").unwrap_err();
        assert!(may_have_it(&e) && !never_reached(&e), "{e}");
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
