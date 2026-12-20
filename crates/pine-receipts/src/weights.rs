//! Model weights checked by hash, on download and before every load: the
//! phone's copy of JoyCreate's `joy-model-hash`, with the same file format,
//! signature and receipt fields, so the phone's own AI is held to the same
//! rule as the models on the PC.
//!
//! * **Pinned**: every weights file the phone downloads gets a line in
//!   `<data>/model-hashes.json`: its SHA-256, size, where the hash came from
//!   (`huggingface` when Hugging Face vouched for it, `built-in`, or
//!   `first-seen`) and which models it serves.
//! * **Signed**: the list is signed with this phone's receipt key (EIP-191
//!   over `Joy model hashes\n<sha256 of the entries>`). A list whose
//!   signature doesn't check out is still used for comparing, and an alert
//!   says so.
//! * **Checked on download**: a download whose hash isn't the upstream one is
//!   deleted and refused.
//! * **Checked on load**: before the phone's own AI answers, its file is
//!   hashed in full the first time after the app starts and whenever its
//!   size or date changed. A mismatch refuses the model until it is
//!   downloaded again, and writes an alert to `<data>/model-hash-alerts.jsonl`.
//!   `PINEOS_MODEL_VERIFY=full` hashes in full before every load; `off`
//!   turns the checks off.
//! * **On the receipt**: the hash that was checked goes on the receipt as
//!   `model.sha256`, with `run.weights` (`checked` or `first-seen`).

use crate::Key;
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

const BOOK: &str = "model-hashes.json";
const ALERTS: &str = "model-hash-alerts.jsonl";
/// What the list's signature covers, before the entries' SHA-256.
pub const SIGNED_TEXT: &str = "Joy model hashes\n";

/// The weights that answered, for a receipt.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Weights {
    pub sha256: String,
    /// `checked` (upstream vouched for it) or `first-seen`.
    pub status: &'static str,
}

/// The SHA-256 of a file, lower-case hex.
pub fn sha256_file(path: &Path) -> Result<String> {
    let mut f = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex::encode(h.finalize()))
}

/// Normalises an upstream hash: `sha256:ab…`, `"ab…"`, upper case. Anything
/// that isn't 64 hex digits afterwards (a Git ETag, say) is no hash at all.
pub fn clean(hash: &str) -> Option<String> {
    let h = hash.trim().trim_start_matches("W/").trim_matches('"').trim_start_matches("sha256:").trim_start_matches("sha256-").to_ascii_lowercase();
    (h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())).then_some(h)
}

/// One pinned weights file (field order as JoyCreate's, since the list's
/// signature covers their JSON).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub path: String,
    pub sha256: String,
    pub bytes: u64,
    /// The file's modified time when it was last hashed (ms).
    pub modified_ms: u64,
    /// Where the hash came from: `huggingface`, `built-in`, `upstream`, `first-seen`.
    pub source: String,
    pub pinned_ms: u64,
    /// Model ids this file answered as.
    #[serde(default)]
    pub models: Vec<String>,
}

impl Entry {
    fn status(&self) -> &'static str {
        if self.source == "first-seen" {
            "first-seen"
        } else {
            "checked"
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
struct BookFile {
    v: u32,
    signer: String,
    entries: Vec<Entry>,
    sig: String,
}

/// The SHA-256 of the entries as signed (sorted by path, compact JSON).
pub fn entries_digest(entries: &[Entry]) -> String {
    let mut e = entries.to_vec();
    e.sort_by(|a, b| a.path.cmp(&b.path));
    hex::encode(Sha256::digest(serde_json::to_string(&e).unwrap_or_default().as_bytes()))
}

/// A weights file that didn't match, or a hash list that was changed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Alert {
    pub ts_ms: u64,
    pub path: String,
    #[serde(default)]
    pub model: String,
    pub want: String,
    pub got: String,
    pub what: String,
}

struct Inner {
    entries: BTreeMap<String, Entry>,
    trusted: bool,
    /// Files hashed in full since the app started.
    checked: HashSet<String>,
    /// Files that failed a check: refused until they are pinned again.
    refused: HashSet<String>,
}

/// The pinned list of one phone.
pub struct Hashes {
    dir: PathBuf,
    key: Key,
    inner: Mutex<Inner>,
}

fn stamp(path: &Path) -> Result<(u64, u64)> {
    let m = std::fs::metadata(path).with_context(|| format!("{} isn't there", path.display()))?;
    let modified = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as u64).unwrap_or(0);
    Ok((m.len(), modified))
}

