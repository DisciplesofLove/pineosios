//! A rating's evidence, checked: what a reader of a rented PC's rating can
//! confirm with no trust in whoever sent it.
//!
//! The file is ERC-8004's client feedback file plus a `joyCompute` block
//! (`host`, `signer`, `asked`, `worked`, `typicalMs`, `windowSecs`,
//! `receipts`). Each receipt may carry a `witness`: its leaf, a standard
//! `.ots` proof for that leaf (base64), and the Bitcoin block it is in, if
//! the proof is complete yet. The rating's `feedbackHash` is the hash of
//! the whole canonical file, so none of this can change after it is sent.

use crate::ots::{Notary, Proof};
use crate::receipt;
use anyhow::{Context, Result};
use base64::Engine as _;
use serde::Serialize;
use serde_json::{json, Value};

fn b64() -> base64::engine::GeneralPurpose {
    base64::engine::general_purpose::STANDARD
}

/// A receipt as the rating carries it: the receipt, plus its Bitcoin
/// witness when it has been stamped.
pub fn with_witness(receipt: &Value, proof: Option<&Proof>) -> Value {
    let mut r = receipt.clone();
    if let Some(p) = proof {
        let bitcoin = match p.status() {
            Notary::Bitcoin { height } => json!(height),
            _ => Value::Null,
        };
        r["witness"] = json!({ "leaf": hex::encode(p.digest()), "ots": b64().encode(p.to_bytes()), "bitcoin": bitcoin });
    }
    r
}

/// A Bitcoin block a proof says it is in, for checking against the chain.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Claim {
    pub height: u64,
    /// As block explorers print it.
    pub merkle_root: String,
}

/// What a rating's evidence holds up to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    /// Receipts the file carries.
    pub receipts: usize,
    /// Of those, signed by their own signer, for this PC.
    pub signed: usize,
    /// Signed, and saying the job worked.
    pub worked: usize,
    /// Carrying a proof for their own fingerprint.
    pub witnessed: usize,
    /// Of those, already in a Bitcoin block.
    pub in_bitcoin: usize,
    /// The blocks those proofs name, once each.
    pub claims: Vec<Claim>,
    /// True when the counts and the value agree with the signed receipts.
    pub counts_hold: bool,
    /// Plain words for anything that doesn't hold.
    pub problems: Vec<String>,
}

impl Check {
    /// One line for people: "19 of 20 receipts signed by the PC, 20 on Bitcoin."
    pub fn say(&self) -> String {
        let mut s = format!("{} of {} receipts signed by the PC, {} witnessed on Bitcoin", self.signed, self.receipts, self.in_bitcoin);
        if self.witnessed > self.in_bitcoin {
            s.push_str(&format!(" ({} more waiting for a block)", self.witnessed - self.in_bitcoin));
        }
        s.push('.');
        if !self.problems.is_empty() {
            s.push_str(&format!(" {}", self.problems.join(" ")));
        }
        s
    }
}

/// Checks a rating's evidence file: each receipt's signature and witness,
/// and that the counts and the value don't claim more than the receipts.
pub fn check(file: &Value) -> Result<Check> {
    let jc = file.get("joyCompute").context("this rating has no Joy Compute evidence")?;
    let host = jc["host"].as_str().unwrap_or_default();
    let signer = jc["signer"].as_str().map(str::to_lowercase);
    let receipts = jc["receipts"].as_array().cloned().unwrap_or_default();
    let mut c = Check { receipts: receipts.len(), ..Default::default() };
    for (i, r) in receipts.iter().enumerate() {
        let n = i + 1;
        let own = r["host"].as_str() == Some(host) && signer.as_deref().is_none_or(|s| r["signer"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(s)));
        if !own {
            c.problems.push(format!("Receipt {n} is for another PC."));
        } else if !receipt::signed(r) {
            c.problems.push(format!("Receipt {n}'s signature doesn't check out."));
        } else {
            c.signed += 1;
            if r["ok"].as_bool() == Some(true) {
                c.worked += 1;
            }
        }
        let Some(w) = r.get("witness").filter(|w| !w.is_null()) else { continue };
        let proof = w["ots"].as_str().and_then(|s| b64().decode(s).ok()).and_then(|b| Proof::from_bytes(&b).ok());
        match (proof, receipt::leaf(r)) {
            (Some(p), Ok(leaf)) if p.digest() == leaf => {
                c.witnessed += 1;
                if matches!(p.status(), Notary::Bitcoin { .. }) {
                    c.in_bitcoin += 1;
                }
                for (height, merkle_root) in p.bitcoin_claims() {
                    let claim = Claim { height, merkle_root };
                    if !c.claims.contains(&claim) {
                        c.claims.push(claim);
                    }
                }
            }
            _ => c.problems.push(format!("Receipt {n}'s Bitcoin proof is for something else.")),
        }
    }
    let asked = jc["asked"].as_u64().unwrap_or(0);
    let worked = jc["worked"].as_u64().unwrap_or(0);
    let value: Option<u64> = file["value"].as_str().and_then(|v| v.parse().ok()).or_else(|| file["value"].as_u64());
    let fair = if asked == 0 { 0 } else { ((worked as f64 / asked as f64) * 100.0).round() as u64 };
    c.counts_hold = worked <= asked && worked <= c.worked as u64 && value.is_none_or(|v| v == fair);
    if worked > c.worked as u64 {
        c.problems.push(format!("It says {worked} jobs worked, but only {} signed receipts say so.", c.worked));
    } else if worked > asked {
        c.problems.push("It says more jobs worked than were sent.".into());
    } else if value.is_some_and(|v| v != fair) {
        c.problems.push(format!("Its value doesn't match {worked} of {asked} jobs."));
    }
    Ok(c)
}
