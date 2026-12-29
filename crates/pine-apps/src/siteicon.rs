//! A website app's own logo: the icons its page names (touch icons, icons, its web
//! app manifest), else /apple-touch-icon.png and /favicon.ico. The best one is kept on
//! the phone as a data: URL, one small file per site, so it shows offline and the site
//! is asked only once (a site with none is asked again after a day).

use std::path::{Path, PathBuf};

/// The most an icon may weigh.
const MAX_ICON: usize = 256 << 10;
/// How long a site that had no icon is left alone.
const RETRY_SECS: u64 = 24 * 3600;

#[derive(Debug, Clone, PartialEq)]
pub enum Cached { Have(String), None, Unknown }

/// The site's host from an app's address, lowercased; empty when it isn't a web address.
pub fn host_of(url: &str) -> String {
    let rest = match url.split_once("://") { Some((s, r)) if s.eq_ignore_ascii_case("http") || s.eq_ignore_ascii_case("https") => r, _ => return String::new() };
    let h = rest.split(['/', '?', '#']).next().unwrap_or("");
    let h = h.rsplit('@').next().unwrap_or("").to_ascii_lowercase();
    if h.is_empty() || !h.bytes().all(|b| b.is_ascii_alphanumeric() || b"-.:[]".contains(&b)) { return String::new() }
    h
}

fn file(dir: &Path, host: &str) -> PathBuf { dir.join(format!("{}.txt", host.replace([':', '[', ']'], "_"))) }

fn now() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }

/// What the phone already knows about this site's logo.
pub fn cached(dir: &Path, url: &str) -> Cached {
    let host = host_of(url);
    if host.is_empty() { return Cached::None }
    if let Some(logo) = crate::logos::for_site(url) { return Cached::Have(logo) }
    match std::fs::read_to_string(file(dir, &host)) {
        Ok(s) if s.starts_with("data:image/") => Cached::Have(s),
        Ok(s) => match s.strip_prefix("none ").and_then(|t| t.trim().parse::<u64>().ok()) {
            Some(t) if now().saturating_sub(t) < RETRY_SECS => Cached::None,
            _ => Cached::Unknown,
        },
        Err(_) => Cached::Unknown,
    }
}

/// Finds the site's logo and keeps it (or notes that it has none). Blocks: call it off the UI thread.
pub fn fetch(dir: &Path, url: &str) -> Cached {
    let host = host_of(url);
    if host.is_empty() { return Cached::None }
    let _ = std::fs::create_dir_all(dir);
    let found = find(url);
    let (text, out) = match found { Some(d) => (d.clone(), Cached::Have(d)), None => (format!("none {}", now()), Cached::None) };
    let path = file(dir, &host);
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, text).is_ok() { let _ = std::fs::rename(&tmp, &path); }
    out
}