fn key_of(path: &Path) -> String {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()).display().to_string()
}

fn strict() -> bool {
    std::env::var("PINEOS_MODEL_VERIFY").is_ok_and(|v| v.trim().eq_ignore_ascii_case("full"))
}

fn refusal(model: Option<&str>, want: &str, got: &str) -> anyhow::Error {
    anyhow!(
        "The AI file for {} doesn't match its pinned hash, so Joy won't use it (pinned {}, found {}). Remove it in Settings > Phone's own AI and download it again.",
        model.unwrap_or("this model"),
        &want[..want.len().min(12)],
        &got[..got.len().min(12)]
    )
}

impl Hashes {
    /// The list kept in `data_dir`, signed with the phone's receipt key.
    pub fn open(data_dir: &Path) -> Result<Hashes> {
        let key = Key::load_or_make(data_dir)?;
        let mut entries = BTreeMap::new();
        let mut trusted = true;
        let mut broken = None;
        if let Ok(text) = std::fs::read_to_string(data_dir.join(BOOK)) {
            match serde_json::from_str::<BookFile>(&text) {
                Ok(book) => {
                    let signer = joy_witness::receipt::recover(&format!("{SIGNED_TEXT}{}", entries_digest(&book.entries)), &book.sig).ok();
                    trusted = signer.is_some_and(|s| s.eq_ignore_ascii_case(&key.address));
                    if !trusted {
                        broken = Some("the model hash list's signature doesn't check out: it was changed outside Joy");
                    }
                    entries = book.entries.into_iter().map(|e| (e.path.clone(), e)).collect();
                }
                Err(_) => {
                    trusted = false;
                    broken = Some("the model hash list is damaged");
                }
            }
        }
        let h = Hashes { dir: data_dir.to_path_buf(), key, inner: Mutex::new(Inner { entries, trusted, checked: HashSet::new(), refused: HashSet::new() }) };
        if let Some(what) = broken {
            h.alert(Alert { ts_ms: crate::now_ms(), path: data_dir.join(BOOK).display().to_string(), model: String::new(), want: String::new(), got: String::new(), what: what.into() });
        }
        Ok(h)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether the list on disk was signed by this phone.
    pub fn trusted(&self) -> bool {
        self.lock().trusted
    }

    pub fn entries(&self) -> Vec<Entry> {
        self.lock().entries.values().cloned().collect()
    }

    /// The file failed a check since the app started and is refused.
    pub fn refused(&self, path: &Path) -> bool {
        self.lock().refused.contains(&key_of(path))
    }

    pub fn entry(&self, path: &Path) -> Option<Entry> {
        self.lock().entries.get(&key_of(path)).cloned()
    }

    fn save(&self, inner: &mut Inner) -> Result<()> {
        let entries: Vec<Entry> = inner.entries.values().cloned().collect();
        let sig = self.key.sign(&format!("{SIGNED_TEXT}{}", entries_digest(&entries)))?;
        let book = BookFile { v: 1, signer: self.key.address.clone(), entries, sig };
        std::fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join(format!("{BOOK}.new"));
        std::fs::write(&tmp, serde_json::to_string_pretty(&book)?)?;
        std::fs::rename(&tmp, self.dir.join(BOOK))?;
        inner.trusted = true;
        Ok(())
    }

    fn alert(&self, a: Alert) {
        eprintln!("pine-receipts: {}: {} (pinned {}, found {})", a.what, a.path, a.want, a.got);
        let line = serde_json::to_string(&a).unwrap_or_default() + "\n";
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(self.dir.join(ALERTS)) {
            let _ = f.write_all(line.as_bytes());
        }
    }

    /// The newest alerts, newest first.
    pub fn alerts(&self, limit: usize) -> Vec<Alert> {
        let text = std::fs::read_to_string(self.dir.join(ALERTS)).unwrap_or_default();
        text.lines().rev().filter_map(|l| serde_json::from_str(l).ok()).take(limit).collect()
    }

    fn mismatch(&self, inner: &mut Inner, path: &str, model: Option<&str>, want: &str, got: &str) -> anyhow::Error {
        inner.refused.insert(path.to_string());
        inner.checked.remove(path);
        self.alert(Alert { ts_ms: crate::now_ms(), path: path.into(), model: model.unwrap_or("").into(), want: want.into(), got: got.into(), what: "weights don't match their pinned hash".into() });
        refusal(model, want, got)
    }

    fn upsert(&self, inner: &mut Inner, path: &str, sha: &str, (bytes, modified_ms): (u64, u64), source: &str, model: Option<&str>) -> Result<Entry> {
        let new = !inner.entries.contains_key(path);
        let e = inner.entries.entry(path.to_string()).or_insert_with(|| Entry { path: path.into(), sha256: sha.into(), bytes, modified_ms, source: source.into(), pinned_ms: crate::now_ms(), models: vec![] });
        let mut changed = new || e.sha256 != sha || e.bytes != bytes || e.modified_ms != modified_ms;
        e.sha256 = sha.into();
        e.bytes = bytes;
        e.modified_ms = modified_ms;
        if e.source == "first-seen" && source != "first-seen" {
            e.source = source.into();
            changed = true;
        }
        if let Some(m) = model.filter(|m| !m.is_empty() && !e.models.iter().any(|x| x == m)) {
            e.models.push(m.to_string());
            changed = true;
        }
        let e = e.clone();
        if changed {
            self.save(inner)?;
        }
        Ok(e)
    }

    /// A file that was just downloaded: hashed in full, compared with the
    /// upstream hash (`expected`, when there is one) and pinned. A file that
    /// doesn't match is deleted and refused.
    pub fn pin(&self, path: &Path, expected: Option<&str>, source: &str, model: Option<&str>) -> Result<Entry> {
        let got = sha256_file(path)?;
        let key = key_of(path);
        let st = stamp(path)?;
        let expected = expected.and_then(clean);
        let mut inner = self.lock();
        if let Some(want) = &expected {
            if *want != got {
                let e = self.mismatch(&mut inner, &key, model, want, &got);
                let _ = std::fs::remove_file(path);
                return Err(e.context("the download was deleted"));
            }
        } else if let Some(old) = inner.entries.get(&key).filter(|e| e.sha256 != got && e.source != "first-seen") {
            // Downloading again over a file upstream vouched for must give the same bytes.
            let want = old.sha256.clone();
            let e = self.mismatch(&mut inner, &key, model, &want, &got);
            let _ = std::fs::remove_file(path);
            return Err(e.context("the download was deleted"));
        }
        let source = if expected.is_some() { source } else { "first-seen" };
        inner.refused.remove(&key);
        inner.checked.insert(key.clone());
        if expected.is_none() {
            inner.entries.remove(&key);
        }
        self.upsert(&mut inner, &key, &got, st, source, model)
    }

    /// A file about to be loaded: the hash that was checked, or an error when
    /// it doesn't match its pin (or `upstream`).
    pub fn check(&self, path: &Path, model: Option<&str>, upstream: Option<&str>) -> Result<Weights> {
        let key = key_of(path);
        let st = stamp(path)?;
        let upstream = upstream.and_then(clean);
        {
            let mut inner = self.lock();
            if inner.refused.contains(&key) {
                let e = inner.entries.get(&key).map(|e| e.sha256.clone()).unwrap_or_default();
                return Err(refusal(model, &e, "a changed file"));
            }
            if let Some(e) = inner.entries.get(&key).cloned().filter(|e| (e.bytes, e.modified_ms) == st && !strict()) {
                if let Some(u) = upstream.as_ref().filter(|u| **u != e.sha256) {
                    let u = u.clone();
                    return Err(self.mismatch(&mut inner, &key, model, &u, &e.sha256));
                }
                if inner.checked.contains(&key) {
                    self.upsert(&mut inner, &key, &e.sha256, st, &e.source, model)?;
                    return Ok(Weights { sha256: e.sha256.clone(), status: e.status() });
                }
            }
        }
        let got = sha256_file(path)?;
        let mut inner = self.lock();
        let pinned = inner.entries.get(&key).cloned();
        if let Some(e) = &pinned {
            if e.sha256 != got {
                let want = e.sha256.clone();
                return Err(self.mismatch(&mut inner, &key, model, &want, &got));
            }
        }
        if let Some(u) = &upstream {
            if *u != got {
                return Err(self.mismatch(&mut inner, &key, model, u, &got));
            }
        }
        let source = match (&pinned, &upstream) {
            (Some(e), None) => e.source.clone(),
            (_, Some(_)) => "upstream".to_string(),
            (None, None) => "first-seen".to_string(),
        };
        inner.checked.insert(key.clone());
        let e = self.upsert(&mut inner, &key, &got, st, &source, model)?;
        Ok(Weights { sha256: e.sha256.clone(), status: e.status() })
    }

    /// A weights file that was removed: its pin goes with it, so a fresh
    /// download (maybe a newer upstream file) starts clean.
    pub fn forget(&self, path: &Path) -> Result<()> {
        let key = key_of(path);
        let mut inner = self.lock();
        inner.checked.remove(&key);
        inner.refused.remove(&key);
        if inner.entries.remove(&key).is_some() {
            self.save(&mut inner)?;
        }
        Ok(())
    }
}

static HASHES: OnceLock<Hashes> = OnceLock::new();

/// The phone's list, once [`install`] ran.
pub fn global() -> Option<&'static Hashes> {
    HASHES.get()
}

