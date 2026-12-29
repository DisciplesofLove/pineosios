//! Small fun Joy does by herself, at once and without the PC: a joke, a coin,
//! dice, the magic ball. Games open on the page (play.js); see `spacetalk::Cmd::Play`.
use std::hash::{BuildHasher, Hasher};

pub const JOKES: &str = include_str!("jokes.json");

/// A number below `n`, different each time (nothing here needs to be hard to guess).
fn pick(n: usize) -> usize { std::collections::hash_map::RandomState::new().build_hasher().finish() as usize % n.max(1) }

/// Jokes come in a row from a random start, so none repeats until all have been told.
fn joke() -> String {
    static NEXT: std::sync::Mutex<Option<usize>> = std::sync::Mutex::new(None);
    let all: Vec<String> = serde_json::from_str(JOKES).unwrap_or_default();
    if all.is_empty() { return "I'm all out of jokes.".into() }
    let mut next = NEXT.lock().unwrap_or_else(|e| e.into_inner());
    let at = next.unwrap_or_else(|| pick(all.len())) % all.len();
    *next = Some(at + 1);
    all[at].clone()
}

const BALL: [&str; 10] = ["Yes, for sure.", "It looks that way.", "The stars say yes.", "Ask me again later.", "Hmm, hard to see right now.",
    "I wouldn't count on it.", "The stars say no.", "Not this time.", "Signs point to yes.", "Only if you smile first."];

/// Joy's answer, when the words are one of these and nothing more ("a joke about cats" is for her AI).
pub fn answer(text: &str) -> Option<String> {
    let mut l = text.trim().to_lowercase().replace('’', "'");
    for p in ["hey joy", "joy", "please", "can you", "could you"] {
        if let Some(r) = l.strip_prefix(p).filter(|r| r.starts_with([' ', ','])) { l = r.trim_start_matches([',', ' ']).to_string() }
    }
    let l = l.trim_end_matches(['.', '!', '?', ' ']);
    let l = l.strip_suffix(" please").unwrap_or(l).trim_end_matches(',');
    let l = l.strip_suffix(" for me").unwrap_or(l);
    if matches!(l, "tell me a joke" | "tell a joke" | "tell me another joke" | "tell me another one" | "another joke" | "joke" | "make me laugh" | "know any jokes" | "do you know any jokes" | "got any jokes" | "say something funny" | "tell me something funny") {
        return Some(joke());
    }
    if matches!(l, "flip a coin" | "toss a coin" | "flip the coin" | "flip a quarter" | "coin flip" | "coin toss" | "heads or tails" | "flip it again") {
        return Some(if pick(2) == 0 { "🪙 Heads!" } else { "🪙 Tails!" }.into());
    }
    let dice = l.strip_prefix("roll ").or_else(|| l.strip_prefix("throw ")).and_then(|r| match r {
        "a die" | "the die" | "a dice" | "one die" | "one dice" => Some(1),
        "the dice" | "dice" | "two dice" | "2 dice" | "a pair of dice" => Some(2),
        "three dice" | "3 dice" => Some(3), "four dice" | "4 dice" => Some(4), "five dice" | "5 dice" => Some(5),
        _ => None,
    });
    if let Some(n) = dice {
        let rolls: Vec<usize> = (0..n).map(|_| pick(6) + 1).collect();
        if n == 1 { return Some(format!("🎲 You rolled a {}.", rolls[0])) }
        let each: Vec<String> = rolls.iter().map(|r| r.to_string()).collect();
        return Some(format!("🎲 {} and {}. That makes {}.", each[..n - 1].join(", "), each[n - 1], rolls.iter().sum::<usize>()));
    }
    if l.contains("magic 8 ball") || l.contains("magic eight ball") || l.contains("magic ball") { return Some(format!("🎱 {}", BALL[pick(BALL.len())])) }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn answers_small_fun_and_nothing_else() {
        let all: Vec<String> = serde_json::from_str(JOKES).unwrap();
        let told: std::collections::HashSet<String> = (0..all.len()).map(|_| answer("Tell me a joke!").unwrap()).collect();
        assert_eq!(told.len(), all.len(), "no joke repeats until all are told");
        for q in ["Flip a coin", "Hey Joy, flip a coin please", "heads or tails?"] { assert!(answer(q).unwrap().starts_with("🪙"), "{q}") }
        let two = answer("roll the dice").unwrap();
        let n: Vec<usize> = two.split(|c: char| !c.is_ascii_digit()).filter_map(|w| w.parse().ok()).collect();
        assert!(n.len() == 3 && n[0] + n[1] == n[2] && n[..2].iter().all(|d| (1..=6).contains(d)), "{two}");
        assert!(answer("magic 8 ball, will it rain?").unwrap().starts_with("🎱"));
        for q in ["tell me a joke about cats", "text Sam a joke", "remind me to flip a coin", "roll the window up", "joyful", "how are you"] { assert_eq!(answer(q), None, "{q}") }
    }
}
