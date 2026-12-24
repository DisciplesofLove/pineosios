//! The phone's link to JoyCreate and World AI.
//!
//! Joy on the phone talks to JoyCreate's API Gateway on the owner's PC over
//! the local network; JoyCreate is what takes part in World AI. Chats go
//! from this phone to that PC and nowhere else. The address, key and chosen
//! model are kept in `joy.json` in the app's private folder and handed to
//! the agent through the same JOY_GATEWAY_* settings the PinePhone uses.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct JoyConfig {
    #[serde(default)] pub url: String,
    #[serde(default)] pub key: String,
    #[serde(default)] pub model: String,
    /// What the key may use, from the last successful connect.
    #[serde(default)] pub models: Vec<String>,
    /// Where Joy may reach JoyCreate, from scanned QR codes (see [`Pair`]):
    /// at most one PC and one cloud workspace. Joy uses the first that
    /// answers (the PC on home Wi-Fi first, then the PC from outside, then
    /// the cloud) and switches by herself as the phone moves.
    #[serde(default, skip_serializing_if = "Vec::is_empty")] pub places: Vec<Place>,
}

/// One JoyCreate the phone was paired with by a QR code.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Place {
    /// `pc` (JoyCreate on the owner's computer) or `cloud` (a cloud workspace).
    pub kind: String,
    /// The computer's or workspace's name, as JoyCreate shows it.
    #[serde(default)] pub name: String,
    /// Gateway addresses, best first (home Wi-Fi, then from anywhere).
    pub urls: Vec<String>,
    pub key: String,
}

impl Place {
    pub fn label(&self) -> String {
        let what = if self.kind == "cloud" { "Cloud" } else { "Your PC" };
        if self.name.is_empty() { what.into() } else { format!("{what} · {}", self.name) }
    }
}

/// What a JoyCreate "Connect your phone" QR code holds:
/// `joy://pair?v=1&w=pc|cloud&n=<name>&k=<key>&h=<url>&h=<url>&l=joylink-…`.
/// `h` repeats, best address first. `l` (optional) links Messages to the
/// same chat address, so chats and notes sync with that JoyCreate too.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pair {
    pub place: Place,
    pub link: Option<String>,
}

impl Pair {
    /// The QR code's text, found anywhere in `text` (a scan, a paste, a shared link).
    pub fn find(text: &str) -> Option<Pair> {
        let start = text.find("joy://pair?")?;
        let rest = &text[start + "joy://pair?".len()..];
        let q = rest.split(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == '<').next().unwrap_or("");
        let mut p = Pair::default();
        p.place.kind = "pc".into();
        for part in q.split('&') {
            let (k, v) = part.split_once('=').unwrap_or((part, ""));
            let v = unescape(v);
            match k {
                "w" if v == "cloud" => p.place.kind = "cloud".into(),
                "n" => p.place.name = v.chars().take(60).collect(),
                "k" => p.place.key = v.trim().to_string(),
                "h" if !v.trim().is_empty() => { let u = normalize(&v); if !p.place.urls.contains(&u) { p.place.urls.push(u) } }
                "l" if v.starts_with("joylink-") => p.link = Some(v),
                _ => {}
            }
        }
        (!p.place.key.is_empty() && !p.place.urls.is_empty()).then_some(p)
    }
}

/// %XX and + in a query value.
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => match std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()).ok_or(()) {
                Ok(x) => { out.push(x); i += 2 }
                Err(_) => out.push(b'%'),
            },
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The model Joy should use from what a key may use: the one asked for when
/// it is there, else joy-ai, else the first offered. An empty list means the
/// place couldn't be asked, so the one asked for (or joy-ai) stays.
pub fn pick_model(wanted: &str, models: &[String]) -> String {
    let wanted = if wanted.is_empty() { "joy-ai" } else { wanted };
    if models.is_empty() || models.iter().any(|m| m == wanted) { return wanted.to_string() }
    if models.iter().any(|m| m == "joy-ai") { return "joy-ai".to_string() }
    models[0].clone()
}

