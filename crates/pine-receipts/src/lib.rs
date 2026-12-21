//! A receipt for every AI call the phone makes: Joy through JoyCreate on
//! the owner's PC or cloud, any other AI service, the phone's own AI
//! (MediaPipe on Android, Apple Intelligence on iPhone) and Joy's voice.
//!
//! Same format as JoyCreate (`joycreate-rust` crate `joy-receipts`) and the
//! Electron app (Create, `ipld_receipt_service.ts`), so a phone receipt
//! checks out with the same tools:
//!
//! * **Content-addressed IPLD**: an `inference-receipt` record encoded as
//!   dag-cbor and named by its CIDv1 (sha2-256, base32 `bafy…`).
//! * **Signed**: this phone's own receipt key (secp256k1, holds no funds)
//!   signs `Joy inference receipt\n<cid without sig>` (EIP-191).
//! * **Stamped on Bitcoin for free**: at most once an hour, and only when
//!   Joy is being used, the new receipts' CIDs go into one Merkle tree and
//!   only its 32-byte root goes to the public OpenTimestamps calendars
//!   (feature `stamp`). Each receipt then has its own `.ots` proof.
//! * **Cheap on a phone**: fingerprints of the question and the answer,
//!   never their text; one JSON line (under 1 KB) per call in
//!   `inference-receipts/<yyyy-mm>.jsonl`; no chain writes, no pinning, no
//!   timers of its own. Nothing leaves the phone but the hourly 32 bytes.

mod ipld;
pub mod weights;
mod witness;

pub use weights::Weights;
pub use witness::{proof_for, stamp_new, upgrade, Batch, EVERY_SECS};

use anyhow::{bail, Context, Result};
use ipld::{encode_value, Cid, DAG_CBOR};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, RwLock};

const DIR: &str = "inference-receipts";
const KEY_FILE: &str = "inference-receipt-key.json";
/// What a receipt's signature covers, before the unsigned receipt's CID.
pub const SIGNED_TEXT: &str = "Joy inference receipt\n";

/// SHA-256 of some bytes: how requests and answers are fingerprinted.
pub fn sha(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// One finished AI call, for a receipt.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Call {
    /// The model the phone asked for, such as `joy-ai`.
    pub requested: String,
    /// The model that answered (what the service said, when it said).
    pub model: String,
    /// How it was reached: `JoyCreate`, `OpenAiCompatible`, `MediaPipe`,
    /// `AppleIntelligence`, ...
    pub provider: String,
    /// Answered by the phone itself, not over the network.
    pub on_phone: bool,
    /// What kind of call, when it isn't a chat answer (`speech`).
    pub kind: Option<String>,
    /// SHA-256 of the request exactly as sent.
    pub prompt: [u8; 32],
    /// SHA-256 of the answer.
    pub output: [u8; 32],
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub ms: u64,
    /// The call failed or was cut short after it started answering.
    pub stopped: bool,
    /// The weights file that answered, when it is on this phone and was
    /// checked by hash (see [`weights`]).
    pub weights: Option<Weights>,
}

/// One kept receipt: its CID and the record itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    pub cid: String,
    pub receipt: Value,
}

/// This phone's receipt key (secp256k1, never holds funds).
pub struct Key {
    key: k256::ecdsa::SigningKey,
    /// Its Ethereum-style address, lower case `0x…`.
    pub address: String,
}

fn address_of(key: &k256::ecdsa::VerifyingKey) -> String {
    use sha3::{Digest as _, Keccak256};
    let point = key.to_encoded_point(false);
    format!("0x{}", hex::encode(&Keccak256::digest(&point.as_bytes()[1..])[12..]))
}

impl Key {
    fn from_secret(secret: &[u8]) -> Result<Key> {
        let key = k256::ecdsa::SigningKey::from_slice(secret).context("the receipt key is damaged")?;
        let address = address_of(key.verifying_key());
        Ok(Key { key, address })
    }

    /// The key kept in `data_dir`, made the first time.
    pub fn load_or_make(data_dir: &Path) -> Result<Key> {
        let path = data_dir.join(KEY_FILE);
        if let Ok(text) = std::fs::read_to_string(&path) {
            let v: Value = serde_json::from_str(&text).context("the receipt key file is damaged")?;
            let secret = hex::decode(v["secret"].as_str().unwrap_or("")).context("the receipt key file is damaged")?;
            return Key::from_secret(&secret);
        }
        let key = loop {
            if let Ok(k) = Key::from_secret(&rand::random::<[u8; 32]>()) {
                break k;
            }
        };
        std::fs::create_dir_all(data_dir)?;
        let body = json!({ "secret": hex::encode(key.key.to_bytes()), "address": key.address, "note": "Signs this phone's inference receipts. Holds no funds." });
        std::fs::write(&path, serde_json::to_string_pretty(&body)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }
        Ok(key)
    }

