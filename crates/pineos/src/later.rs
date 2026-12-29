//! Saved for later: what the owner asked while the PC was out of reach.
//!
//! Two kinds, kept in order in `joy-later.json`:
//! * a request for Joy (`pc` false): asked again, word for word, once the PC
//!   answers. Calls, texts and anything else that needs the owner's OK still
//!   ask first;
//! * a job for the PC itself (`pc` true): handed to ATOM there, which asks
//!   the owner before anything is sent.
//!
//! The owner sees the list on the rundown and can take anything off it.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// The most kept at once.
const MOST: usize = 20;
/// A request that failed this often (with the PC answering) is given up on, and said so.
pub const TRIES: u32 = 3;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Job {
    pub id: u64,
    /// When the owner asked, in ms since 1970.
    pub at: i64,
    pub text: String,
    #[serde(default)] pub pc: bool,
    #[serde(default)] pub tries: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Later { pub next: u64, pub items: Vec<Job> }

impl Later {
    /// Keep `text` for later. The same words already waiting are kept once.
    pub fn save(&mut self, text: &str, pc: bool, now: i64) -> Result<Job, String> {
        let text = text.trim();
        if text.is_empty() { return Err("There's nothing to save.".into()) }
        if let Some(j) = self.items.iter().find(|j| j.pc == pc && j.text.eq_ignore_ascii_case(text)) { return Ok(j.clone()) }
        if self.items.len() >= MOST { return Err(format!("{MOST} jobs are already saved for your PC. Take one off in My day first.")) }
        self.next += 1;
        let job = Job { id: self.next, at: now, text: text.into(), pc, tries: 0 };
        self.items.push(job.clone());
        Ok(job)
    }

    pub fn remove(&mut self, id: u64) -> Option<Job> {
        let i = self.items.iter().position(|j| j.id == id)?;
        Some(self.items.remove(i))
    }

    pub fn list(&self) -> Value {
        let text = match self.items.len() {
            0 => "Nothing is saved for your PC.".to_string(),
            _ => format!("Saved for when your PC is back:\n{}", self.items.iter().enumerate().map(|(i, j)| format!("{}. {}", i + 1, j.text)).collect::<Vec<_>>().join("\n")),
        };
        json!({ "jobs": self.items, "text": text })
    }
}

impl Job {
    /// What Joy is told along with a saved request: when it was asked, so
    /// "tonight" and "in an hour" are read from then.
    pub fn note(&self) -> String {
        let when = pine_apps::store::in_words(self.at);
        format!("The owner asked this {when}, while their PC couldn't be reached. The phone saved it and is asking for it now, so do it now. Times in it (today, tonight, tomorrow, in an hour) count from when it was asked; if that has passed, say so instead of doing it.")
    }

    /// Its name in the news: the first words of what was asked.
    pub fn name(&self) -> String {
        let mut t: String = self.text.chars().take(60).collect();
        if self.text.chars().count() > 60 { t.push('…') }
        format!("You asked \"{t}\"")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_each_request_once_and_in_order() {
        let mut l = Later::default();
        let a = l.save("Write a poem for Mom", false, 5).unwrap();
        assert_eq!(l.save("write a poem for mom", false, 9).unwrap(), a, "asked twice, saved once");
        l.save("book the van", true, 6).unwrap();
        assert_eq!(l.items.iter().map(|j| j.text.as_str()).collect::<Vec<_>>(), ["Write a poem for Mom", "book the van"]);
        assert!(l.remove(a.id).is_some() && l.remove(a.id).is_none());
        // A number is never used twice, so an old "Don't do it" can't hit a newer job.
        assert!(l.save("another", false, 7).unwrap().id > a.id + 1);
    }

    #[test]
    fn says_when_full() {
        let mut l = Later::default();
        for i in 0..MOST { l.save(&format!("job {i}"), false, 0).unwrap(); }
        assert!(l.save("one more", false, 0).is_err());
        assert!(l.save("job 3", false, 0).is_ok(), "one already saved is fine");
    }
}