/// Starts checking model weights, keeping the list in `data_dir`. Once at
/// start; later calls do nothing. `PINEOS_MODEL_VERIFY=off` turns it off.
pub fn install(data_dir: &Path) -> Result<()> {
    if HASHES.get().is_some() {
        return Ok(());
    }
    if std::env::var("PINEOS_MODEL_VERIFY").is_ok_and(|v| v.trim() == "off") {
        anyhow::bail!("model hash checks are turned off (PINEOS_MODEL_VERIFY=off)");
    }
    let _ = HASHES.set(Hashes::open(data_dir)?);
    Ok(())
}

/// Checks a file before it is loaded; `Ok(None)` when checks aren't on.
pub fn check_file(path: &Path, model: Option<&str>, upstream: Option<&str>) -> Result<Option<Weights>> {
    match global() {
        Some(h) => h.check(path, model, upstream).map(Some),
        None => Ok(None),
    }
}

/// Pins a file just downloaded. Without [`install`] it is still compared
/// with `expected`, and deleted when it doesn't match.
pub fn pin_download(path: &Path, expected: Option<&str>, source: &str, model: Option<&str>) -> Result<Option<Entry>> {
    match global() {
        Some(h) => h.pin(path, expected, source, model).map(Some),
        None => {
            if let Some(want) = expected.and_then(clean) {
                let got = sha256_file(path)?;
                if got != want {
                    let _ = std::fs::remove_file(path);
                    return Err(refusal(model, &want, &got).context("the download was deleted"));
                }
            }
            Ok(None)
        }
    }
}

