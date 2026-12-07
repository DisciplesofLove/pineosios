//! Drives (the Electron app's Hyperdrive): shared folders of files. A
//! drive is a topic of kind [`Kind::Drive`]; each writer keeps its files'
//! bytes in its own core as raw 64 KB blocks, followed by one entry naming
//! the path, size, sha256 and where the blocks are. Listing a drive merges
//! every writer's entries (latest per path wins). Blocks arrive checked
//! against the writer's signature like every Hypercore block, and a file
//! is checked against its sha256 again when it is read.

use std::path::Path;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};

use crate::{now_ms, Block, Hyper, Kind, TopicRec};

pub const CHUNK: usize = 64 * 1024;
/// Largest file a drive takes.
pub const MAX_FILE: u64 = 16 * 1024 * 1024 * 1024;
/// Largest file [`Hyper::drive_read`] returns in memory.
pub const MAX_READ: u64 = 64 * 1024 * 1024;
/// Raw blocks start with this byte (entries are JSON and start with `{`).
const RAW: u8 = 0;
const BATCH: usize = 16;

/// Called with (bytes done, total) while a file goes in or out.
pub type OnProgress<'a> = &'a (dyn Fn(u64, u64) + Send + Sync);

#[derive(Debug, Clone, Serialize, Deserialize)]
struct FileMeta {
    size: u64,
    /// First block in the writer's core, and how many.
    start: u64,
    blocks: u64,
    sha256: String,
}

/// One file of a drive.
#[derive(Debug, Clone, Serialize)]
pub struct DriveFile {
    pub path: String,
    pub size: u64,
    pub sha256: String,
    /// When it was written (ms).
    pub at: i64,
    /// Who wrote it ("this PC", a paired PC's name, or "PC 1a2b…").
    pub pc: String,
    pub own: bool,
    /// Every block is on this PC, so it can be opened now.
    pub here: bool,
}

/// `/folder/name.ext`: forward slashes, no `..`, no empty parts.
pub fn clean_path(p: &str) -> Result<String> {
    let parts: Vec<&str> = p.split(['/', '\\']).filter(|s| !s.is_empty() && *s != ".").collect();
    if parts.is_empty() || parts.iter().any(|s| *s == ".." || s.contains(':')) {
        bail!("That isn't a path in a drive (use something like /notes/plan.txt).");
    }
    let out = format!("/{}", parts.join("/"));
    if out.len() > 512 {
        bail!("That path is too long.");
    }
    Ok(out)
}

impl Hyper {
    async fn drive_rec(&self, scope: &str, subject: &str, make: bool) -> Result<TopicRec> {
        let rec = match self.rec(scope, subject) {
            Some(r) => r,
            None if make => {
                self.open_topic(scope, subject, Kind::Drive, true).await?;
                self.rec(scope, subject).context("drive missing")?
            }
            None => bail!("There's no drive {scope}:{subject}."),
        };
        if rec.kind != Kind::Drive {
            bail!("{scope}:{subject} is a {}, not a drive.", crate::kind_name(rec.kind));
        }
        Ok(rec)
    }

    /// Adds (or replaces) a file from memory.
    pub async fn drive_put(&self, scope: &str, subject: &str, path: &str, bytes: &[u8]) -> Result<DriveFile> {
        let rec = self.drive_rec(scope, subject, true).await?;
        self.put_from(&rec, path, bytes, bytes.len() as u64, None).await
    }

    /// Adds (or replaces) a file from this PC's disk.
    pub async fn drive_put_file(&self, scope: &str, subject: &str, path: &str, local: &Path, progress: Option<OnProgress<'_>>) -> Result<DriveFile> {
        let rec = self.drive_rec(scope, subject, true).await?;
        let f = tokio::fs::File::open(local).await.with_context(|| format!("couldn't open {}", local.display()))?;
        let size = f.metadata().await?.len();
        self.put_from(&rec, path, tokio::io::BufReader::new(f), size, progress).await
    }

    async fn put_from(&self, rec: &TopicRec, path: &str, mut r: impl AsyncRead + Unpin, size: u64, progress: Option<OnProgress<'_>>) -> Result<DriveFile> {
        let path = clean_path(path)?;
        if size > MAX_FILE {
            bail!("That file is too big for a drive (most is {} GB).", MAX_FILE >> 30);
        }
        let core = self.core(&rec.own).await?;
        // The core stays locked so the file's blocks sit together.
        let mut c = core.lock().await;
        let start = c.info().length;
        let mut hash = Sha256::new();
        let (mut done, mut blocks) = (0u64, 0u64);
        let mut batch: Vec<Vec<u8>> = Vec::with_capacity(BATCH);
        let mut buf = vec![0u8; CHUNK];
        loop {
            let mut n = 0;
            while n < CHUNK {
                let m = r.read(&mut buf[n..]).await?;
                if m == 0 {
                    break;
                }
                n += m;
            }
            if n > 0 {
                hash.update(&buf[..n]);
                let mut b = Vec::with_capacity(n + 1);
                b.push(RAW);
                b.extend_from_slice(&buf[..n]);
                batch.push(b);
                done += n as u64;
                blocks += 1;
            }
            if batch.len() >= BATCH || (n < CHUNK && !batch.is_empty()) {
                c.append_batch(&batch).await?;
                batch.clear();
                if let Some(p) = progress {
                    p(done, size);
                }
            }
            if n < CHUNK {
                break;
            }
        }
        let meta = FileMeta { size: done, start, blocks, sha256: hex::encode(hash.finalize()) };
        let t = now_ms();
        let entry = serde_json::to_vec(&Block { t, v: serde_json::to_value(&meta)?, k: Some(path.clone()) })?;
        c.append(&entry).await?;
        drop(c);
        self.bump();
        self.0.kick.notify_one();
        Ok(DriveFile { path, size: meta.size, sha256: meta.sha256, at: t, pc: "this PC".into(), own: true, here: true })
    }

