//! Both witnesses, end to end: receipts signed by a host key, stamped in
//! one batch, each with its own standard proof, then checked from the
//! rating's evidence file alone.

use joy_witness::evidence::{self, with_witness};
use joy_witness::merkle;
use joy_witness::ots::{self, Http, Notary, Proof};
use joy_witness::receipt;
use serde_json::{json, Value};
use std::cell::RefCell;

/// A real answer from a.pool.opentimestamps.org to a /digest request.
const CALENDAR_ANSWER: &[u8] = include_bytes!("../testdata/calendar-response.ots-part");

fn bitcoin_answer(height: u64) -> Vec<u8> {
    let mut v = vec![0x08, 0x00, 0x05, 0x88, 0x96, 0x0d, 0x73, 0xd7, 0x19, 0x01];
    let mut h = vec![];
    let mut n = height;
    loop {
        let b = (n & 0x7f) as u8;
        n >>= 7;
        if n == 0 {
            h.push(b);
            break;
        }
        h.push(b | 0x80);
    }
    v.push(h.len() as u8);
    v.extend(h);
    v
}

#[derive(Default)]
struct Fake {
    confirmed: bool,
    asked: RefCell<Vec<String>>,
}

impl Http for Fake {
    fn post(&self, url: &str, _body: &[u8]) -> anyhow::Result<Option<Vec<u8>>> {
        self.asked.borrow_mut().push(url.into());
        Ok(Some(CALENDAR_ANSWER.to_vec()))
    }
    fn get(&self, url: &str) -> anyhow::Result<Option<Vec<u8>>> {
        self.asked.borrow_mut().push(url.into());
        Ok((self.confirmed && url.contains("/timestamp/")).then(|| bitcoin_answer(900_000)))
    }
}

/// The key whose address is 0x7e5f…5bdf (private key 1), as a sharing PC's key.
fn host_key() -> k256::ecdsa::SigningKey {
    let mut b = [0u8; 32];
    b[31] = 1;
    k256::ecdsa::SigningKey::from_slice(&b).unwrap()
}

fn sign(text: &str) -> String {
    use sha3::{Digest, Keccak256};
    let mut h = Keccak256::new();
    h.update(format!("\x19Ethereum Signed Message:\n{}", text.len()).as_bytes());
    h.update(text.as_bytes());
    let (sig, rec) = host_key().sign_prehash_recoverable(&h.finalize()).unwrap();
    let mut b = sig.to_bytes().to_vec();
    b.push(27 + rec.to_byte());
    format!("0x{}", hex::encode(b))
}

const SIGNER: &str = "0x7e5f4552091a69125d5dfcb7b8c2659029395bdf";

fn signed_receipt(at: u64, ok: bool) -> Value {
    let mut r = json!({
        "host": "12D3KooWHost", "renter": "0x00000000000000000000000000000000000000AA", "kind": "chat",
        "at": at, "ms": 1500, "ok": ok, "input": "aa".repeat(32), "output": "bb".repeat(32), "signer": SIGNER,
    });
    r["signature"] = json!(sign(&receipt::text(&r).unwrap()));
    r
}

#[test]
fn a_receipt_is_checked_against_its_own_signer() {
    let r = signed_receipt(1_800_000_000, true);
    assert!(receipt::text(&r).unwrap().contains("renter: 0x00000000000000000000000000000000000000aa"));
    assert!(receipt::signed(&r));
    let mut lied = r.clone();
    lied["ms"] = json!(10);
    assert!(!receipt::signed(&lied));
    let mut other = r.clone();
    other["signer"] = json!("0x00000000000000000000000000000000000000bb");
    assert!(!receipt::signed(&other));
    // The leaf doesn't care how the signature's hex is cased.
    let mut upper = r.clone();
    upper["signature"] = json!(r["signature"].as_str().unwrap().to_uppercase().replace("0X", "0x"));
    assert_eq!(receipt::leaf(&r).unwrap(), receipt::leaf(&upper).unwrap());
}

