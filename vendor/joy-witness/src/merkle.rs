//! Many fingerprints, one stamp: a Merkle tree whose root goes to the
//! calendars, and for each leaf a standard `.ots` proof that runs from the
//! leaf up to the root and on into the root's own proof.
//!
//! A node is SHA-256(left ‖ right); an odd node at the end of a row moves up
//! unchanged. Each step of a leaf's path is written as OpenTimestamps
//! operations (append or prepend the sibling, then sha256), so `ots verify`
//! checks a single receipt with nothing else.

use crate::ots::{Op, Proof, Timestamp};
use anyhow::{bail, Result};
use sha2::{Digest, Sha256};

fn parent(l: &[u8; 32], r: &[u8; 32]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(l);
    h.update(r);
    h.finalize().into()
}

/// The root over `leaves`, in order (an error for none: nothing to stamp).
pub fn root(leaves: &[[u8; 32]]) -> Result<[u8; 32]> {
    if leaves.is_empty() {
        bail!("nothing to stamp");
    }
    let mut row = leaves.to_vec();
    while row.len() > 1 {
        row = row.chunks(2).map(|p| if p.len() == 2 { parent(&p[0], &p[1]) } else { p[0] }).collect();
    }
    Ok(row[0])
}

/// The steps from leaf `i` to the root: (sibling, sibling is on the right).
fn path(leaves: &[[u8; 32]], mut i: usize) -> Vec<([u8; 32], bool)> {
    let mut row = leaves.to_vec();
    let mut out = vec![];
    while row.len() > 1 {
        let sib = i ^ 1;
        if sib < row.len() {
            out.push((row[sib], sib > i));
        }
        row = row.chunks(2).map(|p| if p.len() == 2 { parent(&p[0], &p[1]) } else { p[0] }).collect();
        i /= 2;
    }
    out
}

/// A standard proof for leaf `i`, from the root's proof.
pub fn leaf_proof(leaves: &[[u8; 32]], i: usize, root_proof: &Proof) -> Result<Proof> {
    if i >= leaves.len() {
        bail!("no such leaf");
    }
    if root(leaves)? != root_proof.digest {
        bail!("that proof is for another batch");
    }
    let steps = path(leaves, i);
    // The message at each level, from the leaf up.
    let mut msgs = vec![leaves[i]];
    for (sib, right) in &steps {
        let cur = *msgs.last().unwrap();
        msgs.push(if *right { parent(&cur, sib) } else { parent(sib, &cur) });
    }
    let mut node = root_proof.tree.clone();
    for (k, (sib, right)) in steps.iter().enumerate().rev() {
        let below = msgs[k];
        let joined = if *right { [below.as_slice(), sib].concat() } else { [sib.as_slice(), below.as_slice()].concat() };
        let hashed = Timestamp { msg: joined.clone(), attestations: vec![], ops: vec![(Op::Sha256, node)] };
        let op = if *right { Op::Append(sib.to_vec()) } else { Op::Prepend(sib.to_vec()) };
        node = Timestamp { msg: below.to_vec(), attestations: vec![], ops: vec![(op, hashed)] };
    }
    Ok(Proof { digest: leaves[i], tree: node })
}