/// The best icon the site has, as a data: URL.
pub fn find(url: &str) -> Option<String> {
    let mut cands: Vec<(i64, String)> = Vec::new();
    let (base, html) = match crate::net::get_limited(url, 1 << 20) {
        Ok((b, _, at)) => (at, String::from_utf8_lossy(&b).into_owned()),
        Err(_) => (url.to_string(), String::new()),
    };
    let head = match html.to_ascii_lowercase().find("</head") { Some(i) => html[..i].to_string(), None => html.clone() };
    let mut manifest = None;
    for tag in tags(&head, "link") {
        let rel = attr(&tag, "rel").unwrap_or_default().to_ascii_lowercase();
        let Some(href) = attr(&tag, "href").filter(|h| !h.trim().is_empty()) else { continue };
        let href = resolve(&base, &unescape(&href));
        if rel.split_whitespace().any(|r| r == "manifest") { manifest = Some(href); continue }
        if rel.contains("mask-icon") { continue }
        let size = size_of(&attr(&tag, "sizes").unwrap_or_default());
        let svg = attr(&tag, "type").is_some_and(|t| t.contains("svg")) || href.to_ascii_lowercase().split('?').next().unwrap_or("").ends_with(".svg");
        if rel.contains("apple-touch-icon") { cands.push((size.unwrap_or(180).min(512) + 40, href)) }
        else if rel.split_whitespace().any(|r| r == "icon") { cands.push((if svg { 300 } else { size.unwrap_or(32).min(512) }, href)) }
    }
    if let Some(m) = manifest {
        if let Ok((b, _, at)) = crate::net::get_limited(&m, 256 << 10) {
            if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&b) {
                for i in v["icons"].as_array().into_iter().flatten() {
                    let Some(src) = i["src"].as_str() else { continue };
                    let purpose = i["purpose"].as_str().unwrap_or("any");
                    if !purpose.split_whitespace().any(|p| p == "any") { continue }
                    let size = size_of(i["sizes"].as_str().unwrap_or("")).unwrap_or(192).min(512);
                    cands.push((size + 20, resolve(&at, src)));
                }
            }
        }
    }
    let origin = origin(&base);
    cands.push((150, format!("{origin}/apple-touch-icon.png")));
    cands.push((10, format!("{origin}/favicon.ico")));
    cands.sort_by(|a, b| b.0.cmp(&a.0));
    let mut tried = std::collections::HashSet::new();
    for (_, u) in cands {
        if u.starts_with("data:image/") && u.len() < MAX_ICON * 2 { return Some(u) }
        if !tried.insert(u.clone()) || !(u.starts_with("https://") || u.starts_with("http://")) { continue }
        if let Ok((b, _, _)) = crate::net::get_limited(&u, MAX_ICON) {
            if let Some(mime) = sniff(&b) { return Some(format!("data:{mime};base64,{}", crate::b64::encode(&b))) }
        }
    }
    None
}

/// What kind of picture these bytes are, if they are one.
pub fn sniff(b: &[u8]) -> Option<&'static str> {
    if b.len() < 8 || b.len() >= MAX_ICON { return None }
    if b.starts_with(b"\x89PNG") { return Some("image/png") }
    if b.starts_with(&[0xFF, 0xD8]) { return Some("image/jpeg") }
    if b.starts_with(b"GIF8") { return Some("image/gif") }
    if b.starts_with(&[0, 0, 1, 0]) { return Some("image/x-icon") }
    if b.len() > 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP" { return Some("image/webp") }
    let t = String::from_utf8_lossy(&b[..b.len().min(1024)]).to_ascii_lowercase();
    if t.contains("<svg") && !t.contains("<html") { return Some("image/svg+xml") }
    None
}

fn size_of(s: &str) -> Option<i64> {
    if s.trim().eq_ignore_ascii_case("any") { return Some(300) }
    s.split_whitespace().filter_map(|p| p.to_ascii_lowercase().split_once('x').and_then(|(w, _)| w.parse::<i64>().ok())).max()
}

/// Every `<name ...>` tag's text.
fn tags(html: &str, name: &str) -> Vec<String> {
    let low = html.to_ascii_lowercase();
    let open = format!("<{name}");
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = low[at..].find(&open) {
        let s = at + i;
        let after = low.as_bytes().get(s + open.len()).copied().unwrap_or(b'>');
        let Some(e) = low[s..].find('>') else { break };
        if after.is_ascii_whitespace() || after == b'/' { out.push(html[s..s + e].to_string()) }
        at = s + e;
    }
    out
}

/// An attribute's value in a tag, quoted or not.
fn attr(tag: &str, name: &str) -> Option<String> {
    let low = tag.to_ascii_lowercase();
    let b = low.as_bytes();
    let mut at = 0;
    while let Some(i) = low[at..].find(name) {
        let s = at + i;
        at = s + name.len();
        if s > 0 && !b[s - 1].is_ascii_whitespace() { continue }
        let mut j = at;
        while j < b.len() && b[j].is_ascii_whitespace() { j += 1 }
        if b.get(j) != Some(&b'=') { continue }
        j += 1;
        while j < b.len() && b[j].is_ascii_whitespace() { j += 1 }
        return Some(match b.get(j) {
            Some(&q) if q == b'"' || q == b'\'' => { let v = &tag[j + 1..]; v[..v.find(q as char).unwrap_or(v.len())].to_string() }
            _ => { let v = &tag[j..]; v[..v.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(v.len())].trim_end_matches('/').to_string() }
        });
    }
    None
}