#[test]
fn proofs_read_and_write_the_standard_format_and_upgrade() {
    let fake = Fake::default();
    let mut p = ots::stamp(&fake, [7u8; 32]).unwrap();
    assert!(matches!(p.status(), Notary::Pending { ref calendars } if calendars.len() == 2), "{:?}", p.status());
    assert_eq!(Proof::from_bytes(&p.to_bytes()).unwrap(), p);
    assert!(Proof::from_bytes(b"nope").is_err());
    // The pure steps give the same proof as the client-driven one.
    let answers: Vec<_> = ots::stamp_asks().into_iter().map(|u| (u, Some(CALENDAR_ANSWER.to_vec()))).collect();
    assert_eq!(ots::stamp_from([7u8; 32], &answers).unwrap(), p);
    assert!(ots::stamp_from([7u8; 32], &[("x".into(), None)]).is_err());
    // Not in Bitcoin yet: nothing changes.
    assert!(!ots::upgrade(&fake, &mut p).unwrap());
    let asks = ots::upgrade_asks(&p);
    assert!(!asks.is_empty() && asks.iter().all(|u| u.starts_with("https://") && u.contains("/timestamp/")));
    let answers: Vec<_> = asks.iter().map(|u| (u.clone(), Some(bitcoin_answer(900_000)))).collect();
    assert!(ots::upgrade_with(&mut p, &answers).unwrap());
    assert_eq!(p.status(), Notary::Bitcoin { height: 900_000 });
    assert!(ots::upgrade_asks(&p).len() < asks.len());
    assert_eq!(ots::block_time_from(br#"{"merkle_root":"ab","timestamp":5}"#, "ab").unwrap(), Some(5));
    assert_eq!(ots::block_time_from(br#"{"merkle_root":"ab","timestamp":5}"#, "cd").unwrap(), None);
}

#[test]
fn one_stamp_gives_every_receipt_its_own_proof() {
    let fake = Fake { confirmed: true, ..Default::default() };
    for n in 1..=7usize {
        let leaves: Vec<[u8; 32]> = (0..n).map(|i| receipt::leaf(&signed_receipt(1_800_000_000 + i as u64, true)).unwrap()).collect();
        let root = merkle::root(&leaves).unwrap();
        let mut rp = ots::stamp(&fake, root).unwrap();
        ots::upgrade(&fake, &mut rp).unwrap();
        for i in 0..n {
            let lp = merkle::leaf_proof(&leaves, i, &rp).unwrap();
            // Reading the bytes back re-runs every step from the leaf, so the
            // Bitcoin claim only matches when the path really reaches the root.
            let again = Proof::from_bytes(&lp.to_bytes()).unwrap();
            assert_eq!(again.digest(), leaves[i]);
            assert_eq!(again.bitcoin_claims(), rp.bitcoin_claims(), "{n} leaves, leaf {i}");
            assert_eq!(again.status(), Notary::Bitcoin { height: 900_000 });
        }
        assert!(merkle::leaf_proof(&leaves, n, &rp).is_err());
    }
    assert!(merkle::root(&[]).is_err());
    let other = ots::stamp(&fake, [9u8; 32]).unwrap();
    assert!(merkle::leaf_proof(&[[1u8; 32], [2u8; 32]], 0, &other).is_err());
}

fn evidence_file(receipts: Vec<Value>, asked: u64, worked: u64, value: u64) -> Value {
    json!({
        "value": value.to_string(), "tag1": "joy.client", "tag2": "inference",
        "joyCompute": { "host": "12D3KooWHost", "signer": SIGNER, "asked": asked, "worked": worked, "typicalMs": 1500, "windowSecs": 2592000, "receipts": receipts },
    })
}

#[test]
fn a_rating_s_evidence_is_checked_from_the_file_alone() {
    let fake = Fake { confirmed: true, ..Default::default() };
    let rs: Vec<Value> = (0..4).map(|i| signed_receipt(1_800_000_000 + i, i != 3)).collect();
    let leaves: Vec<[u8; 32]> = rs.iter().map(|r| receipt::leaf(r).unwrap()).collect();
    let mut rp = ots::stamp(&fake, merkle::root(&leaves).unwrap()).unwrap();
    ots::upgrade(&fake, &mut rp).unwrap();
    // The newest receipt isn't stamped yet.
    let mut carried: Vec<Value> = rs.iter().enumerate().map(|(i, r)| with_witness(r, Some(&merkle::leaf_proof(&leaves, i, &rp).unwrap()))).collect();
    carried.push(with_witness(&signed_receipt(1_800_000_100, true), None));
    let c = evidence::check(&evidence_file(carried.clone(), 5, 4, 80)).unwrap();
    assert_eq!((c.receipts, c.signed, c.worked, c.witnessed, c.in_bitcoin), (5, 5, 4, 4, 4));
    assert!(c.counts_hold && c.problems.is_empty(), "{c:?}");
    assert_eq!(c.claims.len(), 1);
    assert_eq!(carried[0]["witness"]["bitcoin"], json!(900_000));
    assert!(c.say().starts_with("5 of 5 receipts signed by the PC, 4 witnessed on Bitcoin."));

    // Claiming more than the receipts show.
    let c = evidence::check(&evidence_file(carried.clone(), 5, 5, 100)).unwrap();
    assert!(!c.counts_hold && c.problems[0].contains("only 4 signed receipts"));
    // A value that doesn't match the counts.
    assert!(!evidence::check(&evidence_file(carried.clone(), 5, 4, 95)).unwrap().counts_hold);
    // A changed receipt fails both its signature and its proof.
    let mut bent = carried.clone();
    bent[0]["ms"] = json!(1);
    let c = evidence::check(&evidence_file(bent, 5, 4, 80)).unwrap();
    assert_eq!((c.signed, c.witnessed), (4, 3));
    // And the counts no longer hold: one fewer signed receipt says it worked.
    assert_eq!(c.problems.len(), 3);
    // A proof moved onto another receipt.
    let mut moved = carried.clone();
    moved[1]["witness"] = carried[0]["witness"].clone();
    assert!(evidence::check(&evidence_file(moved, 5, 4, 80)).unwrap().problems.iter().any(|p| p.contains("Receipt 2's Bitcoin proof")));
    assert!(evidence::check(&json!({})).is_err());
}
