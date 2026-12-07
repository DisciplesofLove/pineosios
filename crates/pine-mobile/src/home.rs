//! Home screens: which app tile sits on which screen, and which are grouped.
//!
//! A tile is named by a key: `app:clock` (built in), `web:telegram` (Joy
//! Store), `pkg:com.android.vending` (one of the phone's apps) or
//! `group:Games`. Only tiles the owner has moved are listed here; every other
//! tile stays on the first screen. The page arranges the tiles from this
//! (`bridge.js`, `arrange`).
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Slot {
    Item(String),
    Group { name: String, items: Vec<String> },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Home {
    pub pages: Vec<Vec<Slot>>,
    /// Tiles the owner took off the home screen (built-in and Joy Store apps; they stay in All apps).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<String>,
    /// Apps the owner put on the home screen that don't start there (the Craft apps, like `app:writer`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added: Vec<String>,
    /// Where the owner put a tile in Joy Space by dragging it: floor x, z around ATOM.
    /// A tile that moves to another screen forgets its spot.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub spots: std::collections::BTreeMap<String, [f32; 2]>,
    /// Each screen's name and world (Joy Space theme), by screen number. Missing: "Home" /
    /// "Screen N" in the galaxy.
    #[serde(default, rename = "screens", skip_serializing_if = "Vec::is_empty")]
    pub info: Vec<Screen>,
    /// The character standing in the middle of Joy Space ("" is ATOM).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub avatar: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Screen {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub theme: String,
}

/// Joy Space's worlds. The first is the default.
pub const THEMES: &[&str] = &["galaxy", "ocean", "forest", "sunset", "neon", "candy"];

/// The characters that can stand in the middle. The first (ATOM) is the default.
pub const AVATARS: &[(&str, &str)] = &[("atom", "ATOM"), ("pip", "Pip the cat"), ("kit", "Kit the fox"), ("astro", "Astro"), ("bloop", "Bloop"), ("nova", "Nova")];

/// Where a tile is: its screen, and its group when it is in one.
#[derive(Debug, Clone, PartialEq)]
pub struct Place { pub page: usize, pub group: Option<String> }

fn path() -> PathBuf { pine_core::runtime_dir().join("home.json") }

fn group_key(key: &str) -> Option<&str> { key.strip_prefix("group:") }

fn same(a: &str, b: &str) -> bool { a.trim().eq_ignore_ascii_case(b.trim()) }

impl Home {
    pub fn load() -> Self {
        std::fs::read(path()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self) { let _ = std::fs::write(path(), serde_json::to_vec(self).unwrap_or_default()); }

    /// Number of screens (always at least one).
    pub fn screens(&self) -> usize { self.pages.len().max(1) }

    pub fn groups(&self) -> Vec<String> {
        self.pages.iter().flatten().filter_map(|s| match s { Slot::Group { name, .. } => Some(name.clone()), _ => None }).collect()
    }

    /// A tile that was never moved is on the first screen.
    pub fn place(&self, key: &str) -> Place {
        for (page, slots) in self.pages.iter().enumerate() {
            for s in slots {
                match s {
                    Slot::Item(k) if k == key => return Place { page, group: None },
                    Slot::Group { name, .. } if group_key(key).is_some_and(|g| same(g, name)) => return Place { page, group: None },
                    Slot::Group { name, items } if items.iter().any(|k| k == key) => return Place { page, group: Some(name.clone()) },
                    _ => {}
                }
            }
        }
        Place { page: 0, group: None }
    }

    /// Take a tile (or a whole group) out of wherever it is.
    fn take(&mut self, key: &str) -> Slot {
        self.spots.remove(key);
        let mut found = None;
        for slots in self.pages.iter_mut() {
            if let Some(g) = group_key(key) {
                if let Some(i) = slots.iter().position(|s| matches!(s, Slot::Group { name, .. } if same(name, g))) { found = Some(slots.remove(i)) }
            } else {
                slots.retain(|s| !matches!(s, Slot::Item(k) if k == key));
                for s in slots.iter_mut() { if let Slot::Group { items, .. } = s { items.retain(|k| k != key) } }
            }
        }
        found.unwrap_or_else(|| Slot::Item(key.to_string()))
    }

    /// Empty groups go; empty screens at the end go, unless the owner (or Joy) named them.
    fn tidy(&mut self) {
        for slots in self.pages.iter_mut() { slots.retain(|s| !matches!(s, Slot::Group { items, .. } if items.is_empty())) }
        while self.pages.len() > 1 && self.pages.last().is_some_and(Vec::is_empty) && self.info.get(self.pages.len() - 1).is_none_or(|i| i.name.is_empty()) { self.pages.pop(); }
        self.info.truncate(self.screens());
        while self.info.last().is_some_and(|i| i.name.is_empty() && i.theme.is_empty()) { self.info.pop(); }
    }

    /// What screen `n` is called.
    pub fn name(&self, n: usize) -> String {
        match self.info.get(n).map(|i| i.name.trim()).filter(|s| !s.is_empty()) {
            Some(name) => name.to_string(),
            None if n == 0 => "Home".into(),
            None => format!("Screen {}", n + 1),
        }
    }

    /// Screen `n`'s world.
    pub fn theme(&self, n: usize) -> &str {
        self.info.get(n).map(|i| i.theme.as_str()).filter(|t| THEMES.contains(t)).unwrap_or(THEMES[0])
    }

    /// A screen by what the owner calls it: "Home", "work", "my Work screen", "screen 2", "the second".
    pub fn find_screen(&self, said: &str) -> Option<usize> {
        let mut w = said.trim().to_lowercase();
        for p in ["my ", "the ", "your "] { if let Some(r) = w.strip_prefix(p) { w = r.to_string() } }
        for s in [" screen", " page", " space"] { if let Some(r) = w.strip_suffix(s) { w = r.to_string() } }
        let w = w.trim();
        if w.is_empty() { return None }
        if let Some(n) = (0..self.screens()).find(|&n| self.name(n).to_lowercase() == w) { return Some(n) }
        if matches!(w, "home" | "main" | "first") { return Some(0) }
        let num = w.strip_prefix("screen ").or(w.strip_prefix("page ")).unwrap_or(w);
        let n = match num { "one" | "1" => 1, "two" | "2" | "second" => 2, "three" | "3" | "third" => 3, "four" | "4" | "fourth" => 4, "five" | "5" | "fifth" => 5, _ => num.parse().unwrap_or(0) };
        (n >= 1 && n <= self.screens()).then(|| n - 1)
    }

    /// A screen with this name (made at the end if there is none), in this world ("" keeps it).
    pub fn make_screen(&mut self, name: &str, theme: &str) -> usize {
        let name: String = name.trim().chars().take(20).collect();
        let n = match (0..self.screens()).find(|&n| same(&self.name(n), &name)) {
            Some(n) => n,
            None => {
                let n = self.screens();
                while self.pages.len() <= n { self.pages.push(vec![]) }
                n
            }
        };
        while self.info.len() <= n { self.info.push(Screen::default()) }
        if self.info[n].name.is_empty() && !(n == 0 && same(&name, "home")) { self.info[n].name = name }
        if THEMES.contains(&theme) { self.info[n].theme = theme.to_string() }
        n
    }

    pub fn name_screen(&mut self, n: usize, name: &str) {
        let name: String = name.trim().chars().take(20).collect();
        if n >= self.screens() { return }
        while self.info.len() <= n { self.info.push(Screen::default()) }
        self.info[n].name = name;
        self.tidy();
    }

    pub fn theme_screen(&mut self, n: usize, theme: &str) {
        if n >= self.screens() || !THEMES.contains(&theme) { return }
        while self.info.len() <= n { self.info.push(Screen::default()) }
        self.info[n].theme = theme.to_string();
    }

    /// Put a tile or a group on a screen (a new one when `page` is one past the last).
    pub fn move_to(&mut self, key: &str, page: usize) {
        let page = page.min(self.screens());
        let slot = self.take(key);
        while self.pages.len() <= page { self.pages.push(vec![]) }
        self.pages[page].push(slot);
        self.tidy();
    }

    /// Put a tile into a group, making the group on the tile's screen when it is new.
    pub fn group(&mut self, key: &str, name: &str) -> Result<String, String> {
        let name: String = name.trim().chars().take(20).collect();
        if name.is_empty() { return Err("Give the group a name.".into()) }
        if group_key(key).is_some() { return Err("A group can't go inside a group.".into()) }
        let page = self.place(key).page;
        self.take(key);
        let existing = self.pages.iter_mut().flatten().find_map(|s| match s { Slot::Group { name: n, items } if same(n, &name) => Some((n.clone(), items)), _ => None });
        let name = match existing {
            Some((n, items)) => { items.push(key.to_string()); n }
            None => {
                while self.pages.len() <= page { self.pages.push(vec![]) }
                self.pages[page].push(Slot::Group { name: name.clone(), items: vec![key.to_string()] });
                name
            }
        };
        self.tidy();
        Ok(name)
    }

    /// Take a tile out of its group, back onto that group's screen.
    pub fn ungroup(&mut self, key: &str) {
        let at = self.place(key);
        if at.group.is_none() { return }
        self.take(key);
        while self.pages.len() <= at.page { self.pages.push(vec![]) }
        self.pages[at.page].push(Slot::Item(key.to_string()));
        self.tidy();
    }

    pub fn rename(&mut self, old: &str, new: &str) -> Result<(), String> {
        let new: String = new.trim().chars().take(20).collect();
        if new.is_empty() { return Err("Give the group a name.".into()) }
        if !same(old, &new) && self.groups().iter().any(|g| same(g, &new)) { return Err(format!("There is already a group called {new}.")) }
        for s in self.pages.iter_mut().flatten() { if let Slot::Group { name, .. } = s { if same(name, old) { *name = new.clone() } } }
        let was: Vec<String> = self.spots.keys().filter(|k| group_key(k).is_some_and(|g| same(g, old))).cloned().collect();
        for k in was { if let Some(p) = self.spots.remove(&k) { self.spots.insert(format!("group:{new}"), p); } }
        Ok(())
    }

    /// Break a group up: its apps go back onto its screen.
    pub fn dissolve(&mut self, group: &str) {
        for slots in self.pages.iter_mut() {
            if let Some(i) = slots.iter().position(|s| matches!(s, Slot::Group { name, .. } if same(name, group))) {
                if let Slot::Group { items, .. } = slots.remove(i) { slots.extend(items.into_iter().map(Slot::Item)) }
            }
        }
        self.tidy();
    }

    /// Take a tile off the home screen; All apps still has it.
    pub fn remove(&mut self, key: &str) {
        self.take(key);
        self.added.retain(|k| k != key);
        if !self.hidden.iter().any(|k| k == key) { self.hidden.push(key.to_string()) }
        self.tidy();
    }

    /// Put a tile (back) on the home screen, on screen `page`. `extra`: it doesn't start there.
    pub fn add(&mut self, key: &str, page: usize, extra: bool) {
        self.hidden.retain(|k| k != key);
        if extra && !self.added.iter().any(|k| k == key) { self.added.push(key.to_string()) }
        self.move_to(key, page);
    }

    pub fn shows(&self, key: &str, extra: bool) -> bool {
        !self.hidden.iter().any(|k| k == key) && (!extra || self.added.iter().any(|k| k == key))
    }

    /// Keep where the owner put tiles (one screen's worth at a time; odd numbers are ignored).
    pub fn put(&mut self, spots: std::collections::BTreeMap<String, [f32; 2]>) {
        for (k, [x, z]) in spots {
            if k.is_empty() || !x.is_finite() || !z.is_finite() || x.hypot(z) > 12.0 { continue }
            self.spots.insert(k, [x, z]);
        }
    }

    /// Forget a tile that is gone from the phone.
    pub fn forget(&mut self, key: &str) { self.take(key); self.tidy(); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screens_and_groups() {
        let mut h = Home::default();
        assert_eq!(h.screens(), 1);
        assert_eq!(h.place("app:clock"), Place { page: 0, group: None });
        h.move_to("app:clock", 1);
        assert_eq!((h.screens(), h.place("app:clock").page), (2, 1));
        // A group starts on the tile's own screen and takes more tiles by name, whatever the case.
        assert_eq!(h.group("pkg:a", "Games").unwrap(), "Games");
        assert_eq!(h.group("pkg:b", " games ").unwrap(), "Games");
        assert_eq!(h.place("pkg:b"), Place { page: 0, group: Some("Games".into()) });
        assert_eq!(h.groups(), vec!["Games"]);
        // The whole group moves as one.
        h.move_to("group:Games", 1);
        assert_eq!(h.place("pkg:a"), Place { page: 1, group: Some("Games".into()) });
        h.rename("Games", "Play").unwrap();
        assert!(h.group("group:Play", "X").is_err() && h.group("pkg:c", "  ").is_err());
        h.ungroup("pkg:a");
        assert_eq!(h.place("pkg:a"), Place { page: 1, group: None });
        // The last app leaving a group removes it; an emptied last screen goes too.
        h.ungroup("pkg:b");
        assert!(h.groups().is_empty());
        for k in ["app:clock", "pkg:a", "pkg:b"] { h.move_to(k, 0) }
        assert_eq!(h.screens(), 1);
        h.group("pkg:a", "G").unwrap(); h.group("pkg:b", "G").unwrap();
        h.dissolve("g");
        assert_eq!(h.place("pkg:b"), Place { page: 0, group: None });
        let back: Home = serde_json::from_str(&serde_json::to_string(&h).unwrap()).unwrap();
        assert_eq!(back, h);
        // Off the home screen and back; an extra app lands where it is put.
        h.remove("app:clock");
        assert!(!h.shows("app:clock", false) && h.hidden == vec!["app:clock"]);
        h.add("app:clock", 0, false);
        assert!(h.shows("app:clock", false) && h.hidden.is_empty());
        assert!(!h.shows("app:writer", true));
        h.add("app:writer", 1, true);
        assert!(h.shows("app:writer", true) && h.place("app:writer").page == 1);
        h.remove("app:writer");
        assert!(!h.shows("app:writer", true) && h.screens() == 1);
        // Dragged somewhere in Joy Space: kept, and forgotten when it moves to another screen.
        h.put([("app:clock".to_string(), [1.5, -2.0]), ("app:x".to_string(), [f32::NAN, 0.0])].into_iter().collect());
        assert_eq!(h.spots.len(), 1);
        let back: Home = serde_json::from_str(&serde_json::to_string(&h).unwrap()).unwrap();
        assert_eq!(back.spots["app:clock"], [1.5, -2.0]);
        h.move_to("app:clock", 1);
        assert!(h.spots.is_empty());
        // Named screens in their own worlds; a named screen stays even while empty.
        let mut h = Home::default();
        let t = h.make_screen("Travel", "sunset");
        assert_eq!((t, h.name(t), h.theme(t)), (1, "Travel".to_string(), "sunset"));
        assert_eq!(h.screens(), 2);
        h.move_to("app:weather", t);
        assert_eq!(h.find_screen("my travel screen"), Some(1));
        assert_eq!(h.find_screen("Home"), Some(0));
        assert_eq!(h.find_screen("screen 2"), Some(1));
        assert_eq!(h.find_screen("work"), None);
        assert_eq!(h.make_screen("travel", ""), 1);
        h.theme_screen(1, "neon");
        assert_eq!(h.theme(1), "neon");
        h.move_to("app:weather", 0);
        assert_eq!(h.screens(), 2, "an empty named screen stays");
        h.name_screen(1, "");
        assert_eq!((h.screens(), h.info.len()), (1, 0), "unnamed and empty, it goes");
        let old: Home = serde_json::from_str(r#"{"pages":[["app:clock"]]}"#).unwrap();
        assert!(old.hidden.is_empty() && old.added.is_empty());
    }
}