fn path() -> PathBuf { pine_core::runtime_dir().join("joy.json") }

impl JoyConfig {
    pub fn load() -> Self {
        // Tolerate a file written by hand or by a PC tool: a byte-order mark
        // in front, or the address without /v1.
        let mut c: Self = std::fs::read(path()).ok()
            .and_then(|b| serde_json::from_slice(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&b)).ok())
            .unwrap_or_default();
        if !c.url.is_empty() { c.url = normalize(&c.url) }
        c
    }

    pub fn save(&self) -> Result<(), String> {
        std::fs::write(path(), serde_json::to_vec_pretty(self).unwrap()).map_err(|e| format!("Couldn't save the Joy settings: {e}"))
    }

    pub fn connected(&self) -> bool { !self.url.is_empty() }

    /// Keep this place (replacing the earlier one of the same kind), as a
    /// scan does. "Both" is one PC and one cloud.
    pub fn remember(&mut self, place: Place) {
        self.places.retain(|p| p.kind != place.kind);
        self.places.push(place);
        self.places.sort_by_key(|p| if p.kind == "cloud" { 1 } else { 0 });
    }

    /// Every (address, key) Joy may use, best first.
    pub fn candidates(&self) -> Vec<(String, String)> {
        self.places.iter().flat_map(|p| p.urls.iter().map(move |u| (u.clone(), p.key.clone()))).collect()
    }

    /// Which paired place the current address belongs to.
    pub fn current_place(&self) -> Option<&Place> {
        self.places.iter().find(|p| p.urls.contains(&self.url))
    }

    /// Hand the settings to the agent (read when the system service starts).
    pub fn apply(&self) {
        // Where a request may go when the place in use doesn't answer.
        #[cfg(feature = "remote")]
        pine_agent::fallback::set_places(if self.connected() { self.candidates().into_iter().map(|(u, k)| (u.trim_end_matches('/').to_string(), k)).collect() } else { Vec::new() });
        for (k, v) in [("JOY_GATEWAY_URL", &self.url), ("JOY_GATEWAY_KEY", &self.key), ("JOY_MODEL", &self.model)] {
            if self.connected() && !v.is_empty() { std::env::set_var(k, v) } else { std::env::remove_var(k) }
        }
    }
}

/// How a gateway model reads on the phone.
pub fn model_label(id: &str) -> String {
    match id {
        "joy-ai" => "Joy AI · World AI".into(),
        "joycreate" => "Your main model".into(),
        "assistant" => "The Assistant on your PC".into(),
        other => match other.strip_prefix("agent:") { Some(a) => format!("Agent: {a}"), None => other.into() },
    }
}

/// Check the gateway with this key and return what it may use.
#[cfg(feature = "remote")]
pub fn check(url: &str, key: &str) -> Result<Vec<String>, String> {
    pine_agent::RemoteBackend::joy(url, key, "joy-ai").models()
}
#[cfg(not(feature = "remote"))]
pub fn check(_url: &str, _key: &str) -> Result<Vec<String>, String> {
    Err("This build of PineOS doesn't include the JoyCreate connection.".into())
}

/// Apps made in JoyCreate's App Builder, when a JoyCreate is connected and offers them.
#[cfg(feature = "remote")]
pub fn apps() -> Option<serde_json::Value> {
    let c = JoyConfig::load();
    if !c.connected() { return None }
    pine_agent::RemoteBackend::joy(&c.url, &c.key, "joy-ai").apps().ok()
}
#[cfg(not(feature = "remote"))]
pub fn apps() -> Option<serde_json::Value> { None }

