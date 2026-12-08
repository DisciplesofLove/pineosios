//! Hypercore built into JoyCreate (port of the Electron app's
//! `src/lib/hyper/*`). Every topic is a signed, append-only Hypercore log:
//! nobody can change or drop an entry without the copy on every other PC
//! noticing, because each block is checked against its writer's key before
//! it is stored.
//!
//! - Each PC writes its own core per topic; the other PCs keep read-only
//!   copies. Reading a topic merges every writer's entries by time, which is
//!   what the Electron app used Autobase for.
//! - A topic is a log (entries) or key-value records (latest write wins per
//!   key, Hyperbee-style), both stored as log entries.
//! - Cores replicate with the Hypercore wire protocol (`hypercore-protocol`,
//!   Noise-encrypted) over the cluster's signed link, so only the owner's
//!   paired PCs take part, at home or over the internet links.
//!
//! Joy AI keeps its learning record here and A.T.O.M its memory and what it
//! did (see [`cns`]); A.T.O.M can also use topics directly through its
//! `app:hyper_*` actions.

pub mod drive;
pub mod public;
pub mod replicate;
pub mod topic;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{bail, Context, Result};
use hypercore::{Hypercore, HypercoreBuilder, PartialKeypair, SigningKey, Storage, VerifyingKey};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub use topic::{topic_key, topic_key_hex};

