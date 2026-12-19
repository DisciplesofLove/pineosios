//! OpenTimestamps proofs on Bitcoin: the free second witness.
//!
//! Only a SHA-256 fingerprint is ever sent. Free public calendar servers
//! gather many fingerprints into one Bitcoin transaction and pay its fee;
//! a few hours later the proof can be completed ("upgraded") and from then
//! on shows the fingerprint existed no later than that Bitcoin block.
//!
//! The format is parsed and written here (the subset calendars use), and
//! proofs are standard `.ots` files the official `ots verify` tool reads.
//! Nothing here opens a connection: [`Http`] is given by the app, and the
//! pure steps ([`stamp_asks`], [`stamp_from`], [`upgrade_asks`],
//! [`upgrade_with`]) let a caller with its own async client (Electron, via
//! WebAssembly) do the same.
//!
//! Moved here from `joy-track`'s notary so Joy Track, Joy Compute and the
//! Electron app share one implementation.

use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;
use sha2::{Digest, Sha256};

/// Public calendars (run by different people; any one is enough).
pub const CALENDARS: &[&str] = &["https://a.pool.opentimestamps.org", "https://b.pool.opentimestamps.org"];

const MAGIC: &[u8] = b"\x00OpenTimestamps\x00\x00Proof\x00\xbf\x89\xe2\xe8\x84\xe8\x92\x94";
const PENDING: [u8; 8] = [0x83, 0xdf, 0xe3, 0x0d, 0x2e, 0xf9, 0x0c, 0x8e];
const BITCOIN: [u8; 8] = [0x05, 0x88, 0x96, 0x0d, 0x73, 0xd7, 0x19, 0x01];
/// The `Accept` header calendars expect.
pub const ACCEPT: &str = "application/vnd.opentimestamps.v1";

/// Minimal HTTP, so each app uses its own client and tests a fake one.
pub trait Http {
    /// POST `body`; Ok(None) for a 404.
    fn post(&self, url: &str, body: &[u8]) -> Result<Option<Vec<u8>>>;
    fn get(&self, url: &str) -> Result<Option<Vec<u8>>>;
}

// ------------------------------------------------------------ the format

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Op {
    Append(Vec<u8>),
    Prepend(Vec<u8>),
    Sha256,
    Sha1,
    Ripemd160,
    Keccak256,
    Reverse,
    Hexlify,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Attestation {
    Pending(String),
    Bitcoin(u64),
    Other([u8; 8], Vec<u8>),
}

/// A commitment tree: the message here, what attests it, and operations
/// leading to further commitments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Timestamp {
    pub(crate) msg: Vec<u8>,
    pub(crate) attestations: Vec<Attestation>,
    pub(crate) ops: Vec<(Op, Timestamp)>,
}

impl Op {
    pub(crate) fn apply(&self, msg: &[u8]) -> Result<Vec<u8>> {
        Ok(match self {
            Op::Append(a) => [msg, a].concat(),
            Op::Prepend(p) => [p.as_slice(), msg].concat(),
            Op::Sha256 => Sha256::digest(msg).to_vec(),
            Op::Reverse => msg.iter().rev().cloned().collect(),
            Op::Hexlify => msg.iter().map(|b| format!("{b:02x}")).collect::<String>().into_bytes(),
            Op::Sha1 | Op::Ripemd160 | Op::Keccak256 => bail!("this proof uses a hash Joy doesn't check (only sha256)"),
        })
    }
    fn tag(&self) -> u8 {
        match self {
            Op::Append(_) => 0xf0,
            Op::Prepend(_) => 0xf1,
            Op::Reverse => 0xf2,
            Op::Hexlify => 0xf3,
            Op::Sha1 => 0x02,
            Op::Ripemd160 => 0x03,
            Op::Sha256 => 0x08,
            Op::Keccak256 => 0x67,
        }
    }
}

struct Reader<'a> {
    b: &'a [u8],
    depth: usize,
}