/// Hand a job to ATOM on the owner's PC. Returns the task id.
#[cfg(feature = "remote")]
pub fn atom_start(request: &str) -> Result<String, String> {
    let c = JoyConfig::load();
    if !c.connected() { return Err("ATOM works on your PC. Connect Joy to JoyCreate in Settings first.".into()) }
    pine_agent::RemoteBackend::joy(&c.url, &c.key, "joy-ai").atom_start(request).map_err(|e| {
        if e.contains("404") || e.to_lowercase().contains("not found") { "JoyCreate on your PC needs its latest update before it can take jobs for ATOM.".to_string() } else { e }
    })
}
#[cfg(not(feature = "remote"))]
pub fn atom_start(_request: &str) -> Result<String, String> { Err("This build of PineOS doesn't include the JoyCreate connection.".into()) }

/// The job never got to the PC, so it can be kept and sent later (not when the PC may have it already).
#[cfg(feature = "remote")]
pub fn never_reached(err: &str) -> bool {
    // The cloud standing in for the PC may not take desktop jobs: those wait for the PC.
    pine_agent::fallback::never_reached(err) || on_cloud() && !pine_agent::fallback::may_have_it(err)
}
#[cfg(not(feature = "remote"))]
pub fn never_reached(_err: &str) -> bool { false }

/// Joy is on the cloud right now, not on the owner's PC.
pub fn on_cloud() -> bool { JoyConfig::load().current_place().is_some_and(|p| p.kind == "cloud") }

/// The connected gateway's address without `/v1` (made files and app sites live there), if any.
pub fn gateway_base() -> Option<String> {
    let c = JoyConfig::load();
    if !c.connected() { return None }
    let u = c.url.trim().trim_end_matches('/');
    Some(u.strip_suffix("/v1").unwrap_or(u).to_string())
}

#[cfg(feature = "remote")]
pub fn atom_status(id: &str) -> Option<serde_json::Value> {
    let c = JoyConfig::load();
    if !c.connected() { return None }
    pine_agent::RemoteBackend::joy(&c.url, &c.key, "joy-ai").atom_status(id).ok()
}
#[cfg(not(feature = "remote"))]
pub fn atom_status(_id: &str) -> Option<serde_json::Value> { None }

/// Joy Share (see the gateway's share.rs): share a made file, get a share, follow a download.
#[cfg(feature = "remote")]
fn remote() -> Result<pine_agent::RemoteBackend, String> {
    let c = JoyConfig::load();
    if !c.connected() { return Err("Joy Share works through your PC. Connect Joy to JoyCreate in Settings first.".into()) }
    Ok(pine_agent::RemoteBackend::joy(&c.url, &c.key, "joy-ai"))
}
#[cfg(feature = "remote")]
fn share_404(e: String) -> String {
    if e.contains("404") && !e.to_lowercase().contains("isn't on your pc") { "JoyCreate on your PC needs its latest update for Joy Share.".to_string() } else { e }
}
#[cfg(feature = "remote")]
pub fn share_make(open: &str, kind: &str) -> Result<serde_json::Value, String> { remote()?.share_make(open, kind).map_err(share_404) }
#[cfg(feature = "remote")]
pub fn share_get(link: &str) -> Result<String, String> { remote()?.share_get(link).map_err(share_404) }
#[cfg(feature = "remote")]
pub fn share_status(id: &str) -> Option<serde_json::Value> { remote().ok()?.share_status(id).ok() }
#[cfg(not(feature = "remote"))]
pub fn share_make(_open: &str, _kind: &str) -> Result<serde_json::Value, String> { Err("This build of PineOS doesn't include the JoyCreate connection.".into()) }
#[cfg(not(feature = "remote"))]
pub fn share_get(_link: &str) -> Result<String, String> { Err("This build of PineOS doesn't include the JoyCreate connection.".into()) }
#[cfg(not(feature = "remote"))]
pub fn share_status(_id: &str) -> Option<serde_json::Value> { None }