/// Most entries a read returns.
pub const MAX_READ: usize = 1000;
/// Largest entry, as JSON.
pub const MAX_ENTRY_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Entries in order.
    Log,
    /// Key-value records, latest write wins per key.
    Kv,
    /// Files (Hyperdrive-style): a path per key, the file's bytes in the
    /// writer's own core.
    Drive,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct TopicRec {
    pub(crate) scope: String,
    pub(crate) subject: String,
    pub(crate) kind: Kind,
    /// This PC's writable core (hex public key).
    pub(crate) own: String,
    /// Every other PC's core for this topic (hex public keys).
    #[serde(default)]
    pub(crate) writers: Vec<String>,
    /// Kept the same on the owner's paired PCs.
    pub(crate) shared: bool,
    pub(crate) opened: i64,
    /// On the public network: anyone with its link can follow it.
    #[serde(default)]
    pub(crate) public: bool,
    /// Writers taken in from people outside the owner's PCs (the link's
    /// writer, or ones trusted by hand).
    #[serde(default)]
    pub(crate) trusted: Vec<String>,
    /// Take in every writer anyone on the public network names (a group
    /// where everyone with the link may write).
    #[serde(default)]
    pub(crate) open: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct Registry {
    #[serde(default)]
    topics: BTreeMap<String, TopicRec>,
    /// Writer key (hex) -> the PC's name, as it told us.
    #[serde(default)]
    names: BTreeMap<String, String>,
}

/// One writer of a topic, as shown on the Hypercore card.
#[derive(Debug, Clone, Serialize)]
pub struct WriterInfo {
    pub key: String,
    pub pc: String,
    pub length: u64,
    /// Blocks held here (less than `length` while a copy is incomplete).
    pub have: u64,
    pub own: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct TopicInfo {
    pub scope: String,
    pub subject: String,
    pub kind: Kind,
    pub discovery_key: String,
    pub shared: bool,
    /// On the public network, with the link others follow it by.
    pub public: bool,
    pub link: String,
    pub opened: i64,
    pub writers: Vec<WriterInfo>,
    /// Entries across all writers.
    pub entries: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct AppendResult {
    /// The entry's position in this PC's core, counting from 1 (as Electron).
    pub seq: u64,
    /// sha256 of the stored block.
    pub hash: String,
    pub discovery_key: String,
}

/// One entry of a topic, from any writer.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Record {
    pub writer: String,
    pub pc: String,
    pub own: bool,
    /// Position in the writer's core, from 0.
    pub index: u64,
    /// When the writer wrote it (ms).
    pub t: i64,
    pub value: Value,
}

/// How replication with one paired PC went last time.
#[derive(Debug, Clone, Default, Serialize)]
pub struct PeerSync {
    pub id: String,
    pub name: String,
    pub at: i64,
    pub ok: bool,
    pub error: Option<String>,
    /// Blocks received in the last round.
    pub received: u64,
    pub channels: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub device_key: String,
    pub folder: String,
    pub topics: usize,
    pub cores: usize,
    /// Whether this PC syncs with paired PCs (the cluster is on).
    pub syncing: bool,
    pub peers: Vec<PeerSync>,
}

/// What a stored block holds.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Block {
    pub(crate) t: i64,
    /// Log entry, or the value of a key-value write (`null` deletes).
    #[serde(default)]
    pub(crate) v: Value,
    /// Key of a key-value write.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) k: Option<String>,
}

pub(crate) type Core = Arc<tokio::sync::Mutex<Hypercore>>;

struct Inner {
    root: PathBuf,
    primary: [u8; 32],
    device: String,
    reg: Mutex<Registry>,
    cores: tokio::sync::Mutex<HashMap<String, Core>>,
    peers: Mutex<BTreeMap<String, PeerSync>>,
    /// Bumped on every local write and every block another PC sends.
    changes: tokio::sync::watch::Sender<u64>,
    syncing: std::sync::atomic::AtomicBool,
    kick: tokio::sync::Notify,
}

/// The Hypercore layer. Cheap to clone.
#[derive(Clone)]
pub struct Hyper(Arc<Inner>);

pub(crate) fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn topic_id(scope: &str, subject: &str) -> String {
    format!("{scope}:{subject}")
}

static SHARED: OnceLock<Hyper> = OnceLock::new();

impl Hyper {
    /// The app's Hypercore layer, opened once on the app's data folder.
    pub fn shared(data_dir: &Path) -> Result<Hyper> {
        if let Some(h) = SHARED.get() {
            return Ok(h.clone());
        }
        let h = Hyper::open(data_dir)?;
        Ok(SHARED.get_or_init(|| h).clone())
    }

    /// The app's layer if something opened it already.
    pub fn current() -> Option<Hyper> {
        SHARED.get().cloned()
    }

    /// Opens (or makes) `<data_dir>/hyper`. Doesn't sync until
    /// [`Hyper::attach_cluster`].
    pub fn open(data_dir: &Path) -> Result<Hyper> {
        let root = data_dir.join("hyper");
        std::fs::create_dir_all(root.join("cores")).with_context(|| format!("couldn't make {}", root.display()))?;
        let pk_path = root.join("primary-key");
        let primary = match std::fs::read_to_string(&pk_path).ok().and_then(|t| hex::decode(t.trim()).ok()).filter(|b| b.len() == 32) {
            Some(b) => b.try_into().expect("32 bytes"),
            None => {
                let k: [u8; 32] = rand::random();
                std::fs::write(&pk_path, hex::encode(k))?;
                k
            }
        };
        let reg: Registry = std::fs::read_to_string(root.join("topics.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let device = hex::encode(signing_key(&primary, "joycreate-swarm-identity").verifying_key().to_bytes());
        let (changes, _) = tokio::sync::watch::channel(0);
        Ok(Hyper(Arc::new(Inner {
            root,
            primary,
            device,
            reg: Mutex::new(reg),
            cores: tokio::sync::Mutex::new(HashMap::new()),
            peers: Mutex::new(BTreeMap::new()),
            changes,
            syncing: Default::default(),
            kick: tokio::sync::Notify::new(),
        })))
    }

    /// This PC's Hypercore identity (hex public key).
    pub fn device_key(&self) -> &str {
        &self.0.device
    }

    pub fn folder(&self) -> &Path {
        &self.0.root
    }

    /// Fires on every local write and on blocks from other PCs.
    pub fn subscribe(&self) -> tokio::sync::watch::Receiver<u64> {
        self.0.changes.subscribe()
    }

    pub(crate) fn bump(&self) {
        self.0.changes.send_modify(|n| *n += 1);
    }

    pub(crate) fn save(&self, reg: &Registry) -> Result<()> {
        let tmp = self.0.root.join("topics.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(reg)?)?;
        std::fs::rename(&tmp, self.0.root.join("topics.json"))?;
        Ok(())
    }

    pub(crate) fn rec(&self, scope: &str, subject: &str) -> Option<TopicRec> {
        lock(&self.0.reg).topics.get(&topic_id(scope, subject)).cloned()
    }

    /// Opens (or makes) a topic. `shared` topics are kept the same on the
    /// owner's paired PCs; an existing topic keeps its own setting.
    pub async fn open_topic(&self, scope: &str, subject: &str, kind: Kind, shared: bool) -> Result<TopicInfo> {
        topic::check(scope, subject)?;
        let rec = {
            let mut reg = lock(&self.0.reg);
            let id = topic_id(scope, subject);
            if let Some(r) = reg.topics.get(&id) {
                if r.kind != kind {
                    bail!("{scope}:{subject} is a {} topic, not a {} one.", kind_name(r.kind), kind_name(kind));
                }
                r.clone()
            } else {
                let own = hex::encode(signing_key(&self.0.primary, &topic::core_name(scope, subject)).verifying_key().to_bytes());
                let r = TopicRec { scope: scope.into(), subject: subject.into(), kind, own, writers: vec![], shared, opened: now_ms(), public: false, trusted: vec![], open: false };
                reg.topics.insert(id, r.clone());
                self.save(&reg)?;
                r
            }
        };
        self.core(&rec.own).await?;
        self.info(&rec).await
    }

    /// Keeps a topic the same on the paired PCs, or only on this one.
    pub fn set_shared(&self, scope: &str, subject: &str, shared: bool) -> Result<()> {
        let mut reg = lock(&self.0.reg);
        let r = reg.topics.get_mut(&topic_id(scope, subject)).with_context(|| format!("There's no topic {scope}:{subject}."))?;
        r.shared = shared;
        let reg2 = reg.clone();
        drop(reg);
        self.save(&reg2)?;
        if shared {
            self.0.kick.notify_one();
        }
        Ok(())
    }

    /// The writable or read-only core for a key, opened once.
    pub(crate) async fn core(&self, key_hex: &str) -> Result<Core> {
        let mut cores = self.0.cores.lock().await;
        if let Some(c) = cores.get(key_hex) {
            return Ok(c.clone());
        }
        let key: [u8; 32] = hex::decode(key_hex).ok().and_then(|b| b.try_into().ok()).context("bad core key")?;
        let dir = self.0.root.join("cores").join(key_hex);
        let exists = dir.join("oplog").exists();
        let secret = self.own_secret(key_hex);
        let reopened = if exists {
            // A core whose saved files hypercore can't read must fail by itself,
            // not take the app's background work down with a panic.
            let opening = async { anyhow::Ok(HypercoreBuilder::new(Storage::new_disk(&dir, false).await?).open(true).build().await?) };
            match futures::FutureExt::catch_unwind(std::panic::AssertUnwindSafe(opening)).await {
                Ok(Ok(core)) => Some(core),
                // hypercore 0.16 can't reopen a read-only core it took blocks
                // into ("Encoding failed ... out of bounds"). Another device's
                // core is only a copy: put it aside (never deleted) and start
                // it over; the next round fetches it again.
                Ok(Err(e)) if secret.is_none() => {
                    let aside = self.0.root.join("cores").join(format!("{key_hex}.old-{}", now_ms()));
                    std::fs::rename(&dir, &aside).with_context(|| format!("core {}: {e:#}", &key_hex[..key_hex.len().min(8)]))?;
                    let _ = std::fs::remove_dir_all(&aside);
                    None
                }
                Ok(Err(e)) => return Err(e),
                Err(_) => bail!("The saved data for core {} couldn't be opened. Its files are untouched in {}.", &key_hex[..key_hex.len().min(8)], dir.display()),
            }
        } else {
            None
        };
        let core = if let Some(core) = reopened {
            core
        } else {
            let public = VerifyingKey::from_bytes(&key).context("bad core key")?;
            std::fs::create_dir_all(&dir)?;
            HypercoreBuilder::new(Storage::new_disk(&dir, true).await?).key_pair(PartialKeypair { public, secret }).build().await?
        };
        if core.key_pair().public.to_bytes() != key {
            bail!("core {key_hex} on disk has another key");
        }
        let c: Core = Arc::new(tokio::sync::Mutex::new(core));
        cores.insert(key_hex.to_string(), c.clone());
        Ok(c)
    }

    /// The signing key for one of this PC's own cores.
    fn own_secret(&self, key_hex: &str) -> Option<SigningKey> {
        let reg = lock(&self.0.reg);
        let r = reg.topics.values().find(|r| r.own == key_hex)?;
        Some(signing_key(&self.0.primary, &topic::core_name(&r.scope, &r.subject)))
    }

    pub(crate) async fn append_block(&self, scope: &str, subject: &str, kind: Kind, block: &Block) -> Result<AppendResult> {
        let rec = match self.rec(scope, subject) {
            Some(r) => r,
            None => {
                self.open_topic(scope, subject, kind, true).await?;
                self.rec(scope, subject).context("topic missing")?
            }
        };
        if rec.kind != kind {
            bail!("{scope}:{subject} is a {} topic.", kind_name(rec.kind));
        }
        let bytes = serde_json::to_vec(block)?;
        if bytes.len() > MAX_ENTRY_BYTES {
            bail!("That entry is too big ({} KB, most is {} KB).", bytes.len() / 1024, MAX_ENTRY_BYTES / 1024);
        }
        let core = self.core(&rec.own).await?;
        let out = core.lock().await.append(&bytes).await?;
        self.bump();
        self.0.kick.notify_one();
        if rec.public {
        }
        Ok(AppendResult { seq: out.length, hash: hex::encode(Sha256::digest(&bytes)), discovery_key: topic_key_hex(scope, subject) })
    }

    /// Adds an entry to a log topic (opened as shared if new).
    pub async fn append(&self, scope: &str, subject: &str, value: Value) -> Result<AppendResult> {
        self.append_block(scope, subject, Kind::Log, &Block { t: now_ms(), v: value, k: None }).await
    }

    /// Sets a key in a key-value topic (opened as shared if new).
    pub async fn put(&self, scope: &str, subject: &str, key: &str, value: Value) -> Result<AppendResult> {
        if key.is_empty() || key.len() > 512 {
            bail!("A key is 1-512 characters.");
        }
        self.append_block(scope, subject, Kind::Kv, &Block { t: now_ms(), v: value, k: Some(key.into()) }).await
    }

    /// Removes a key from a key-value topic.
    pub async fn delete(&self, scope: &str, subject: &str, key: &str) -> Result<AppendResult> {
        self.put(scope, subject, key, Value::Null).await
    }

    /// Every entry of a topic from every writer, oldest first (the last
    /// `limit` when there are more).
    pub async fn records(&self, scope: &str, subject: &str, limit: usize) -> Result<Vec<Record>> {
        let rec = self.rec(scope, subject).with_context(|| format!("There's no topic {scope}:{subject}."))?;
        let names = lock(&self.0.reg).names.clone();
        let mut out = Vec::new();
        for w in std::iter::once(&rec.own).chain(rec.writers.iter()) {
            let core = self.core(w).await?;
            let mut core = core.lock().await;
            let len = core.info().length;
            for i in 0..len {
                let Some(bytes) = core.get(i).await? else { continue };
                let Ok(b) = serde_json::from_slice::<Block>(&bytes) else { continue };
                let v = match &b.k {
                    Some(k) => serde_json::json!({ "key": k, "value": b.v }),
                    None => b.v,
                };
                let own = *w == rec.own;
                let pc = if own { "this PC".to_string() } else { names.get(w).cloned().unwrap_or_else(|| format!("PC {}", &w[..8])) };
                out.push(Record { writer: w.clone(), pc, own, index: i, t: b.t, value: v });
            }
        }
        out.sort_by(|a, b| (a.t, &a.writer, a.index).cmp(&(b.t, &b.writer, b.index)));
        let limit = limit.clamp(1, MAX_READ);
        if out.len() > limit {
            out.drain(..out.len() - limit);
        }
        Ok(out)
    }

    /// This PC's own entries of a log topic, `[start, end)` (Electron's `readLog`).
    pub async fn read_own(&self, scope: &str, subject: &str, start: u64, end: Option<u64>) -> Result<Vec<Value>> {
        let rec = self.rec(scope, subject).with_context(|| format!("There's no topic {scope}:{subject}."))?;
        let core = self.core(&rec.own).await?;
        let mut core = core.lock().await;
        let len = core.info().length;
        let end = end.unwrap_or(len).min(len).min(start + MAX_READ as u64);
        let mut out = Vec::new();
        for i in start..end {
            if let Some(bytes) = core.get(i).await? {
                out.push(serde_json::from_slice::<Block>(&bytes).map(|b| b.v).unwrap_or(Value::Null));
            }
        }
        Ok(out)
    }

    /// The current key-value records of a topic across every writer: per
    /// key, the latest write wins (ties go to the larger writer key). Keys
    /// whose latest write is a delete are left out unless `with_deleted`.
    pub async fn kv(&self, scope: &str, subject: &str, with_deleted: bool) -> Result<BTreeMap<String, KvValue>> {
        let rec = self.rec(scope, subject).with_context(|| format!("There's no topic {scope}:{subject}."))?;
        if rec.kind != Kind::Kv {
            bail!("{scope}:{subject} is a {}, not key-value records.", kind_name(rec.kind));
        }
        self.latest(&rec, with_deleted).await
    }

    /// Latest write per key across every writer (key-value and drive topics).
    pub(crate) async fn latest(&self, rec: &TopicRec, with_deleted: bool) -> Result<BTreeMap<String, KvValue>> {
        let mut out: BTreeMap<String, KvValue> = BTreeMap::new();
        for w in std::iter::once(&rec.own).chain(rec.writers.iter()) {
            let core = self.core(w).await?;
            let mut core = core.lock().await;
            let len = core.info().length;
            for i in 0..len {
                let Some(bytes) = core.get(i).await? else { continue };
                let Ok(b) = serde_json::from_slice::<Block>(&bytes) else { continue };
                let Some(k) = b.k else { continue };
                let newer = out.get(&k).is_none_or(|old| (b.t, w.as_str()) >= (old.t, old.writer.as_str()));
                if newer {
                    out.insert(k, KvValue { value: b.v, t: b.t, writer: w.clone(), own: *w == rec.own });
                }
            }
        }
        if !with_deleted {
            out.retain(|_, v| !v.value.is_null());
        }
        Ok(out)
    }

    pub async fn get(&self, scope: &str, subject: &str, key: &str) -> Result<Option<Value>> {
        Ok(self.kv(scope, subject, false).await?.remove(key).map(|v| v.value))
    }

    async fn info(&self, rec: &TopicRec) -> Result<TopicInfo> {
        let names = lock(&self.0.reg).names.clone();
        let mut writers = Vec::new();
        let mut entries = 0;
        for w in std::iter::once(&rec.own).chain(rec.writers.iter()) {
            let core = self.core(w).await?;
            let i = core.lock().await.info();
            entries += i.contiguous_length;
            let own = *w == rec.own;
            let pc = if own { "this PC".to_string() } else { names.get(w).cloned().unwrap_or_else(|| format!("PC {}", &w[..8])) };
            writers.push(WriterInfo { key: w.clone(), pc, length: i.length, have: i.contiguous_length, own });
        }
        Ok(TopicInfo {
            scope: rec.scope.clone(),
            subject: rec.subject.clone(),
            kind: rec.kind,
            discovery_key: topic_key_hex(&rec.scope, &rec.subject),
            shared: rec.shared,
            public: rec.public,
            link: String::new(),
            opened: rec.opened,
            writers,
            entries,
        })
    }

    pub async fn topics(&self) -> Result<Vec<TopicInfo>> {
        let recs: Vec<TopicRec> = lock(&self.0.reg).topics.values().cloned().collect();
        let mut out = Vec::new();
        for r in recs {
            out.push(self.info(&r).await?);
        }
        Ok(out)
    }

    pub async fn topic(&self, scope: &str, subject: &str) -> Result<TopicInfo> {
        let rec = self.rec(scope, subject).with_context(|| format!("There's no topic {scope}:{subject}."))?;
        self.info(&rec).await
    }

    pub async fn status(&self) -> Status {
        let cores = self.0.cores.lock().await.len();
        let topics = lock(&self.0.reg).topics.len();
        Status {
            device_key: self.0.device.clone(),
            folder: self.0.root.display().to_string(),
            topics,
            cores,
            syncing: self.0.syncing.load(std::sync::atomic::Ordering::Relaxed),
            peers: lock(&self.0.peers).values().cloned().collect(),
        }
    }

    /// Shared topics with their writers, as told to a paired PC.
    pub(crate) fn shared_topics(&self) -> Vec<TopicRec> {
        lock(&self.0.reg).topics.values().filter(|r| r.shared).cloned().collect()
    }

    /// Topics on the public network.
    pub(crate) fn public_topics(&self) -> Vec<TopicRec> {
        lock(&self.0.reg).topics.values().filter(|r| r.public).cloned().collect()
    }

    /// Takes in writers from someone outside the owner's PCs: only ones
    /// this PC trusts for a topic it already follows (any, for open topics).
    pub(crate) fn learn_public(&self, remote: &[replicate::HelloTopic]) -> Result<()> {
        let mut reg = lock(&self.0.reg);
        let mut changed = false;
        for t in remote {
            let Some(rec) = reg.topics.get_mut(&topic_id(&t.scope, &t.subject)) else { continue };
            if !rec.public || rec.kind != t.kind || t.dk != topic_key_hex(&t.scope, &t.subject) {
                continue;
            }
            for w in &t.writers {
                let ok = w.key.len() == 64 && hex::decode(&w.key).is_ok() && w.key != rec.own && !rec.writers.contains(&w.key);
                if ok && (rec.open || rec.trusted.contains(&w.key)) {
                    rec.writers.push(w.key.clone());
                    changed = true;
                }
            }
        }
        if changed {
            let r = reg.clone();
            drop(reg);
            self.save(&r)?;
        }
        Ok(())
    }

    /// Trusts another person's writer for a public topic (a group member).
    pub fn trust_writer(&self, scope: &str, subject: &str, writer: &str) -> Result<()> {
        if writer.len() != 64 || hex::decode(writer).is_err() {
            bail!("A writer key is 64 hex characters.");
        }
        let mut reg = lock(&self.0.reg);
        let r = reg.topics.get_mut(&topic_id(scope, subject)).with_context(|| format!("There's no topic {scope}:{subject}."))?;
        if !r.trusted.iter().any(|w| w == writer) {
            r.trusted.push(writer.to_string());
        }
        let r2 = reg.clone();
        drop(reg);
        self.save(&r2)
    }

    fn name_of(&self, key: &str) -> Option<String> {
        lock(&self.0.reg).names.get(key).cloned()
    }

    /// Learns another PC's cores for shared topics (following topics the
    /// paired PC has that this one doesn't yet).
    fn learn(&self, remote: &[replicate::HelloTopic], pc_name: &str) -> Result<()> {
        let mut reg = lock(&self.0.reg);
        let mut changed = false;
        for t in remote {
            if topic::check(&t.scope, &t.subject).is_err() || t.dk != topic_key_hex(&t.scope, &t.subject) {
                continue;
            }
            let id = topic_id(&t.scope, &t.subject);
            if !reg.topics.contains_key(&id) {
                let own = hex::encode(signing_key(&self.0.primary, &topic::core_name(&t.scope, &t.subject)).verifying_key().to_bytes());
                reg.topics.insert(id.clone(), TopicRec { scope: t.scope.clone(), subject: t.subject.clone(), kind: t.kind, own, writers: vec![], shared: true, opened: now_ms(), public: false, trusted: vec![], open: false });
                changed = true;
            }
            let rec = reg.topics.get_mut(&id).expect("just added");
            if !rec.shared || rec.kind != t.kind {
                continue;
            }
            let own = rec.own.clone();
            for w in &t.writers {
                if w.key.len() != 64 || hex::decode(&w.key).is_err() || w.key == rec.own || rec.writers.contains(&w.key) {
                    continue;
                }
                rec.writers.push(w.key.clone());
                changed = true;
            }
            for w in &t.writers {
                // A PC names its own cores; others pass on what they were told.
                let name = if w.own { Some(pc_name.to_string()) } else { w.pc.clone() };
                if let Some(n) = name.filter(|n| !n.is_empty() && w.key != own) {
                    if reg.names.get(&w.key) != Some(&n) {
                        reg.names.insert(w.key.clone(), n);
                        changed = true;
                    }
                }
            }
        }
        if changed {
            let r = reg.clone();
            drop(reg);
            self.save(&r)?;
        }
        Ok(())
    }

    #[allow(dead_code)]
    fn note_peer(&self, p: PeerSync) {
        lock(&self.0.peers).insert(p.id.clone(), p);
    }
}

/// A key-value record's current value and who wrote it.
#[derive(Debug, Clone, Serialize)]
pub struct KvValue {
    pub value: Value,
    pub t: i64,
    pub writer: String,
    pub own: bool,
}

pub(crate) fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Log => "log",
        Kind::Kv => "key-value",
        Kind::Drive => "drive",
    }
}

/// A deterministic ed25519 key for one of this PC's cores.
pub(crate) fn signing_key(primary: &[u8; 32], name: &str) -> SigningKey {
    let mut h = blake2::Blake2b512::new();
    blake2::Digest::update(&mut h, primary);
    blake2::Digest::update(&mut h, b"joycreate/hyper/v1/");
    blake2::Digest::update(&mut h, name.as_bytes());
    let full = blake2::Digest::finalize(h);
    let mut seed = [0u8; 32];
    seed.copy_from_slice(&full[..32]);
    SigningKey::from_bytes(&seed)
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn sync_pair(a: &Hyper, b: &Hyper) -> (Result<replicate::Round>, Result<replicate::Round>) {
        let (x, y) = tokio::io::duplex(64 * 1024);
        let t = std::time::Duration::from_secs(60);
        let (ra, rb) = tokio::join!(tokio::time::timeout(t, replicate::round(a, x, true, "phone")), tokio::time::timeout(t, replicate::round(b, y, false, "pc")));
        (ra.unwrap_or_else(|_| Err(anyhow::anyhow!("phone timed out"))), rb.unwrap_or_else(|_| Err(anyhow::anyhow!("pc timed out"))))
    }

    /// Like Terry's phone and PC: rounds keep working, quickly and with
    /// nothing lost, when either side restarts between them (each then
    /// reopens the other's core from disk).
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn rounds_keep_working_when_either_side_restarts() {
        let (tp, tc) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut phone = Hyper::open(tp.path()).unwrap();
        let mut pc = Hyper::open(tc.path()).unwrap();
        phone.append("chat", "me", serde_json::json!({ "n": 0 })).await.unwrap();
        pc.append("chat", "me", serde_json::json!({ "n": 0 })).await.unwrap();
        for step in 1..=4u32 {
            let started = std::time::Instant::now();
            let (a, b) = sync_pair(&phone, &pc).await;
            if a.is_err() || b.is_err() {
                panic!("step {step}: phone {:?} / pc {:?}", a.err().map(|e| format!("{e:#}")), b.err().map(|e| format!("{e:#}")));
            }
            assert!(started.elapsed() < std::time::Duration::from_secs(10), "step {step} took {:?}", started.elapsed());
            for h in [&phone, &pc] {
                assert_eq!(h.records("chat", "me", 100).await.unwrap().len() as u32, 2 * step, "step {step}");
            }
            if step % 2 == 1 { drop(phone); phone = Hyper::open(tp.path()).unwrap(); } else { drop(pc); pc = Hyper::open(tc.path()).unwrap(); }
            phone.append("chat", "me", serde_json::json!({ "n": step })).await.unwrap();
            pc.append("chat", "me", serde_json::json!({ "n": step })).await.unwrap();
        }
    }

    #[tokio::test]
    async fn logs_and_records_survive_a_restart() {
        let t = tempfile::tempdir().unwrap();
        let h = Hyper::open(t.path()).unwrap();
        let dev = h.device_key().to_string();
        let r = h.append("provenance", "agent-1", serde_json::json!({ "did": "made a thing" })).await.unwrap();
        assert_eq!(r.seq, 1);
        h.append("provenance", "agent-1", serde_json::json!("second")).await.unwrap();
        h.put("settings", "x", "colour", serde_json::json!("blue")).await.unwrap();
        h.put("settings", "x", "colour", serde_json::json!("green")).await.unwrap();
        h.put("settings", "x", "size", serde_json::json!(3)).await.unwrap();
        h.delete("settings", "x", "size").await.unwrap();
        assert!(h.append("settings", "x", serde_json::json!(1)).await.is_err());
        drop(h);
        let h = Hyper::open(t.path()).unwrap();
        assert_eq!(h.device_key(), dev);
        let own = h.read_own("provenance", "agent-1", 0, None).await.unwrap();
        assert_eq!(own, vec![serde_json::json!({ "did": "made a thing" }), serde_json::json!("second")]);
        // Still writable after a restart.
        assert_eq!(h.append("provenance", "agent-1", serde_json::json!(3)).await.unwrap().seq, 3);
        let kv = h.kv("settings", "x", false).await.unwrap();
        assert_eq!(kv.len(), 1);
        assert_eq!(kv["colour"].value, serde_json::json!("green"));
        let topics = h.topics().await.unwrap();
        assert_eq!(topics.len(), 2);
        assert_eq!(topics.iter().find(|t| t.scope == "provenance").unwrap().entries, 3);
    }
}