/// The bus service `models` (the native apps' download code and Settings):
///
/// * `pin {path, expected, source, model}` → the pinned entry: a file just
///   downloaded, compared with the upstream hash (deleted when it differs)
/// * `check {path, model, upstream}` → `{sha256, status}`: before a load
/// * `forget {path}`: the file was removed
/// * `status` → `{on, files, trusted, alerts}`
pub fn handle(method: &str, a: &Value) -> Result<Value, String> {
    let path = || a["path"].as_str().filter(|p| !p.is_empty()).map(PathBuf::from).ok_or_else(|| "missing 'path'".to_string());
    let s = |k: &str| a[k].as_str().filter(|x| !x.is_empty());
    match method {
        "pin" => {
            let e = pin_download(&path()?, s("expected"), s("source").unwrap_or("upstream"), s("model")).map_err(|e| format!("{e:#}"))?;
            Ok(e.map(|e| json!({ "sha256": e.sha256, "status": e.status(), "source": e.source })).unwrap_or(json!({ "on": false })))
        }
        "check" => {
            let w = check_file(&path()?, s("model"), s("upstream")).map_err(|e| format!("{e:#}"))?;
            Ok(w.map(|w| json!(w)).unwrap_or(json!({ "on": false })))
        }
        "forget" => {
            if let Some(h) = global() {
                h.forget(&path()?).map_err(|e| format!("{e:#}"))?;
            }
            Ok(json!({ "ok": true }))
        }
        "status" => Ok(summary()),
        m => Err(format!("unknown models method '{m}'")),
    }
}

/// A short status for Settings: files pinned, alerts, list signed.
pub fn summary() -> Value {
    match global() {
        Some(h) => json!({ "on": true, "files": h.entries().len(), "trusted": h.trusted(), "alerts": h.alerts(20) }),
        None => json!({ "on": false }),
    }
}

#[cfg(test)]
#[path = "weights_tests.rs"]
mod tests;
