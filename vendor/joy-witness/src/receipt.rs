//! The first witness: a Joy Compute receipt's own signature.
//!
//! A receipt is the host PC's EIP-191 signature over a fixed text (the same
//! in the Rust app, the Electron app and here). Its fingerprint, the leaf
//! that goes into a Bitcoin stamp, is SHA-256 of that text, a newline, and
//! the signature in lower case.

use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;
use sha2::{Digest, Sha256};

fn s<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str().with_context(|| format!("the receipt has no {k}"))
}

fn n(v: &Value, k: &str) -> Result<u64> {
    v[k].as_u64().with_context(|| format!("the receipt has no {k}"))
}

/// What the host signed, from a receipt as JSON (`host`, `renter`, `kind`,
/// `at`, `ms`, `ok`, `input`, `output`).
pub fn text(r: &Value) -> Result<String> {
    Ok(format!(
        "Joy Compute receipt\nhost: {}\nrenter: {}\nkind: {}\nat: {}\nms: {}\nok: {}\ninput: {}\noutput: {}",
        s(r, "host")?,
        s(r, "renter")?.to_lowercase(),
        s(r, "kind")?,
        n(r, "at")?,
        n(r, "ms")?,
        r["ok"].as_bool().context("the receipt has no ok")?,
        s(r, "input")?,
        s(r, "output")?,
    ))
}

/// The receipt's fingerprint, the leaf a Bitcoin stamp covers.
pub fn leaf(r: &Value) -> Result<[u8; 32]> {
    let mut h = Sha256::new();
    h.update(text(r)?.as_bytes());
    h.update(b"\n");
    h.update(s(r, "signature")?.trim().to_lowercase().as_bytes());
    Ok(h.finalize().into())
}

/// The address that made an Ethereum `personal_sign` signature, lower case.
pub fn recover(message: &str, signature_hex: &str) -> Result<String> {
    use sha3::{Digest as _, Keccak256};
    let sig = hex::decode(signature_hex.trim().trim_start_matches("0x")).map_err(|_| anyhow!("the signature isn't hex"))?;
    if sig.len() != 65 {
        bail!("the signature has the wrong length");
    }
    let mut h = Keccak256::new();
    h.update(format!("\x19Ethereum Signed Message:\n{}", message.len()).as_bytes());
    h.update(message.as_bytes());
    let hash = h.finalize();
    let v = if sig[64] >= 27 { sig[64] - 27 } else { sig[64] };
    let rec = k256::ecdsa::RecoveryId::try_from(v).map_err(|_| anyhow!("the signature is malformed"))?;
    let sig = k256::ecdsa::Signature::from_slice(&sig[..64]).map_err(|_| anyhow!("the signature is malformed"))?;
    let key = k256::ecdsa::VerifyingKey::recover_from_prehash(&hash, &sig, rec).map_err(|_| anyhow!("the signature doesn't check out"))?;
    let point = key.to_encoded_point(false);
    Ok(format!("0x{}", hex::encode(&Keccak256::digest(&point.as_bytes()[1..])[12..])))
}

/// True when the receipt's own signer signed it.
pub fn signed(r: &Value) -> bool {
    let (Ok(t), Ok(sig), Ok(signer)) = (text(r), s(r, "signature"), s(r, "signer")) else { return false };
    recover(&t, sig).is_ok_and(|a| a.eq_ignore_ascii_case(signer.trim()))
}
