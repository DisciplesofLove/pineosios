//! The free Bitcoin stamp for kept receipts (OpenTimestamps), batched the
//! same way JoyCreate does (`joy-receipts/src/witness.rs`).
//!
//! At most once an hour, and only right after Joy was used (no timer of its
//! own, so it never wakes the phone), every receipt kept since the last
//! stamp goes into one Merkle tree whose leaves are the receipts' CID
//! digests. Only the 32-byte root goes to the public calendars, which pay
//! Bitcoin's fee for everyone. A few hours later the proof is complete, and
//! [`proof_for`] gives any single receipt its own standard `.ots` proof.
//!
//! A batch names its receipts by month file and line range, so the stamp
//! log stays small however many calls there are.

use anyhow::{Context, Result};
use base64::Engine as _;
use joy_witness::{merkle, Proof};
use serde::{Deserialize, Serialize};
use std::path::Path;

const FILE: &str = "bitcoin-stamps.jsonl";
#[cfg(feature = "stamp")]
const LAST_TRY: &str = "bitcoin-stamps-last";
/// How often new receipts are stamped, and pending proofs asked about.
pub const EVERY_SECS: u64 = 3600;

fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

/// One stamp: the receipts it covers and the root's proof.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Batch {
    /// The month file (`2026-12.jsonl`) and its lines `from..to`.
    pub file: String,
    pub from: usize,
    pub to: usize,
    /// The Merkle root (hex) that went to the calendars.
    pub root: String,
    /// When it was stamped (Unix seconds).
    pub at: u64,
    /// The root's proof, a standard `.ots` file as base64.
    pub ots: String,
    /// The Bitcoin block it is in, once the proof is complete.
    #[serde(default)]
    pub bitcoin: Option<u64>,
}

impl Batch {
    fn proof(&self) -> Option<Proof> {
        Proof::from_bytes(&b64().decode(&self.ots).ok()?).ok()
    }
}

fn path(data_dir: &Path, name: &str) -> std::path::PathBuf {
    data_dir.join(super::DIR).join(name)
}