/// A short piece of writing from the owner's own AI, with no tools: a reply to approve, or a one-line take.
#[cfg(feature = "remote")]
pub fn write(system: &str, user: &str) -> Result<String, String> {
    let c = JoyConfig::load();
    if !c.connected() { return Err("Joy writes replies with your PC. Connect Joy to JoyCreate in Settings first.".into()) }
    let model = if c.model.is_empty() { "joy-ai" } else { c.model.as_str() };
    pine_agent::RemoteBackend::joy(&c.url, &c.key, model).say(system, user)
}
#[cfg(not(feature = "remote"))]
pub fn write(_system: &str, _user: &str) -> Result<String, String> { Err("This build of PineOS doesn't include the JoyCreate connection.".into()) }

/// Whether the owner's PC will send this email for the phone: who it goes from, or why not.
/// Sends nothing.
#[cfg(feature = "remote")]
pub fn mail_check(to: &str, subject: &str, body: &str) -> Result<String, String> {
    let c = JoyConfig::load();
    if !c.connected() { return Err("Not connected to JoyCreate.".into()) }
    let v = pine_agent::RemoteBackend::joy(&c.url, &c.key, "joy-ai").mail_prepare(to, subject, body)?;
    if v["confirm"].as_str().is_none() { return Err("JoyCreate on your PC can't send mail for the phone yet.".into()) }
    Ok(v["from"].as_str().unwrap_or("your mail account").to_string())
}
#[cfg(not(feature = "remote"))]
pub fn mail_check(_to: &str, _subject: &str, _body: &str) -> Result<String, String> { Err("This build of PineOS doesn't include the JoyCreate connection.".into()) }

/// Send one email through the owner's PC, from the owner's own account. Only after the owner tapped Send on the phone.
#[cfg(feature = "remote")]
pub fn mail_send(to: &str, subject: &str, body: &str) -> Result<(), String> {
    let c = JoyConfig::load();
    if !c.connected() { return Err("Joy sends mail through your PC. Connect Joy to JoyCreate in Settings first.".into()) }
    let pc = pine_agent::RemoteBackend::joy(&c.url, &c.key, "joy-ai");
    let ready = pc.mail_prepare(to, subject, body)?;
    // The PC must be about to send exactly what the owner saw.
    if ready["to"].as_str().map(str::trim) != Some(to.trim()) { return Err("Your PC had a different address ready, so nothing was sent.".into()) }
    let confirm = ready["confirm"].as_str().ok_or("JoyCreate on your PC can't send mail for the phone yet.")?;
    let sent = pc.mail_confirm(confirm)?;
    if sent["sent"] == true { Ok(()) } else { Err("Your PC didn't confirm that it went out.".into()) }
}
#[cfg(not(feature = "remote"))]
pub fn mail_send(_to: &str, _subject: &str, _body: &str) -> Result<(), String> { Err("This build of PineOS doesn't include the JoyCreate connection.".into()) }

/// What ATOM is waiting on the owner for, when this phone may answer for the owner (None otherwise).
#[cfg(feature = "remote")]
pub fn atom_approvals() -> Option<serde_json::Value> {
    let c = JoyConfig::load();
    if !c.connected() { return None }
    pine_agent::RemoteBackend::joy(&c.url, &c.key, "joy-ai").atom_approvals().ok()
}
#[cfg(not(feature = "remote"))]
pub fn atom_approvals() -> Option<serde_json::Value> { None }

/// Tell ATOM the owner's answer to one question. Only after the owner tapped it on the phone.
#[cfg(feature = "remote")]
pub fn atom_answer(id: u64, allow: bool) -> Result<(), String> {
    let c = JoyConfig::load();
    if !c.connected() { return Err("Connect Joy to JoyCreate in Settings first.".into()) }
    pine_agent::RemoteBackend::joy(&c.url, &c.key, "joy-ai").atom_answer(id, allow).map(|_| ())
}
#[cfg(not(feature = "remote"))]
pub fn atom_answer(_id: u64, _allow: bool) -> Result<(), String> { Err("This build of PineOS doesn't include the JoyCreate connection.".into()) }