    /// Removes a file (for every PC that syncs the drive).
    pub async fn drive_delete(&self, scope: &str, subject: &str, path: &str) -> Result<()> {
        let rec = self.drive_rec(scope, subject, false).await?;
        let path = clean_path(path)?;
        let entry = serde_json::to_vec(&Block { t: now_ms(), v: Value::Null, k: Some(path) })?;
        self.core(&rec.own).await?.lock().await.append(&entry).await?;
        self.bump();
        self.0.kick.notify_one();
        Ok(())
    }

    /// The drive's files (under `prefix`, such as `/notes`), by path.
    pub async fn drive_list(&self, scope: &str, subject: &str, prefix: &str) -> Result<Vec<DriveFile>> {
        let rec = self.drive_rec(scope, subject, false).await?;
        let prefix = if prefix.trim().is_empty() || prefix.trim() == "/" { String::new() } else { clean_path(prefix)? };
        let names = crate::lock(&self.0.reg).names.clone();
        let mut out = Vec::new();
        for (path, v) in self.latest(&rec, false).await? {
            if !prefix.is_empty() && path != prefix && !path.starts_with(&format!("{prefix}/")) {
                continue;
            }
            let Ok(meta) = serde_json::from_value::<FileMeta>(v.value.clone()) else { continue };
            let here = self.core(&v.writer).await?.lock().await.info().contiguous_length >= meta.start + meta.blocks;
            let pc = if v.own { "this PC".to_string() } else { names.get(&v.writer).cloned().unwrap_or_else(|| format!("PC {}…", &v.writer[..8])) };
            out.push(DriveFile { path, size: meta.size, sha256: meta.sha256, at: v.t, pc, own: v.own, here });
        }
        Ok(out)
    }

    async fn find(&self, scope: &str, subject: &str, path: &str) -> Result<(crate::KvValue, FileMeta)> {
        let rec = self.drive_rec(scope, subject, false).await?;
        let path = clean_path(path)?;
        let v = self.latest(&rec, false).await?.remove(&path).with_context(|| format!("There's no {path} in that drive."))?;
        let meta: FileMeta = serde_json::from_value(v.value.clone()).context("bad file entry")?;
        Ok((v, meta))
    }

    /// Reads a file into memory (up to 64 MB), checked against its sha256.
    pub async fn drive_read(&self, scope: &str, subject: &str, path: &str) -> Result<Vec<u8>> {
        let (v, meta) = self.find(scope, subject, path).await?;
        if meta.size > MAX_READ {
            bail!("That file is {} MB; save it to a folder instead.", meta.size >> 20);
        }
        let mut out = Vec::with_capacity(meta.size as usize);
        self.blocks(&v.writer, &meta, None, &mut out).await?;
        Ok(out)
    }

    /// Saves a file to this PC's disk, checked against its sha256.
    pub async fn drive_get_file(&self, scope: &str, subject: &str, path: &str, dest: &Path, progress: Option<OnProgress<'_>>) -> Result<DriveFile> {
        let (v, meta) = self.find(scope, subject, path).await?;
        if let Some(d) = dest.parent() {
            tokio::fs::create_dir_all(d).await?;
        }
        let tmp = dest.with_extension("joyhyper-part");
        let mut f = tokio::fs::File::create(&tmp).await.with_context(|| format!("couldn't write {}", dest.display()))?;
        let r = self.blocks(&v.writer, &meta, progress, &mut f).await;
        if let Err(e) = r {
            drop(f);
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(e);
        }
        f.flush().await?;
        drop(f);
        tokio::fs::rename(&tmp, dest).await?;
        let names = crate::lock(&self.0.reg).names.clone();
        let pc = if v.own { "this PC".to_string() } else { names.get(&v.writer).cloned().unwrap_or_else(|| format!("PC {}…", &v.writer[..8])) };
        Ok(DriveFile { path: clean_path(path)?, size: meta.size, sha256: meta.sha256, at: v.t, pc, own: v.own, here: true })
    }

    /// Writes a file's blocks to `out`, then checks the sha256.
    async fn blocks(&self, writer: &str, meta: &FileMeta, progress: Option<OnProgress<'_>>, out: &mut (impl tokio::io::AsyncWrite + Unpin)) -> Result<()> {
        let core = self.core(writer).await?;
        let mut hash = Sha256::new();
        let mut done = 0u64;
        for i in meta.start..meta.start + meta.blocks {
            let b = core.lock().await.get(i).await?.context("That file isn't fully on this PC yet; it arrives with the next sync.")?;
            if b.first() != Some(&RAW) {
                bail!("That file's data is damaged.");
            }
            hash.update(&b[1..]);
            out.write_all(&b[1..]).await?;
            done += (b.len() - 1) as u64;
            if let Some(p) = progress {
                p(done, meta.size);
            }
        }
        if hex::encode(hash.finalize()) != meta.sha256 || done != meta.size {
            bail!("That file doesn't match its checksum.");
        }
        Ok(())
    }
}