fn unescape(s: &str) -> String { s.replace("&amp;", "&").replace("&#x2F;", "/").replace("&#47;", "/").trim().to_string() }

fn origin(url: &str) -> String {
    match url.split_once("://") {
        Some((s, r)) => format!("{s}://{}", r.split(['/', '?', '#']).next().unwrap_or("")),
        None => String::new(),
    }
}

/// `href` read against the page at `base`.
pub fn resolve(base: &str, href: &str) -> String {
    let h = href.trim();
    if h.starts_with("https://") || h.starts_with("http://") || h.starts_with("data:") { return h.to_string() }
    let scheme = base.split("://").next().unwrap_or("https");
    if let Some(r) = h.strip_prefix("//") { return format!("{scheme}://{r}") }
    let o = origin(base);
    if h.starts_with('/') { return format!("{o}{h}") }
    let path = base.split_once("://").map(|(_, r)| r).unwrap_or("");
    let path = path.split(['?', '#']).next().unwrap_or("");
    let dir = match path.find('/') { Some(i) => { let p = &path[i..]; &p[..p.rfind('/').map(|k| k + 1).unwrap_or(1)] } None => "/" };
    format!("{o}{dir}{h}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_icon_links() {
        let html = r#"<html><head><link rel="stylesheet" href="a.css"><LINK REL="apple-touch-icon" sizes="180x180" href="/img/touch.png"><link rel=icon href=fav.svg type="image/svg+xml"><link rel="manifest" href="/m.json"></head>"#;
        let l = tags(html, "link");
        assert_eq!(l.len(), 4);
        assert_eq!(attr(&l[1], "href").unwrap(), "/img/touch.png");
        assert_eq!(attr(&l[1], "sizes").unwrap(), "180x180");
        assert_eq!(attr(&l[2], "href").unwrap(), "fav.svg");
        assert_eq!(attr(&l[2], "rel").unwrap(), "icon");
        assert_eq!(size_of("16x16 192x192"), Some(192));
    }

    #[test]
    fn resolves_and_hosts() {
        assert_eq!(resolve("https://web.telegram.org/a/", "icon-192x192.png"), "https://web.telegram.org/a/icon-192x192.png");
        assert_eq!(resolve("https://x.org/a/b?q=1", "/i.png"), "https://x.org/i.png");
        assert_eq!(resolve("https://x.org", "i.png"), "https://x.org/i.png");
        assert_eq!(resolve("https://x.org/a", "//cdn.x.org/i.png"), "https://cdn.x.org/i.png");
        assert_eq!(host_of("https://Web.WhatsApp.com/?x"), "web.whatsapp.com");
        assert_eq!(host_of("javascript:alert(1)"), "");
        assert_eq!(host_of("https://a b.com/"), "");
        assert_eq!(sniff(b"\x89PNG\r\n\x1a\nxxxx"), Some("image/png"));
        assert_eq!(sniff(b"<html><body>nope</body></html>"), None);
    }

    #[test]
    fn remembers_a_site_with_none() {
        let dir = std::env::temp_dir().join(format!("pine-siteicon-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(cached(&dir, "https://example.test/"), Cached::Unknown);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(file(&dir, "example.test"), format!("none {}", now())).unwrap();
        assert_eq!(cached(&dir, "https://example.test/app"), Cached::None);
        std::fs::write(file(&dir, "example.test"), "data:image/png;base64,AAAA").unwrap();
        assert_eq!(cached(&dir, "https://example.test/"), Cached::Have("data:image/png;base64,AAAA".into()));
        std::fs::write(file(&dir, "example.test"), "none 5").unwrap();
        assert_eq!(cached(&dir, "https://example.test/"), Cached::Unknown);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
