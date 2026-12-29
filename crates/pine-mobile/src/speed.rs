//! How fast Joy answers, measured on this phone.
//!
//! Every request leaves one line: how long Joy took to work the answer out,
//! which step took longest, and (for a spoken request) how long it was from
//! the end of the owner's words to the first word Joy said. No request text
//! is kept, only times. Settings > "How fast Joy is" shows the newest ones.

use pine_agent::stream::Timing;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Seconds since 1970.
    pub at: u64,
    /// Asked out loud.
    pub aloud: bool,
    /// Done on the phone itself, with nothing sent to the PC or the cloud.
    pub quick: bool,
    /// Working the answer out, start to finish, in ms.
    pub think: u64,
    /// Each step and its ms: a model's answer ("joy-ai") or a tool ("clock.timer").
    #[serde(default)]
    pub steps: Vec<(String, u64)>,
    /// From the start of the work to the first sentence handed to the voice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_word: Option<u64>,
    /// From the end of the owner's words to Joy's voice starting, as the phone heard it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<u64>,
}

const KEEP: usize = 60;

fn path() -> std::path::PathBuf { pine_core::runtime_dir().join("joy-speed.json") }

pub fn list() -> Vec<Entry> {
    std::fs::read_to_string(path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save(mut all: Vec<Entry>) {
    if all.len() > KEEP { all.drain(..all.len() - KEEP); }
    if let Ok(s) = serde_json::to_string(&all) { let _ = std::fs::write(path(), s); }
}

/// One request is answered.
pub fn record(t: &Timing, aloud: bool, quick: bool) {
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let mut all = list();
    all.push(Entry { at, aloud, quick, think: t.total, steps: t.steps.clone(), first_word: t.first_word, voice: None });
    save(all);
}

/// The phone reports when Joy's voice started for the newest spoken request.
pub fn voiced(ms: u64) {
    let mut all = list();
    // A time over two minutes is a phone left lying, not an answer.
    if ms == 0 || ms > 120_000 { return }
    if let Some(e) = all.iter_mut().rev().find(|e| e.aloud) { if e.voice.is_none() { e.voice = Some(ms); save(all); } }
}

pub fn clear() { let _ = std::fs::remove_file(path()); }

fn secs(ms: u64) -> String {
    if ms < 950 { format!("{:.1} s", (ms as f64 / 100.0).round() / 10.0).replace("0.0 s", "under 0.1 s") } else { format!("{:.1} s", ms as f64 / 1000.0) }
}

/// A tool or a model in the owner's words.
fn step_name(name: &str) -> String {
    match name {
        "joy-ai" | "joycreate" => "your PC thinking".into(),
        "local" | "local:credit" => "the phone's helper".into(),
        n if n.contains('.') => format!("the step \"{}\"", n.replace('.', " ")),
        n => n.to_string(),
    }
}

/// What Settings says: the two targets, counted over the newest requests, and where the time goes.
pub fn summary(all: &[Entry]) -> Vec<String> {
    let mut out = Vec::new();
    let quick: Vec<&Entry> = all.iter().rev().filter(|e| e.quick).take(10).collect();
    if !quick.is_empty() {
        // For a spoken one, what counts is when her voice started; else how long the work took.
        let fast = quick.iter().filter(|e| e.voice.unwrap_or(e.think) < 1000).count();
        out.push(format!("Quick jobs on the phone: {fast} of the last {} were done in under a second.", quick.len()));
    }
    let pc: Vec<&Entry> = all.iter().rev().filter(|e| !e.quick && e.aloud && e.voice.is_some()).take(10).collect();
    if !pc.is_empty() {
        let fast = pc.iter().filter(|e| e.voice.unwrap_or(u64::MAX) <= 2000).count();
        let mut times: Vec<u64> = pc.iter().filter_map(|e| e.voice).collect();
        times.sort_unstable();
        out.push(format!("Other spoken answers: {fast} of the last {} started within two seconds. The usual wait was {}.", pc.len(), secs(times[times.len() / 2])));
    }
    // Where the time goes: the step that was slowest most often.
    let mut slow: Vec<(String, u64, u32)> = Vec::new();
    for e in all.iter().rev().filter(|e| !e.quick).take(20) {
        if let Some((name, ms)) = e.steps.iter().max_by_key(|s| s.1) {
            match slow.iter_mut().find(|s| &s.0 == name) { Some(s) => { s.1 += ms; s.2 += 1 } None => slow.push((name.clone(), *ms, 1)) }
        }
    }
    if let Some((name, ms, n)) = slow.iter().max_by_key(|s| s.2) {
        out.push(format!("The slowest part is most often {}, about {} each time.", step_name(name), secs(ms / *n as u64)));
    }
    if let Some(e) = all.last() {
        let mut last = format!("Last request: {} to work out", secs(e.think));
        if let Some(v) = e.voice { last += &format!(", {} until Joy spoke", secs(v)) }
        out.push(last + ".");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_the_two_targets_and_names_the_slow_step() {
        let e = |quick: bool, think: u64, voice: Option<u64>, steps: &[(&str, u64)]| Entry { at: 1, aloud: voice.is_some(), quick, think, voice, first_word: None, steps: steps.iter().map(|(n, m)| (n.to_string(), *m)).collect() };
        let all = vec![
            e(true, 40, Some(700), &[("clock.timer", 30)]),
            e(true, 60, None, &[]),
            e(true, 30, Some(1400), &[]),
            e(false, 5200, Some(1900), &[("joy-ai", 1500), ("weather.now", 300), ("joy-ai", 3400)]),
            e(false, 9000, Some(6100), &[("joy-ai", 9000)]),
        ];
        let s = summary(&all);
        assert_eq!(s[0], "Quick jobs on the phone: 2 of the last 3 were done in under a second.");
        assert!(s[1].starts_with("Other spoken answers: 1 of the last 2 started within two seconds."), "{}", s[1]);
        assert!(s[2].contains("your PC thinking"), "{}", s[2]);
        assert_eq!(s[3], "Last request: 9.0 s to work out, 6.1 s until Joy spoke.");
        assert!(summary(&[]).is_empty());
    }
}