    /// An Ethereum `personal_sign` signature over `message`, 0x-hex.
    pub fn sign(&self, message: &str) -> Result<String> {
        use sha3::{Digest as _, Keccak256};
        let mut h = Keccak256::new();
        h.update(format!("\x19Ethereum Signed Message:\n{}", message.len()).as_bytes());
        h.update(message.as_bytes());
        let (sig, rec) = self.key.sign_prehash_recoverable(&h.finalize()).context("signing the receipt")?;
        let mut out = sig.to_bytes().to_vec();
        out.push(27 + rec.to_byte());
        Ok(format!("0x{}", hex::encode(out)))
    }
}

/// The dag-cbor bytes of a receipt, the IPLD block its CID names.
pub fn block(receipt: &Value) -> Result<Vec<u8>> {
    encode_value(receipt)
}

/// A receipt's CID (CIDv1, dag-cbor, sha2-256, base32).
pub fn cid_of(receipt: &Value) -> Result<String> {
    Ok(Cid::of(DAG_CBOR, &block(receipt)?).to_string_b32())
}

/// The 32-byte digest inside a CID: the leaf a Bitcoin stamp covers.
pub fn digest_of(cid: &str) -> Result<[u8; 32]> {
    Ok(Cid::parse(cid)?.digest)
}

/// The receipt for one call, unsigned, in Create's `IpldInferenceReceipt`
/// shape (the same fields JoyCreate's receipts have); what Create has no
/// field for goes under `run`.
pub fn build(call: &Call, issuer: &str, payer: &str, ts_ms: u64) -> Value {
    let output = hex::encode(call.output);
    let mut run = Map::new();
    run.insert("provider".into(), json!(call.provider));
    if call.requested != call.model && !call.requested.is_empty() {
        run.insert("requested".into(), json!(call.requested));
    }
    run.insert("ms".into(), json!(call.ms));
    run.insert("in".into(), json!(call.input_tokens));
    run.insert("out".into(), json!(call.output_tokens));
    if call.stopped {
        run.insert("stopped".into(), json!(true));
    }
    // Where the answer was worked out: on this phone, or over the network.
    run.insert("device".into(), json!(if call.on_phone { "phone" } else { "remote" }));
    if let Some(k) = &call.kind {
        run.insert("kind".into(), json!(k));
    }
    // As JoyCreate's joy-receipts: the weights that answered, when they are on
    // this phone, as `model.sha256` and how they were checked as `run.weights`.
    // Without them the receipt is exactly what it was (the CID vector holds).
    let mut model = Map::new();
    model.insert("id".into(), json!(call.model));
    if let Some(w) = &call.weights {
        model.insert("sha256".into(), json!(w.sha256));
        run.insert("weights".into(), json!(w.status));
    }
    json!({
        "v": 1,
        "type": "inference-receipt",
        "issuer": issuer,
        "payer": payer,
        "model": Value::Object(model),
        // Create's task receipts put the answer's fingerprint here too.
        "data": { "hash": output },
        "prompt": { "hash": hex::encode(call.prompt) },
        "output": { "hash": output },
        "payment": { "chain": "eip155:137", "currency": "USDC" },
        "ts": ts_ms,
        "run": Value::Object(run),
    })
}

/// Signs `receipt` (adds `sig`) and gives it with its CID.
pub fn sign(key: &Key, mut receipt: Value) -> Result<Kept> {
    if let Some(m) = receipt.as_object_mut() {
        m.remove("sig");
    }
    let unsigned = cid_of(&receipt)?;
    let value = key.sign(&format!("{SIGNED_TEXT}{unsigned}"))?;
    receipt["sig"] = json!({ "alg": "eip191", "value": value });
    Ok(Kept { cid: cid_of(&receipt)?, receipt })
}

/// What checking a receipt found.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Check {
    /// The receipt is exactly the one its CID names.
    pub cid_matches: bool,
    /// The address that signed it, when it carries a signature that checks out.
    pub signed_by: Option<String>,
    /// That address is the receipt's issuer.
    pub issuer_signed: bool,
}

/// Checks a receipt against its CID and its own signature.
pub fn check(cid: &str, receipt: &Value) -> Result<Check> {
    let cid_matches = cid_of(receipt)? == cid;
    let mut signed_by = None;
    if receipt["sig"]["alg"] == "eip191" {
        if let Some(sig) = receipt["sig"]["value"].as_str() {
            let mut unsigned = receipt.clone();
            if let Some(m) = unsigned.as_object_mut() {
                m.remove("sig");
            }
            signed_by = joy_witness::receipt::recover(&format!("{SIGNED_TEXT}{}", cid_of(&unsigned)?), sig).ok();
        }
    }
    let issuer_signed = signed_by.as_deref().is_some_and(|a| receipt["issuer"].as_str().is_some_and(|i| i.eq_ignore_ascii_case(a)));
    Ok(Check { cid_matches, signed_by, issuer_signed })
}