impl<'a> Reader<'a> {
    fn byte(&mut self) -> Result<u8> {
        let (&x, rest) = self.b.split_first().ok_or_else(|| anyhow!("proof ends too soon"))?;
        self.b = rest;
        Ok(x)
    }
    fn bytes(&mut self, n: usize) -> Result<Vec<u8>> {
        if self.b.len() < n {
            bail!("proof ends too soon");
        }
        let (a, rest) = self.b.split_at(n);
        self.b = rest;
        Ok(a.to_vec())
    }
    fn varuint(&mut self) -> Result<u64> {
        let mut v = 0u64;
        for shift in (0..64).step_by(7) {
            let b = self.byte()?;
            v |= ((b & 0x7f) as u64) << shift;
            if b & 0x80 == 0 {
                return Ok(v);
            }
        }
        bail!("bad number in proof")
    }
    fn varbytes(&mut self, max: usize) -> Result<Vec<u8>> {
        let n = self.varuint()? as usize;
        if n > max {
            bail!("proof field too long");
        }
        self.bytes(n)
    }

    fn timestamp(&mut self, msg: Vec<u8>) -> Result<Timestamp> {
        self.depth += 1;
        if self.depth > 256 {
            bail!("proof is nested too deeply");
        }
        let mut t = Timestamp { msg, attestations: vec![], ops: vec![] };
        let mut tag = self.byte()?;
        while tag == 0xff {
            let next = self.byte()?;
            self.item(&mut t, next)?;
            tag = self.byte()?;
        }
        self.item(&mut t, tag)?;
        self.depth -= 1;
        Ok(t)
    }

    fn item(&mut self, t: &mut Timestamp, tag: u8) -> Result<()> {
        if tag == 0x00 {
            let kind: [u8; 8] = self.bytes(8)?.try_into().unwrap();
            let payload = self.varbytes(8192)?;
            let mut p = Reader { b: &payload, depth: 0 };
            t.attestations.push(match kind {
                PENDING => Attestation::Pending(String::from_utf8(p.varbytes(1000)?).context("bad calendar address")?),
                BITCOIN => Attestation::Bitcoin(p.varuint()?),
                other => Attestation::Other(other, payload.clone()),
            });
            return Ok(());
        }
        let op = match tag {
            0xf0 => Op::Append(self.varbytes(4096)?),
            0xf1 => Op::Prepend(self.varbytes(4096)?),
            0xf2 => Op::Reverse,
            0xf3 => Op::Hexlify,
            0x02 => Op::Sha1,
            0x03 => Op::Ripemd160,
            0x08 => Op::Sha256,
            0x67 => Op::Keccak256,
            other => bail!("unknown step 0x{other:02x} in proof"),
        };
        let next = op.apply(&t.msg)?;
        let child = self.timestamp(next)?;
        t.ops.push((op, child));
        Ok(())
    }
}

fn put_varuint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

fn put_varbytes(out: &mut Vec<u8>, b: &[u8]) {
    put_varuint(out, b.len() as u64);
    out.extend_from_slice(b);
}

impl Attestation {
    fn write(&self, out: &mut Vec<u8>) {
        let (kind, payload) = match self {
            Attestation::Pending(uri) => {
                let mut p = vec![];
                put_varbytes(&mut p, uri.as_bytes());
                (PENDING, p)
            }
            Attestation::Bitcoin(h) => {
                let mut p = vec![];
                put_varuint(&mut p, *h);
                (BITCOIN, p)
            }
            Attestation::Other(k, p) => (*k, p.clone()),
        };
        out.extend_from_slice(&kind);
        put_varbytes(out, &payload);
    }
}

impl Timestamp {
    fn write(&self, out: &mut Vec<u8>) {
        let n_att = self.attestations.len();
        for (i, a) in self.attestations.iter().enumerate() {
            let last_item = i + 1 == n_att && self.ops.is_empty();
            if !last_item {
                out.push(0xff);
            }
            out.push(0x00);
            a.write(out);
        }
        for (i, (op, child)) in self.ops.iter().enumerate() {
            if i + 1 < self.ops.len() {
                out.push(0xff);
            }
            out.push(op.tag());
            match op {
                Op::Append(a) | Op::Prepend(a) => put_varbytes(out, a),
                _ => {}
            }
            child.write(out);
        }
    }

    fn walk<'s>(&'s self, f: &mut dyn FnMut(&'s Timestamp, &'s Attestation)) {
        for a in &self.attestations {
            f(self, a);
        }
        for (_, c) in &self.ops {
            c.walk(f);
        }
    }

    fn walk_mut(&mut self, f: &mut dyn FnMut(&mut Timestamp)) {
        f(self);
        for (_, c) in &mut self.ops {
            c.walk_mut(f);
        }
    }
}

