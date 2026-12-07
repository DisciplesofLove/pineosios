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

    /// Hand the settings to the agent (read when the system service starts).
    pub fn apply(&self) {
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