pub(crate) fn load(data_dir: &Path) -> Vec<Batch> {
    std::fs::read_to_string(path(data_dir, FILE)).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

pub(crate) fn save(data_dir: &Path, batches: &[Batch]) -> Result<()> {
    std::fs::create_dir_all(data_dir.join(super::DIR))?;
    let text: Vec<String> = batches.iter().filter_map(|b| serde_json::to_string(b).ok()).collect();
    let tmp = path(data_dir, &format!("{FILE}.tmp"));
    std::fs::write(&tmp, text.join("\n") + "\n").context("keeping the receipts' Bitcoin stamps")?;
    std::fs::rename(&tmp, path(data_dir, FILE)).context("keeping the receipts' Bitcoin stamps")
}

/// The leaves of lines `from..to` of a month file (damaged lines left out).
pub(crate) fn leaves(data_dir: &Path, file: &str, from: usize, to: usize) -> Vec<[u8; 32]> {
    let all = super::lines(data_dir, file);
    all.get(from..to.min(all.len())).unwrap_or_default().iter().flatten().filter_map(|k| super::digest_of(&k.cid).ok()).collect()
}

/// What still needs a stamp: (file, from, to) per month file.
pub(crate) fn unstamped(data_dir: &Path) -> Vec<(String, usize, usize)> {
    let batches = load(data_dir);
    let mut out = vec![];
    for f in super::files(data_dir) {
        let done = batches.iter().filter(|b| b.file == f).map(|b| b.to).max().unwrap_or(0);
        let n = super::line_count(data_dir, &f);
        if n > done {
            out.push((f, done, n));
        }
    }
    out
}

/// Stamps every receipt that has no stamp yet, one batch per month file,
/// through `http`. Gives how many receipts it covered.
pub fn stamp_new(data_dir: &Path, http: &dyn joy_witness::Http, now: u64) -> Result<usize> {
    let mut covered = 0;
    for (file, from, to) in unstamped(data_dir) {
        let leaves = leaves(data_dir, &file, from, to);
        if leaves.is_empty() {
            continue;
        }
        let root = merkle::root(&leaves)?;
        let proof = joy_witness::ots::stamp(http, root)?;
        let mut batches = load(data_dir);
        batches.push(Batch { file, from, to, root: hex::encode(root), at: now, ots: b64().encode(proof.to_bytes()), bitcoin: None });
        save(data_dir, &batches)?;
        covered += leaves.len();
    }
    Ok(covered)
}

/// Bitcoin takes a few hours; asking sooner only spends the phone's data.
const ASK_AFTER_SECS: u64 = 2 * 3600;
/// A stamp the calendars still haven't finished after this long is left be.
const GIVE_UP_SECS: u64 = 14 * 86_400;

/// Asks the calendars about stamps still waiting for Bitcoin. Gives how
/// many are now complete.
pub fn upgrade(data_dir: &Path, http: &dyn joy_witness::Http, now: u64) -> Result<usize> {
    let mut batches = load(data_dir);
    let mut done = 0;
    let mut changed = false;
    for b in batches.iter_mut().filter(|b| b.bitcoin.is_none()) {
        let age = now.saturating_sub(b.at);
        if !(ASK_AFTER_SECS..GIVE_UP_SECS).contains(&age) {
            continue;
        }
        let Some(mut p) = b.proof() else { continue };
        if joy_witness::ots::upgrade(http, &mut p).unwrap_or(false) {
            b.ots = b64().encode(p.to_bytes());
            changed = true;
            if let joy_witness::Notary::Bitcoin { height } = p.status() {
                b.bitcoin = Some(height);
                done += 1;
            }
        }
    }
    if changed {
        save(data_dir, &batches)?;
    }
    Ok(done)
}

/// A receipt's own `.ots` proof (over its CID digest), once it is stamped.
pub fn proof_for(data_dir: &Path, cid: &str) -> Option<Proof> {
    for b in load(data_dir).into_iter().rev() {
        let all = super::lines(data_dir, &b.file);
        let Some(range) = all.get(b.from..b.to.min(all.len())) else { continue };
        let kept: Vec<&super::Kept> = range.iter().flatten().collect();
        let Some(i) = kept.iter().position(|k| k.cid == cid) else { continue };
        let leaves: Vec<[u8; 32]> = kept.iter().filter_map(|k| super::digest_of(&k.cid).ok()).collect();
        return merkle::leaf_proof(&leaves, i, &b.proof()?).ok();
    }
    None
}

/// (receipts stamped, of those in a Bitcoin block).
pub(crate) fn counts(data_dir: &Path) -> (u64, u64) {
    let mut stamped = 0;
    let mut bitcoin = 0;
    for b in load(data_dir) {
        let n = (b.to - b.from) as u64;
        stamped += n;
        if b.bitcoin.is_some() {
            bitcoin += n;
        }
    }
    (stamped, bitcoin)
}

/// The calendars over https (ureq, the client the rest of the phone uses).
#[cfg(feature = "stamp")]
struct Calendars(ureq::Agent);

#[cfg(feature = "stamp")]
impl Calendars {
    fn new() -> Self {
        Calendars(ureq::AgentBuilder::new().timeout_connect(std::time::Duration::from_secs(12)).timeout(std::time::Duration::from_secs(25)).user_agent("pine-receipts").build())
    }

    fn read(r: Result<ureq::Response, ureq::Error>) -> Result<Option<Vec<u8>>> {
        match r {
            Ok(resp) => {
                let mut b = Vec::new();
                use std::io::Read as _;
                resp.into_reader().take(1 << 20).read_to_end(&mut b)?;
                Ok(Some(b))
            }
            Err(ureq::Error::Status(404, _)) => Ok(None),
            Err(e) => Err(anyhow::anyhow!("{e}")),
        }
    }
}

#[cfg(feature = "stamp")]
impl joy_witness::Http for Calendars {
    fn post(&self, url: &str, body: &[u8]) -> Result<Option<Vec<u8>>> {
        Self::read(self.0.post(url).set("Accept", joy_witness::ots::ACCEPT).send_bytes(body))
    }
    fn get(&self, url: &str) -> Result<Option<Vec<u8>>> {
        Self::read(self.0.get(url).set("Accept", joy_witness::ots::ACCEPT).call())
    }
}

/// Stamps and asks about pending stamps in the background, at most once
/// every [`EVERY_SECS`]. It runs only right after a call was kept, so a
/// phone nobody uses sends nothing. Never fails: it tries again next time.
pub(crate) fn tick_soon(_data_dir: &Path) {
    #[cfg(feature = "stamp")]
    {
        use std::sync::atomic::{AtomicBool, Ordering};
        static BUSY: AtomicBool = AtomicBool::new(false);
        let now = super::now_ms() / 1000;
        let last_path = path(_data_dir, LAST_TRY);
        let last: u64 = std::fs::read_to_string(&last_path).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        if now.saturating_sub(last) < EVERY_SECS || BUSY.swap(true, Ordering::AcqRel) {
            return;
        }
        let _ = std::fs::write(&last_path, now.to_string());
        let dir = _data_dir.to_path_buf();
        let started = std::thread::Builder::new().name("receipt-stamp".into()).spawn(move || {
            let http = Calendars::new();
            if let Err(e) = stamp_new(&dir, &http, now) {
                eprintln!("pine-receipts: Bitcoin stamp not made this hour: {e:#}");
            }
            let _ = upgrade(&dir, &http, now);
            BUSY.store(false, Ordering::Release);
        });
        if started.is_err() {
            BUSY.store(false, Ordering::Release);
        }
    }
}