/// JoyCreate gateways on this network.
#[cfg(feature = "remote")]
pub fn find() -> Vec<String> { pine_agent::discover_joy() }
#[cfg(not(feature = "remote"))]
pub fn find() -> Vec<String> { vec![] }

#[cfg(feature = "remote")]
pub fn normalize(url: &str) -> String { pine_agent::normalize_joy_url(url) }
#[cfg(not(feature = "remote"))]
pub fn normalize(url: &str) -> String { url.trim().to_string() }

#[cfg(test)]
mod pair_tests {
    #[test]
    fn pick_model_uses_what_the_key_offers() {
        let m = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(super::pick_model("fast", &m(&["joy-ai", "fast"])), "fast");
        assert_eq!(super::pick_model("gone", &m(&["joy-ai", "fast"])), "joy-ai");
        assert_eq!(super::pick_model("gone", &m(&["fast", "deep"])), "fast");
        assert_eq!(super::pick_model("", &m(&["fast"])), "fast");
        assert_eq!(super::pick_model("fast", &m(&[])), "fast");
        assert_eq!(super::pick_model("", &m(&[])), "joy-ai");
    }
    use super::*;

    #[test]
    fn reads_a_connect_code() {
        let p = Pair::find("joy://pair?v=1&w=pc&n=Terry%27s%20PC&k=jc_abc123&h=http%3A%2F%2F192.168.1.20%3A33110%2Fv1&h=https%3A%2F%2Fjoy.example.com%2Fv1&l=joylink-eyJwIjoiMTIifQ").unwrap();
        assert_eq!(p.place.kind, "pc");
        assert_eq!(p.place.name, "Terry's PC");
        assert_eq!(p.place.key, "jc_abc123");
        assert_eq!(p.place.urls.len(), 2);
        assert!(p.place.urls[0].contains("192.168.1.20:33110"), "{:?}", p.place.urls);
        assert!(p.place.urls[1].starts_with("https://joy.example.com"), "{:?}", p.place.urls);
        assert_eq!(p.link.as_deref(), Some("joylink-eyJwIjoiMTIifQ"));
        assert_eq!(p.place.label(), "Your PC · Terry's PC");
    }

    #[test]
    fn cloud_code_inside_other_text() {
        let p = Pair::find("scanned: joy://pair?w=cloud&k=jc_x&h=https%3A%2F%2Fme.joycreate.app%2F_hooks%2Fgateway%2Fv1 thanks").unwrap();
        assert_eq!(p.place.kind, "cloud");
        assert_eq!(p.link, None);
        assert_eq!(p.place.label(), "Cloud");
    }

    #[test]
    fn needs_a_key_and_an_address() {
        assert!(Pair::find("joy://pair?w=pc&h=http%3A%2F%2F1.2.3.4%3A33110").is_none());
        assert!(Pair::find("joy://pair?k=jc_x").is_none());
        assert!(Pair::find("joy://connect?key=jc_x").is_none());
        assert_eq!(unescape("a%2"), "a%2");
        assert_eq!(unescape("%E2%9C%93"), "✓");
    }

    #[test]
    fn pc_first_then_cloud_and_one_of_each() {
        let mut c = JoyConfig::default();
        let place = |kind: &str, url: &str, key: &str| Place { kind: kind.into(), name: String::new(), urls: vec![url.into()], key: key.into() };
        c.remember(place("cloud", "https://cloud/v1", "k1"));
        c.remember(place("pc", "http://pc/v1", "k2"));
        c.remember(place("pc", "http://pc2/v1", "k3"));
        assert_eq!(c.places.len(), 2);
        assert_eq!(c.candidates(), vec![("http://pc2/v1".to_string(), "k3".to_string()), ("https://cloud/v1".to_string(), "k1".to_string())]);
        c.url = "https://cloud/v1".into();
        assert_eq!(c.current_place().unwrap().kind, "cloud");
    }
}
