//! What Joy remembers about the owner: themselves, people, places and habits.
//! Kept on the phone only, in `joy-memory.json`, and shown in Settings >
//! "What Joy remembers", where the owner can change or delete any of it.
//!
//! Before each request, [`Memory::relevant`] picks the few facts that bear on
//! it (a name in the request, or facts about the owner) and the agent gets
//! them with the request, so "text Mom" and "directions home" just work.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// The most facts kept.
const KEEP: usize = 500;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Fact {
    pub id: u64,
    /// me, person, place, routine or other.
    pub kind: String,
    /// Who or what it's about: "Mom", "home", "gym". "me" for the owner.
    pub name: String,
    pub fact: String,
    /// When it was remembered (ms since 1970).
    pub at: i64,
    /// A place's spot on the map, when it was saved where the phone was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lat: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lon: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Memory { pub next: u64, pub facts: Vec<Fact> }

fn kind_of(k: &str, name: &str) -> String {
    let k = k.trim().to_lowercase();
    let n = name.trim().to_lowercase();
    if matches!(n.as_str(), "me" | "myself" | "i" | "owner" | "the owner") { return "me".into() }
    match k.as_str() {
        "me" | "person" | "place" | "routine" => k,
        "people" | "contact" | "family" | "friend" => "person".into(),
        "location" | "address" => "place".into(),
        "habit" | "preference" => "routine".into(),
        _ => "other".into(),
    }
}

/// Lower case words, for matching names against a request.
fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty())
        .map(|w| w.trim_end_matches("'s").to_string()).collect()
}

/// `name` ("Aunt Sue", "home") is said in `text`, as whole words.
fn mentions(text_words: &[String], name: &str) -> bool {
    let n = words(name);
    !n.is_empty() && text_words.windows(n.len()).any(|w| w == n.as_slice())
}

impl Memory {
    fn id(&mut self) -> u64 { self.next += 1; self.next }

    fn row(f: &Fact) -> Value {
        json!({ "id": f.id, "kind": f.kind, "name": f.name, "fact": f.fact, "at": f.at, "map": f.lat.is_some() })
    }

    /// Remember one fact. The same fact twice is kept once.
    pub fn remember(&mut self, kind: &str, name: &str, fact: &str) -> Result<Value, String> {
        let name = name.trim();
        let fact = fact.trim();
        if name.is_empty() || fact.is_empty() { return Err("What should I remember, and about whom?".into()) }
        let kind = kind_of(kind, name);
        let name = if kind == "me" { "me".to_string() } else { name.chars().take(60).collect() };
        if let Some(f) = self.facts.iter().find(|f| f.name.eq_ignore_ascii_case(&name) && f.fact.eq_ignore_ascii_case(fact)) {
            return Ok(json!({ "id": f.id, "already": true }));
        }
        let id = self.id();
        self.facts.push(Fact { id, kind, name, fact: fact.chars().take(400).collect(), at: pine_apps::store::now_ms(), lat: None, lon: None });
        if self.facts.len() > KEEP { self.facts.remove(0); }
        Ok(json!({ "id": id, "remembered": true }))
    }

    /// Remember a place by where the phone is now.
    pub fn place_here(&mut self, name: &str, lat: f64, lon: f64) -> Result<Value, String> {
        let name = name.trim().trim_start_matches("my ").trim();
        if name.is_empty() { return Err("What should I call this place?".into()) }
        // A place has one spot: saving it again moves it.
        self.facts.retain(|f| !(f.kind == "place" && f.lat.is_some() && f.name.eq_ignore_ascii_case(name)));
        let id = self.id();
        self.facts.push(Fact { id, kind: "place".into(), name: name.into(), fact: format!("{name} is at {lat:.5}, {lon:.5}"), at: pine_apps::store::now_ms(), lat: Some(lat), lon: Some(lon) });
        Ok(json!({ "id": id, "place": name, "lat": lat, "lon": lon }))
    }

    /// A saved place's spot on the map.
    pub fn spot(&self, name: &str) -> Option<(f64, f64)> {
        let name = name.trim().trim_start_matches("my ").trim();
        self.facts.iter().rev().find(|f| f.kind == "place" && f.name.eq_ignore_ascii_case(name)).and_then(|f| Some((f.lat?, f.lon?)))
    }

    /// Where to send directions for a place name: its spot, or an address
    /// the owner told Joy ("home is 12 Oak St").
    pub fn directions_to(&self, name: &str) -> Option<String> {
        if let Some((lat, lon)) = self.spot(name) { return Some(format!("{lat},{lon}")) }
        let name = name.trim().trim_start_matches("my ").trim();
        let f = self.facts.iter().rev().find(|f| f.kind == "place" && f.name.eq_ignore_ascii_case(name))?;
        // "home is 12 Oak St, Casa Grande" / "12 Oak St": the part with a house number.
        let t = f.fact.trim();
        let after_is = t.split_once(" is at ").or_else(|| t.split_once(" is ")).map(|(_, r)| r).unwrap_or(t);
        after_is.chars().any(|c| c.is_ascii_digit()).then(|| after_is.trim().trim_end_matches('.').to_string())
    }

    pub fn recall(&self, query: &str) -> Vec<&Fact> {
        let q = query.trim().to_lowercase();
        let qw = words(&q);
        self.facts.iter().rev().filter(|f| q.is_empty() || f.name.to_lowercase() == q
            || mentions(&words(&f.name), &q) || mentions(&qw, &f.name)
            || f.fact.to_lowercase().contains(&q)).take(40).collect()
    }