fn folder(data_dir: &Path) -> PathBuf {
    data_dir.join(DIR)
}

/// The month file a receipt made at `ts_ms` goes in.
fn month_file(ts_ms: u64) -> String {
    // Civil date from days since 1970 (Howard Hinnant's algorithm).
    let days = (ts_ms / 86_400_000) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}.jsonl")
}

static WRITING: Mutex<()> = Mutex::new(());

/// Keeps a receipt: one line at the end of this month's file.
pub fn keep(data_dir: &Path, kept: &Kept) -> Result<()> {
    let dir = folder(data_dir);
    std::fs::create_dir_all(&dir)?;
    let ts = kept.receipt["ts"].as_u64().unwrap_or(0);
    let line = serde_json::to_string(kept)? + "\n";
    let _held = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(month_file(ts)))?;
    f.write_all(line.as_bytes())?;
    Ok(())
}

/// The month files, oldest first.
pub(crate) fn files(data_dir: &Path) -> Vec<String> {
    let mut out: Vec<String> = std::fs::read_dir(folder(data_dir))
        .map(|r| r.filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| n.ends_with(".jsonl") && n.starts_with(|c: char| c.is_ascii_digit())).collect())
        .unwrap_or_default();
    out.sort();
    out
}

/// Every line of one month file, in order; a damaged line is `None`, so
/// line numbers stay as written.
pub(crate) fn lines(data_dir: &Path, file: &str) -> Vec<Option<Kept>> {
    std::fs::read_to_string(folder(data_dir).join(file)).unwrap_or_default().lines().map(|l| serde_json::from_str(l).ok()).collect()
}

/// How many lines a month file has, without reading them as JSON.
pub(crate) fn line_count(data_dir: &Path, file: &str) -> usize {
    std::fs::read(folder(data_dir).join(file)).map(|b| b.iter().filter(|&&c| c == b'\n').count()).unwrap_or(0)
}

/// The newest receipts, newest first.
pub fn recent(data_dir: &Path, limit: usize) -> Vec<Kept> {
    let mut out = vec![];
    for f in files(data_dir).iter().rev() {
        for k in lines(data_dir, f).into_iter().rev().flatten() {
            if out.len() >= limit {
                return out;
            }
            out.push(k);
        }
    }
    out
}

/// A kept receipt by its CID.
pub fn find(data_dir: &Path, cid: &str) -> Option<Kept> {
    files(data_dir).iter().rev().find_map(|f| lines(data_dir, f).into_iter().flatten().find(|k| k.cid == cid))
}

/// How many receipts are kept, how many are stamped, how many of those
/// are already in a Bitcoin block.
pub fn counts(data_dir: &Path) -> (u64, u64, u64) {
    let total: u64 = files(data_dir).iter().map(|f| line_count(data_dir, f) as u64).sum();
    let (stamped, bitcoin) = witness::counts(data_dir);
    (total, stamped, bitcoin)
}

struct Issuer {
    dir: PathBuf,
    key: Key,
}

static ISSUER: OnceLock<Issuer> = OnceLock::new();
static PAYER: RwLock<Option<String>> = RwLock::new(None);

/// Who receipts say the calls were for. Default: this phone's own address.
pub fn set_payer(payer: &str) {
    *PAYER.write().unwrap_or_else(|e| e.into_inner()) = Some(payer.to_string());
}

fn payer(issuer: &str) -> String {
    PAYER.read().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_else(|| issuer.to_string())
}

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Makes, signs and keeps the receipt for one call.
pub fn record(data_dir: &Path, key: &Key, call: &Call) -> Result<Kept> {
    let kept = sign(key, build(call, &key.address, &payer(&key.address), now_ms()))?;
    keep(data_dir, &kept)?;
    Ok(kept)
}

/// Starts keeping a receipt for every AI call, in `data_dir`. Once at
/// start; later calls do nothing. `PINEOS_RECEIPTS=off` turns it off.
pub fn install(data_dir: &Path) -> Result<()> {
    if ISSUER.get().is_some() {
        return Ok(());
    }
    if std::env::var("PINEOS_RECEIPTS").is_ok_and(|v| v.trim() == "off") {
        bail!("receipts are turned off (PINEOS_RECEIPTS=off)");
    }
    let key = Key::load_or_make(data_dir)?;
    let _ = ISSUER.set(Issuer { dir: data_dir.to_path_buf(), key });
    Ok(())
}

