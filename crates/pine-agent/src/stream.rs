//! Joy's first words while the rest is still on its way, and how long each
//! part of an answer took.
//!
//! When a question was asked out loud, the answer from the PC is read as it
//! is written (`"stream": true`) and handed on a sentence at a time, so Joy
//! starts speaking before the whole answer exists. Typed questions are sent
//! and read whole, exactly as before.
//!
//! The same turn keeps a small stopwatch: every step (a model answer, a tool)
//! is marked, so "Joy feels slow" can be answered with which step was slow.

use std::sync::Mutex;
use std::time::Instant;

type Speaker = Box<dyn Fn(&str) + Send>;

/// The owner pressed Stop: the job in progress ends before its next step.
static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn stop() { STOP.store(true, std::sync::atomic::Ordering::SeqCst) }
pub fn stopped() -> bool { STOP.load(std::sync::atomic::Ordering::SeqCst) }

/// Who shows each step of a job as it starts (the phone's screen). Set once.
static STEPS: Mutex<Option<Speaker>> = Mutex::new(None);
pub fn set_steps(f: impl Fn(&str) + Send + 'static) { *STEPS.lock().unwrap_or_else(|e| e.into_inner()) = Some(Box::new(f)) }
/// A step is starting: its words, for the owner to follow along.
pub fn step(what: &str) { if let Some(f) = STEPS.lock().unwrap_or_else(|e| e.into_inner()).as_ref() { f(what) } }

struct Turn {
    began: Instant,
    last: Instant,
    marks: Vec<(String, u64)>,
    /// To first word handed to the speaker, in ms.
    first_word: Option<u64>,
    /// The words of the newest model answer that were handed on, as sent.
    spoken: String,
    /// The whole of that answer was handed on (nothing held back).
    whole: bool,
}

struct State { speaker: Option<Speaker>, aloud: bool, turn: Option<Turn> }

static STATE: Mutex<State> = Mutex::new(State { speaker: None, aloud: false, turn: None });

fn state() -> std::sync::MutexGuard<'static, State> { STATE.lock().unwrap_or_else(|e| e.into_inner()) }

/// Who says Joy's words as they arrive (the phone app's voice). Set once.
pub fn set_speaker(f: impl Fn(&str) + Send + 'static) { state().speaker = Some(Box::new(f)) }

/// A request begins. `aloud`: it was spoken, and the answer will be too.
pub fn begin(aloud: bool) {
    STOP.store(false, std::sync::atomic::Ordering::SeqCst);
    let mut s = state();
    let now = Instant::now();
    s.aloud = aloud && s.speaker.is_some();
    s.turn = Some(Turn { began: now, last: now, marks: Vec::new(), first_word: None, spoken: String::new(), whole: false });
}

/// Should the next model answer be read as it is written?
pub fn listening() -> bool { let s = state(); s.aloud && s.turn.is_some() }

/// One step of the turn is over: what it was, for the stopwatch.
pub fn mark(what: &str) {
    let mut s = state();
    if let Some(t) = s.turn.as_mut() {
        let now = Instant::now();
        let ms = now.duration_since(t.last).as_millis() as u64;
        t.last = now;
        t.marks.push((what.to_string(), ms));
    }
}

/// How one request went: each step with its time, the whole, and the time to Joy's first word.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Timing {
    pub steps: Vec<(String, u64)>,
    pub total: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_word: Option<u64>,
}

impl Timing {
    /// The step that took longest.
    pub fn slowest(&self) -> Option<&(String, u64)> { self.steps.iter().max_by_key(|s| s.1) }
}

/// The request is answered. `reply` is what Joy ends up saying; the answer
/// is `Some(true)` when all of it was already handed to the speaker.
pub fn end(reply: &str) -> (Timing, bool) {
    let mut s = state();
    s.aloud = false;
    let Some(t) = s.turn.take() else { return (Timing::default(), false) };
    let whole = t.whole && !t.spoken.trim().is_empty() && t.spoken.trim() == reply.trim();
    (Timing { steps: t.marks, total: t.began.elapsed().as_millis() as u64, first_word: t.first_word }, whole)
}

/// Words are cut where a sentence ends, so the voice never stops mid-phrase.
/// A long run without one is cut at a comma instead.
fn cut(buf: &str) -> Option<usize> {
    let b = buf.as_bytes();
    let mut comma = None;
    for (i, c) in buf.char_indices() {
        let after = i + c.len_utf8();
        let next_space = b.get(after).is_some_and(|n| n.is_ascii_whitespace());
        if matches!(c, '.' | '!' | '?' | '\n') && (c == '\n' || next_space) && buf[..after].trim().len() >= 8 {
            // "Dr. Lee", "3. Then": a short word or a number before the stop is no ending.
            let word = buf[..i].rsplit(|ch: char| ch.is_whitespace()).next().unwrap_or("");
            if c == '.' && (word.len() <= 2 || word.chars().all(|ch| ch.is_ascii_digit())) { continue }
            return Some(after);
        }
        if matches!(c, ',' | ';' | ':') && next_space && after >= 90 { comma = Some(after) }
    }
    comma.filter(|_| buf.len() >= 140)
}

/// What the voice should not read out: links, and the marks of formatting.
pub fn for_voice(text: &str) -> String {
    let mut out = String::new();
    for word in text.split_whitespace() {
        let w = word.trim_matches(|c| matches!(c, '*' | '_' | '`' | '#'));
        if w.is_empty() { continue }
        if !out.is_empty() { out.push(' ') }
        if w.starts_with("http://") || w.starts_with("https://") { out.push_str("the link on screen") } else { out.push_str(w) }
    }
    out
}

/// Reads one answer as it is written and hands on whole sentences.
pub struct Words { all: String, sent: usize, quiet: bool, live: bool }

impl Words {
    /// For the next model answer of the turn in progress.
    pub fn new() -> Self {
        let mut s = state();
        let live = s.aloud && s.turn.is_some();
        if let Some(t) = s.turn.as_mut() { t.spoken.clear(); t.whole = false }
        Words { all: String::new(), sent: 0, quiet: false, live }
    }

    /// The answer turned out to be a request for a tool: say no more of it.
    pub fn hush(&mut self) { self.quiet = true }

    /// More of the answer has arrived.
    pub fn push(&mut self, more: &str) {
        self.all.push_str(more);
        if self.quiet || !self.live { return }
        // A tool asked for in words (`{"tool": ...}`, or the same in a code block) is not for the voice.
        let start = self.all.trim_start();
        if self.sent == 0 && (start.is_empty() || start.starts_with('{') || start.starts_with('`')) {
            if !start.is_empty() { self.quiet = start.len() > 3 || start.starts_with('{') }
            return;
        }
        while let Some(n) = cut(&self.all[self.sent..]) {
            let part = self.all[self.sent..self.sent + n].to_string();
            self.sent += n;
            self.say(&part);
        }
    }

    /// The answer is complete: say what is left.
    pub fn finish(&mut self) {
        if self.quiet || !self.live { return }
        let rest = self.all[self.sent..].to_string();
        self.sent = self.all.len();
        if !rest.trim().is_empty() { self.say(&rest) }
        if let Some(t) = state().turn.as_mut() { t.whole = true }
    }

    fn say(&mut self, part: &str) {
        let words = for_voice(part);
        if words.is_empty() { return }
        let mut s = state();
        if let Some(t) = s.turn.as_mut() {
            if t.first_word.is_none() { t.first_word = Some(t.began.elapsed().as_millis() as u64) }
            t.spoken = self.all[..self.sent].to_string();
        }
        if let Some(f) = s.speaker.as_ref() { f(&words) }
    }

    pub fn text(&self) -> &str { &self.all }
}

impl Default for Words { fn default() -> Self { Self::new() } }

/// Tests in this crate and the ones that use it share the one speaker, so they take turns.
#[doc(hidden)]
pub fn test_lock() -> std::sync::MutexGuard<'static, ()> {
    static L: Mutex<()> = Mutex::new(());
    L.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex as M};

    fn heard() -> Arc<M<Vec<String>>> {
        let said = Arc::new(M::new(Vec::new()));
        let s = said.clone();
        set_speaker(move |t| s.lock().unwrap().push(t.to_string()));
        said
    }

    #[test]
    fn sentences_are_said_as_they_end() {
        let _l = test_lock();
        let said = heard();
        begin(true);
        let mut w = Words::new();
        w.push("It's sunny and 72 in Mesa");
        assert!(said.lock().unwrap().is_empty(), "nothing until the sentence ends");
        w.push(" today. Dr. Lee moved your");
        assert_eq!(*said.lock().unwrap(), ["It's sunny and 72 in Mesa today."]);
        w.push(" visit to 3 p.m. See **the page** at https://example.com/x for more");
        w.finish();
        assert_eq!(said.lock().unwrap().len(), 3, "{:?}", said.lock().unwrap());
        assert!(said.lock().unwrap()[2].contains("the page at the link on screen"), "{:?}", said.lock().unwrap());
        let reply = w.text().to_string();
        let (timing, whole) = end(&reply);
        assert!(whole && timing.first_word.is_some());
    }

    #[test]
    fn a_tool_request_or_a_typed_question_is_never_said() {
        let _l = test_lock();
        let said = heard();
        begin(true);
        let mut w = Words::new();
        w.push("{\"tool\":\"clock.timer\",");
        w.push("\"args\":{\"minutes\":5}}. Done. And more.");
        w.finish();
        assert!(said.lock().unwrap().is_empty());
        assert!(!end(w.text()).1);
        // Typed: nothing is spoken, whatever arrives.
        begin(false);
        let mut w = Words::new();
        w.push("Here you go. All done.");
        w.finish();
        assert!(said.lock().unwrap().is_empty() && !end(w.text()).1);
    }

    #[test]
    fn what_joy_says_in_the_end_must_match_to_count_as_said() {
        let _l = test_lock();
        let _said = heard();
        begin(true);
        let mut w = Words::new();
        w.push("One moment. ");
        w.finish();
        mark("joy-ai");
        mark("clock.timer");
        let (t, whole) = end("Your timer is set.");
        assert!(!whole, "another answer followed");
        assert_eq!(t.steps.len(), 2);
        assert_eq!(t.steps[0].0, "joy-ai");
    }
}