    /// Forget one fact by id, or everything about a name.
    pub fn forget(&mut self, id: Option<u64>, query: &str) -> Result<usize, String> {
        let before = self.facts.len();
        match id {
            Some(id) => self.facts.retain(|f| f.id != id),
            None => {
                let q = query.trim();
                if q.is_empty() { return Err("What should I forget?".into()) }
                self.facts.retain(|f| !f.name.eq_ignore_ascii_case(q) && !f.fact.eq_ignore_ascii_case(q));
            }
        }
        let n = before - self.facts.len();
        if n == 0 { return Err(format!("I don't remember anything about {}.", if query.trim().is_empty() { "that" } else { query.trim() })) }
        Ok(n)
    }

    /// Change a fact's words (Settings > What Joy remembers).
    pub fn edit(&mut self, id: u64, fact: &str) -> Result<Value, String> {
        let fact = fact.trim();
        if fact.is_empty() { self.forget(Some(id), "")?; return Ok(json!({ "deleted": id })) }
        let f = self.facts.iter_mut().find(|f| f.id == id).ok_or("That's no longer in the list.")?;
        f.fact = fact.chars().take(400).collect();
        Ok(json!({ "id": id, "fact": f.fact }))
    }

    /// The facts that bear on `text`, one per line, for the agent. Facts
    /// about the owner always come; others when their name is in the request.
    pub fn relevant(&self, text: &str) -> String {
        let tw = words(text);
        let mut out: Vec<String> = Vec::new();
        for f in self.facts.iter().rev() {
            let hit = f.kind == "me" || mentions(&tw, &f.name);
            if !hit { continue }
            let line = if f.kind == "me" { format!("- About the owner: {}", f.fact) } else { format!("- {} ({}): {}", f.name, f.kind, f.fact) };
            if !out.contains(&line) { out.push(line) }
            if out.len() >= 12 { break }
        }
        out.reverse();
        out.join("\n")
    }

    pub fn list(&self) -> Value { json!(self.facts.iter().rev().map(Self::row).collect::<Vec<_>>()) }

    /// The `memory.*` bus methods (and agent tools). `here` needs the
    /// phone's location, so the system service handles it.
    pub fn handle(&mut self, method: &str, a: &Value) -> Result<(Value, bool), String> {
        let s = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or("");
        Ok(match method {
            "remember" | "add" => (self.remember(s("kind"), s("name"), s("fact"))?, true),
            "recall" | "list" if s("query").is_empty() => (self.list(), false),
            "recall" | "list" => (json!(self.recall(s("query")).into_iter().map(Self::row).collect::<Vec<_>>()), false),
            "forget" | "delete" => { let n = self.forget(a.get("id").and_then(Value::as_u64), s("query"))?; (json!({ "forgot": n }), true) }
            "edit" => (self.edit(a.get("id").and_then(Value::as_u64).ok_or("missing 'id'")?, s("fact"))?, true),
            "where" => (json!({ "to": self.directions_to(s("name")) }), false),
            m => return Err(format!("unknown memory method '{m}'")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_once_and_recalls_by_name() {
        let mut m = Memory::default();
        m.remember("person", "Mom", "Her name is Linda").unwrap();
        let again = m.remember("person", "Mom", "her name is linda").unwrap();
        assert_eq!(again["already"], true);
        m.remember("person", "Sam", "Sam is my brother").unwrap();
        assert_eq!(m.recall("mom").len(), 1);
        assert_eq!(m.recall("").len(), 2);
    }

    #[test]
    fn relevant_picks_names_in_the_request_and_facts_about_me() {
        let mut m = Memory::default();
        m.remember("me", "me", "I drink oat milk").unwrap();
        m.remember("person", "Mom", "Mom's number is her cell, not the house").unwrap();
        m.remember("person", "Aunt Sue", "Aunt Sue lives in Tucson").unwrap();
        m.remember("place", "gym", "The gym is Planet Fitness on Main").unwrap();
        let r = m.relevant("Text Mom I'm running late");
        assert!(r.contains("oat milk") && r.contains("Mom (person)"), "{r}");
        assert!(!r.contains("Tucson") && !r.contains("gym"), "{r}");
        assert!(m.relevant("when is aunt sue's birthday").contains("Tucson"));
        // A name inside another word doesn't count.
        assert!(!m.relevant("gymnastics on tv").contains("Planet"));
    }

    #[test]
    fn places_give_directions() {
        let mut m = Memory::default();
        m.remember("place", "work", "Work is 2096 N Pebble Beach Dr, Casa Grande").unwrap();
        assert_eq!(m.directions_to("work").as_deref(), Some("2096 N Pebble Beach Dr, Casa Grande"));
        m.place_here("home", 32.9, -111.7).unwrap();
        m.place_here("my home", 32.95, -111.75).unwrap();
        assert_eq!(m.facts.iter().filter(|f| f.name == "home").count(), 1, "saving again moves it");
        assert_eq!(m.directions_to("home").as_deref(), Some("32.95,-111.75"));
        assert_eq!(m.directions_to("the moon"), None);
    }

    #[test]
    fn forget_and_edit() {
        let mut m = Memory::default();
        let id = m.remember("person", "Sam", "likes jazz").unwrap()["id"].as_u64().unwrap();
        m.edit(id, "likes blues").unwrap();
        assert_eq!(m.facts[0].fact, "likes blues");
        assert!(m.forget(None, "nobody").is_err());
        assert_eq!(m.forget(None, "sam").unwrap(), 1);
        assert!(m.facts.is_empty());
    }
}
