//! Browser: an address/search bar, bookmarks and history. The pages
//! themselves open in Chromium (the PinePhone's Chromium, or Android's
//! Chromium-based browser view); the system service does the launching.
use crate::{arg_str, say_when, store::now_ms};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Link { pub title: String, pub url: String, #[serde(default)] pub when: i64 }

#[derive(Debug, Serialize, Deserialize)]
pub struct Browser {
    pub bookmarks: Vec<Link>,
    pub history: Vec<Link>,
    #[serde(default = "ddg")] pub search: String,
}

fn ddg() -> String { "https://duckduckgo.com/?q=".into() }

impl Default for Browser {
    fn default() -> Self {
        let b = |t: &str, u: &str| Link { title: t.into(), url: u.into(), when: 0 };
        Browser {
            bookmarks: vec![
                b("DuckDuckGo", "https://duckduckgo.com"),
                b("Wikipedia", "https://en.m.wikipedia.org"),
                b("PINE64", "https://pine64.org"),
                b("Open-Meteo", "https://open-meteo.com"),
            ],
            history: vec![],
            search: ddg(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct LinkRow { pub title: String, pub url: String, pub host: String, pub letter: String, pub hue: u16, pub when: String }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct BrowserView { pub bookmarks: Vec<LinkRow>, pub history: Vec<LinkRow> }

pub fn host(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let h = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    h.trim_start_matches("www.").trim_start_matches("m.").to_string()
}

fn row(l: &Link) -> LinkRow {
    let host = host(&l.url);
    LinkRow { letter: host.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default(), hue: crate::contacts::hue(&host),
        title: if l.title.is_empty() { host.clone() } else { l.title.clone() }, url: l.url.clone(), host, when: if l.when > 0 { say_when(l.when) } else { String::new() } }
}

fn enc(s: &str) -> String {
    s.bytes().map(|b| match b { b' ' => "+".to_string(), b if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) => (b as char).to_string(), b => format!("%{b:02X}") }).collect()
}

impl Browser {
    /// What the user typed -> a URL: a web address as is, anything else a search.
    pub fn resolve(&self, input: &str) -> Option<String> {
        let t = input.trim();
        if t.is_empty() { return None }
        if t.starts_with("http://") || t.starts_with("https://") { return Some(t.into()) }
        let looks_like_host = !t.contains(' ') && t.contains('.') && !t.ends_with('.') && t.split('.').last().is_some_and(|tld| tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic() || c == '/' ))
            || t.starts_with("localhost") || t.split(':').next().is_some_and(|h| h.split('.').count() == 4 && h.split('.').all(|p| p.parse::<u8>().is_ok()));
        let looks_like_host = looks_like_host || (!t.contains(' ') && t.contains('.') && t.contains('/'));
        Some(if looks_like_host { format!("https://{t}") } else { format!("{}{}", self.search, enc(t)) })
    }

    pub fn handle(&mut self, method: &str, a: &Value) -> Result<(Value, bool), String> {
        Ok(match method {
            // Returns the URL to launch; the system service opens Chromium.
            "open" | "search" => {
                let input = arg_str(a, "url").or_else(|| arg_str(a, "query")).or_else(|| arg_str(a, "text")).ok_or("Where to?")?;
                let url = self.resolve(input).ok_or("Type a web address or something to search for")?;
                let title = if url.starts_with(&self.search) { format!("Search: {}", input.trim()) } else { host(&url) };
                self.history.retain(|l| l.url != url);
                self.history.insert(0, Link { title, url: url.clone(), when: now_ms() });
                self.history.truncate(30);
                (json!({ "launch": url }), true)
            }
            "bookmark" => {
                let url = self.resolve(arg_str(a, "url").ok_or("Which page?")?).ok_or("Which page?")?;
                if let Some(i) = self.bookmarks.iter().position(|l| l.url == url) { self.bookmarks.remove(i); return Ok((json!({ "bookmarked": false }), true)) }
                self.bookmarks.push(Link { title: arg_str(a, "title").map(String::from).unwrap_or_else(|| host(&url)), url, when: 0 });
                (json!({ "bookmarked": true }), true)
            }
            // Typed in the browser's own address bar: the URL to load, without launching anything.
            "resolve" => {
                let input = arg_str(a, "text").or_else(|| arg_str(a, "url")).ok_or("Where to?")?;
                (json!({ "url": self.resolve(input).ok_or("Type a web address or something to search for")? }), false)
            }
            // A page the browser finished loading (links followed inside it count too).
            "visited" => {
                let url = arg_str(a, "url").ok_or("Which page?")?.to_string();
                if !(url.starts_with("http://") || url.starts_with("https://")) { return Ok((json!({ "bookmarked": false }), false)) }
                let bookmarked = self.bookmarks.iter().any(|l| l.url == url);
                if self.history.first().is_some_and(|l| l.url == url) { return Ok((json!({ "bookmarked": bookmarked }), false)) }
                let title = arg_str(a, "title").map(str::trim).filter(|t| !t.is_empty() && !t.starts_with("http")).map(String::from)
                    .unwrap_or_else(|| host(&url));
                self.history.retain(|l| l.url != url);
                self.history.insert(0, Link { title, url, when: now_ms() });
                self.history.truncate(30);
                (json!({ "bookmarked": bookmarked }), true)
            }
            "bookmarked" => {
                let url = arg_str(a, "url").ok_or("Which page?")?;
                (json!({ "bookmarked": self.bookmarks.iter().any(|l| l.url == url) }), false)
            }
            "clear_history" => { self.history.clear(); (json!({}), true) }
            "history" => (json!(self.history.iter().take(10).map(|l| json!({ "title": l.title, "url": l.url })).collect::<Vec<_>>()), false),
            "back" => (json!({}), false),
            m => return Err(format!("The browser can't '{m}'")),
        })
    }

    pub fn view(&self) -> BrowserView {
        BrowserView { bookmarks: self.bookmarks.iter().map(row).collect(), history: self.history.iter().take(12).map(row).collect() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn urls() {
        let b = Browser::default();
        assert_eq!(b.resolve("pine64.org").unwrap(), "https://pine64.org");
        assert_eq!(b.resolve("http://192.168.1.20:33110").unwrap(), "http://192.168.1.20:33110");
        assert_eq!(b.resolve("rust lang book").unwrap(), "https://duckduckgo.com/?q=rust+lang+book");
        assert_eq!(b.resolve("what is 2.5").unwrap(), "https://duckduckgo.com/?q=what+is+2.5");
        assert_eq!(host("https://www.example.com/a?b"), "example.com");
    }

    #[test]
    fn visited_pages_and_bookmarks() {
        let mut b = Browser::default();
        let (r, save) = b.handle("visited", &json!({ "url": "https://en.m.wikipedia.org", "title": "Wikipedia" })).unwrap();
        assert!(save && r["bookmarked"] == true);
        assert_eq!(b.history[0].title, "Wikipedia");
        // The same page again (a reload) isn't a new entry.
        assert!(!b.handle("visited", &json!({ "url": "https://en.m.wikipedia.org" })).unwrap().1);
        b.handle("visited", &json!({ "url": "https://example.com/a", "title": "https://example.com/a" })).unwrap();
        assert_eq!(b.history[0].title, "example.com");
        assert_eq!(b.history.len(), 2);
        assert!(!b.handle("visited", &json!({ "url": "about:blank" })).unwrap().1);
        let (r, _) = b.handle("bookmark", &json!({ "url": "https://example.com/a", "title": "A page" })).unwrap();
        assert_eq!(r["bookmarked"], true);
        assert_eq!(b.handle("visited", &json!({ "url": "https://example.com/a" })).unwrap().0["bookmarked"], true);
        assert_eq!(b.handle("bookmarked", &json!({ "url": "https://example.com/a" })).unwrap().0["bookmarked"], true);
        assert_eq!(b.handle("bookmarked", &json!({ "url": "https://example.com/b" })).unwrap().0["bookmarked"], false);
        assert_eq!(b.handle("resolve", &json!({ "text": "cats" })).unwrap().0["url"], "https://duckduckgo.com/?q=cats");
    }
}