/// Keeps the receipt for a call, when receipts are installed, and stamps
/// what is waiting when an hour has passed (in the background). Never
/// fails the call it is for.
pub fn issue(call: &Call) -> Option<Kept> {
    let i = ISSUER.get()?;
    match record(&i.dir, &i.key, call) {
        Ok(k) => {
            witness::tick_soon(&i.dir);
            Some(k)
        }
        Err(e) => {
            eprintln!("pine-receipts: couldn't keep a receipt: {e:#}");
            None
        }
    }
}

/// Where receipts are kept, once [`install`] ran.
pub fn data_dir() -> Option<PathBuf> {
    ISSUER.get().map(|i| i.dir.clone())
}

/// This phone's receipt address, once [`install`] ran.
pub fn issuer() -> Option<String> {
    ISSUER.get().map(|i| i.key.address.clone())
}

/// The bus service `receipts` (what Settings and the native apps use):
///
/// * `status` → `{on, issuer, kept, stamped, bitcoin, folder}`
/// * `list {limit}` → the newest receipts, `[{cid, receipt}]`
/// * `get {cid}` → `{cid, receipt, check, ots, bitcoin}` (`ots` is the
///   receipt's own OpenTimestamps proof, base64, once it is stamped)
/// * `record {provider, model, requested, prompt_sha256, output_sha256, ms,
///   in, out, on_phone, kind, weights_sha256, weights}` → `{cid}`: a call the native app made itself
///   (Joy's voice, the phone's own AI when it answers outside Rust).
pub fn handle(method: &str, a: &Value) -> Result<Value, String> {
    let dir = data_dir();
    match method {
        "status" => {
            let Some(dir) = dir else { return Ok(json!({ "on": false })) };
            let (kept, stamped, bitcoin) = counts(&dir);
            Ok(json!({ "on": true, "issuer": issuer(), "kept": kept, "stamped": stamped, "bitcoin": bitcoin, "folder": folder(&dir) }))
        }
        "list" => {
            let Some(dir) = dir else { return Ok(json!([])) };
            Ok(serde_json::to_value(recent(&dir, a["limit"].as_u64().unwrap_or(20).min(500) as usize)).unwrap_or_default())
        }
        "get" => {
            let dir = dir.ok_or("Receipts are off on this phone.")?;
            let cid = a["cid"].as_str().ok_or("missing 'cid'")?;
            let k = find(&dir, cid).ok_or("No receipt with that CID on this phone.")?;
            let c = check(&k.cid, &k.receipt).map_err(|e| e.to_string())?;
            let proof = proof_for(&dir, cid);
            use base64::Engine as _;
            let ots = proof.as_ref().map(|p| base64::engine::general_purpose::STANDARD.encode(p.to_bytes()));
            let bitcoin = proof.and_then(|p| match p.status() { joy_witness::Notary::Bitcoin { height } => Some(height), _ => None });
            Ok(json!({ "cid": k.cid, "receipt": k.receipt, "check": c, "ots": ots, "bitcoin": bitcoin }))
        }
        "record" => {
            let h = |k: &str| -> Result<[u8; 32], String> {
                let s = a[k].as_str().ok_or_else(|| format!("missing '{k}'"))?;
                hex::decode(s).ok().and_then(|b| b.try_into().ok()).ok_or_else(|| format!("'{k}' isn't a SHA-256 in hex"))
            };
            let s = |k: &str| a[k].as_str().unwrap_or("").to_string();
            let model = s("model");
            let call = Call {
                requested: if a["requested"].is_string() { s("requested") } else { model.clone() },
                model,
                provider: s("provider"),
                on_phone: a["on_phone"] == true,
                kind: a["kind"].as_str().filter(|k| !k.is_empty()).map(String::from),
                prompt: h("prompt_sha256")?,
                output: h("output_sha256")?,
                input_tokens: a["in"].as_u64().unwrap_or(0),
                output_tokens: a["out"].as_u64().unwrap_or(0),
                ms: a["ms"].as_u64().unwrap_or(0),
                stopped: a["stopped"] == true,
                // Only a hash the phone checked itself (bus `models.check`) belongs here.
                weights: a["weights_sha256"].as_str().and_then(weights::clean).map(|sha256| Weights {
                    sha256,
                    status: if a["weights"] == "first-seen" { "first-seen" } else { "checked" },
                }),
            };
            if call.provider.is_empty() || call.model.is_empty() {
                return Err("missing 'provider' or 'model'".into());
            }
            let k = issue(&call).ok_or("Receipts are off on this phone.")?;
            Ok(json!({ "cid": k.cid }))
        }
        m => Err(format!("unknown receipts method '{m}'")),
    }
}

#[cfg(test)]
mod tests;