/// A detached proof: the fingerprint that was stamped and its tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proof {
    pub(crate) digest: [u8; 32],
    pub(crate) tree: Timestamp,
}

impl Proof {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        put_varuint(&mut out, 1);
        out.push(0x08);
        out.extend_from_slice(&self.digest);
        self.tree.write(&mut out);
        out
    }

    pub fn from_bytes(b: &[u8]) -> Result<Proof> {
        let rest = b.strip_prefix(MAGIC).ok_or_else(|| anyhow!("not an OpenTimestamps proof"))?;
        let mut r = Reader { b: rest, depth: 0 };
        if r.varuint()? != 1 {
            bail!("unknown proof version");
        }
        if r.byte()? != 0x08 {
            bail!("proof isn't for a SHA-256 fingerprint");
        }
        let digest: [u8; 32] = r.bytes(32)?.try_into().unwrap();
        let tree = r.timestamp(digest.to_vec())?;
        Ok(Proof { digest, tree })
    }

    pub fn digest(&self) -> [u8; 32] {
        self.digest
    }

    pub fn status(&self) -> Notary {
        let mut heights = vec![];
        let mut pending = vec![];
        self.tree.walk(&mut |_, a| match a {
            Attestation::Bitcoin(h) => heights.push(*h),
            Attestation::Pending(u) => pending.push(u.clone()),
            Attestation::Other(..) => {}
        });
        match heights.into_iter().min() {
            Some(height) => Notary::Bitcoin { height },
            None if !pending.is_empty() => Notary::Pending { calendars: pending },
            None => Notary::None,
        }
    }

    /// (block height, merkle root as block explorers print it) for each Bitcoin attestation.
    pub fn bitcoin_claims(&self) -> Vec<(u64, String)> {
        let mut out = vec![];
        self.tree.walk(&mut |t, a| {
            if let Attestation::Bitcoin(h) = a {
                out.push((*h, t.msg.iter().rev().map(|b| format!("{b:02x}")).collect()));
            }
        });
        out
    }
}

/// What a proof shows so far.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "status")]
pub enum Notary {
    /// Not stamped.
    None,
    /// Sent to the calendars; Bitcoin confirms it in a few hours.
    Pending { calendars: Vec<String> },
    /// In Bitcoin: the fingerprint existed by this block.
    Bitcoin { height: u64 },
}

/// Where stamping `digest` posts it: one URL per calendar (body: the 32 bytes).
pub fn stamp_asks() -> Vec<String> {
    CALENDARS.iter().map(|c| format!("{c}/digest")).collect()
}

/// The proof from the calendars' answers to [`stamp_asks`]: (URL, body or
/// None when that calendar didn't answer). At least one must have answered.
pub fn stamp_from(digest: [u8; 32], answers: &[(String, Option<Vec<u8>>)]) -> Result<Proof> {
    let mut tree = Timestamp { msg: digest.to_vec(), attestations: vec![], ops: vec![] };
    let mut errors = vec![];
    for (url, body) in answers {
        let Some(body) = body else {
            errors.push(format!("{url}: no answer"));
            continue;
        };
        let mut r = Reader { b: body, depth: 0 };
        match r.timestamp(digest.to_vec()) {
            Ok(t) => {
                tree.attestations.extend(t.attestations);
                tree.ops.extend(t.ops);
            }
            Err(e) => errors.push(format!("{url}: {e}")),
        }
    }
    if tree.ops.is_empty() && tree.attestations.is_empty() {
        bail!("no notary calendar answered ({})", errors.join("; "));
    }
    Ok(Proof { digest, tree })
}

fn pending_asks(t: &Timestamp) -> Vec<(String, String)> {
    let hex: String = t.msg.iter().map(|b| format!("{b:02x}")).collect();
    t.attestations
        .iter()
        .filter_map(|a| match a {
            Attestation::Pending(u) if u.starts_with("https://") && !u.contains(|c: char| c.is_whitespace()) => Some((u.clone(), format!("{}/timestamp/{hex}", u.trim_end_matches('/')))),
            _ => None,
        })
        .collect()
}

/// The URLs to GET to complete a proof's pending parts (empty when none).
pub fn upgrade_asks(proof: &Proof) -> Vec<String> {
    let mut out = vec![];
    proof.tree.walk(&mut |t, a| {
        if matches!(a, Attestation::Pending(_)) {
            for (_, url) in pending_asks(t) {
                if !out.contains(&url) {
                    out.push(url);
                }
            }
        }
    });
    out
}

/// Completes a proof from the answers to [`upgrade_asks`] (URL, body or
/// None). True when it changed: a pending part is now in Bitcoin.
pub fn upgrade_with(proof: &mut Proof, answers: &[(String, Option<Vec<u8>>)]) -> Result<bool> {
    let mut changed = false;
    let mut err = None;
    proof.tree.walk_mut(&mut |t| {
        for (uri, url) in pending_asks(t) {
            let Some((_, Some(body))) = answers.iter().find(|(u, _)| *u == url) else { continue };
            let mut r = Reader { b: body, depth: 0 };
            match r.timestamp(t.msg.clone()) {
                Ok(more) => {
                    let mut has_btc = false;
                    more.walk(&mut |_, a| has_btc |= matches!(a, Attestation::Bitcoin(_)));
                    if has_btc {
                        t.attestations.retain(|a| a != &Attestation::Pending(uri.clone()));
                        t.attestations.extend(more.attestations);
                        t.ops.extend(more.ops);
                        changed = true;
                    }
                }
                Err(e) => err = Some(e),
            }
        }
    });
    if !changed {
        if let Some(e) = err {
            return Err(e);
        }
    }
    Ok(changed)
}

/// Send a fingerprint to the calendars. At least one must answer.
pub fn stamp(http: &dyn Http, digest: [u8; 32]) -> Result<Proof> {
    let answers: Vec<(String, Option<Vec<u8>>)> = stamp_asks().into_iter().map(|url| {
        let body = http.post(&url, &digest).ok().flatten();
        (url, body)
    }).collect();
    stamp_from(digest, &answers)
}

/// Ask the calendars whether Bitcoin has confirmed the pending parts.
/// Returns true when the proof changed.
pub fn upgrade(http: &dyn Http, proof: &mut Proof) -> Result<bool> {
    let mut answers = vec![];
    let mut err = None;
    for url in upgrade_asks(proof) {
        match http.get(&url) {
            Ok(body) => answers.push((url, body)),
            Err(e) => err = Some(e),
        }
    }
    let changed = upgrade_with(proof, &answers)?;
    if !changed {
        if let Some(e) = err {
            return Err(e);
        }
    }
    Ok(changed)
}

/// The URLs [`check_block`] reads, in order: the block's hash by height,
/// then the block (blockstream.info's public API).
pub fn block_hash_url(height: u64) -> String {
    format!("https://blockstream.info/api/block-height/{height}")
}

/// See [`block_hash_url`].
pub fn block_url(hash: &str) -> String {
    format!("https://blockstream.info/api/block/{hash}")
}

/// The block's time when its merkle root is the one a proof claims, from
/// the block explorer's answer to [`block_url`].
pub fn block_time_from(block_json: &[u8], merkle_root: &str) -> Result<Option<i64>> {
    let v: serde_json::Value = serde_json::from_slice(block_json)?;
    if v["merkle_root"].as_str() != Some(merkle_root) {
        return Ok(None);
    }
    Ok(Some(v["timestamp"].as_i64().unwrap_or(0)))
}

/// Check a Bitcoin claim against the real block, using a public block
/// explorer (blockstream.info). Ok(true) = the block's merkle root matches.
pub fn check_block(http: &dyn Http, height: u64, merkle_root: &str) -> Result<bool> {
    Ok(block_time(http, height, merkle_root)?.is_some())
}

/// Like [`check_block`], and gives the block's time (seconds since 1970)
/// when the merkle root matches.
pub fn block_time(http: &dyn Http, height: u64, merkle_root: &str) -> Result<Option<i64>> {
    let hash = http.get(&block_hash_url(height))?.ok_or_else(|| anyhow!("no block {height} yet"))?;
    let hash = String::from_utf8(hash)?.trim().to_string();
    if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        bail!("the block explorer gave a strange answer");
    }
    let block = http.get(&block_url(&hash))?.ok_or_else(|| anyhow!("block {hash} not found"))?;
    block_time_from(&block, merkle_root)
}
