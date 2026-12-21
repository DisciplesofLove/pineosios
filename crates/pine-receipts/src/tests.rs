use super::*;

fn call() -> Call {
    Call {
        requested: "joy-ai".into(),
        model: "claude-opus-5-5".into(),
        provider: "JoyCreate".into(),
        prompt: [1; 32],
        output: [2; 32],
        input_tokens: 10,
        output_tokens: 20,
        ms: 1234,
        ..Default::default()
    }
}

#[test]
fn the_cid_is_the_one_create_and_joycreate_give() {
    // The vector JoyCreate's joy-receipts checks: made with @ipld/dag-cbor 9 +
    // multiformats 13, as Create's ipld_receipt_service.ts does.
    let r = json!({"v":1,"type":"inference-receipt","issuer":"0xabc","payer":"workspace:ws-w-1","model":{"id":"claude-opus-5-5"},"data":{"hash":"aa"},"prompt":{"hash":"bb"},"output":{"hash":"aa"},"payment":{"chain":"eip155:137","currency":"USDC"},"ts":1766080000000u64,"run":{"provider":"Anthropic","ms":1234,"in":10,"out":20}});
    assert_eq!(cid_of(&r).unwrap(), "bafyreicx6mgk37j2fmwessq7sl3hagnloiua2fp362jthkeyqmrvb5fcli");
    let c = Cid::parse("bafyreicx6mgk37j2fmwessq7sl3hagnloiua2fp362jthkeyqmrvb5fcli").unwrap();
    assert_eq!(c.to_string_b32(), "bafyreicx6mgk37j2fmwessq7sl3hagnloiua2fp362jthkeyqmrvb5fcli");
}

#[test]
fn a_receipt_has_creates_fields_and_says_where_it_ran() {
    let r = build(&call(), "0xabc", "0xabc", 5);
    assert_eq!(r["v"], 1);
    assert_eq!(r["type"], "inference-receipt");
    assert_eq!(r["model"]["id"], "claude-opus-5-5");
    assert_eq!(r["prompt"]["hash"], hex::encode([1u8; 32]));
    assert_eq!(r["output"]["hash"], hex::encode([2u8; 32]));
    assert_eq!(r["data"]["hash"], r["output"]["hash"]);
    assert_eq!(r["payment"]["chain"], "eip155:137");
    assert_eq!(r["run"]["requested"], "joy-ai");
    assert_eq!(r["run"]["in"], 10);
    assert_eq!(r["run"]["device"], "remote");
    let mut c = call();
    c.on_phone = true;
    c.requested = c.model.clone();
    c.kind = Some("speech".into());
    let r = build(&c, "0xabc", "0xabc", 5);
    assert_eq!(r["run"]["device"], "phone");
    assert_eq!(r["run"]["kind"], "speech");
    assert!(r["run"].get("requested").is_none());
}

#[test]
fn signed_receipts_check_out_and_changed_ones_dont() {
    let dir = tempfile::tempdir().unwrap();
    let key = Key::load_or_make(dir.path()).unwrap();
    let again = Key::load_or_make(dir.path()).unwrap();
    assert_eq!(key.address, again.address, "the key is kept");
    let kept = sign(&key, build(&call(), &key.address, "p", 5)).unwrap();
    let c = check(&kept.cid, &kept.receipt).unwrap();
    assert!(c.cid_matches && c.issuer_signed, "{c:?}");
    assert_eq!(c.signed_by.as_deref(), Some(key.address.as_str()));

    let mut changed = kept.receipt.clone();
    changed["model"]["id"] = json!("gpt-cheap");
    let c = check(&kept.cid, &changed).unwrap();
    assert!(!c.cid_matches, "another CID");
    assert!(!c.issuer_signed, "the signature is for the real one");
}

#[test]
fn a_receipt_line_stays_small() {
    let dir = tempfile::tempdir().unwrap();
    let key = Key::load_or_make(dir.path()).unwrap();
    let kept = sign(&key, build(&call(), &key.address, &key.address, 1_766_080_000_000)).unwrap();
    let line = serde_json::to_string(&kept).unwrap();
    assert!(line.len() < 1024, "{} bytes", line.len());
}

#[test]
fn receipts_are_kept_by_month_and_found_again() {
    let dir = tempfile::tempdir().unwrap();
    let key = Key::load_or_make(dir.path()).unwrap();
    assert_eq!(month_file(0), "1970-01.jsonl");
    assert_eq!(month_file(1_766_080_000_000), "2025-12.jsonl");
    assert_eq!(month_file(1_767_225_600_000), "2026-01.jsonl");
    let a = sign(&key, build(&call(), &key.address, "p", 1_766_080_000_000)).unwrap();
    let b = sign(&key, build(&call(), &key.address, "p", 1_767_225_600_000)).unwrap();
    keep(dir.path(), &a).unwrap();
    keep(dir.path(), &b).unwrap();
    assert_eq!(files(dir.path()), vec!["2025-12.jsonl", "2026-01.jsonl"]);
    assert_eq!(recent(dir.path(), 10).iter().map(|k| k.cid.clone()).collect::<Vec<_>>(), vec![b.cid.clone(), a.cid.clone()]);
    assert_eq!(find(dir.path(), &a.cid), Some(a.clone()));
    assert_eq!(counts(dir.path()), (2, 0, 0));
    assert_eq!(Cid::of(DAG_CBOR, &block(&a.receipt).unwrap()).to_string_b32(), a.cid);
}

/// Calendars that answer with a bare pending attestation, and count asks.
struct Fake {
    posts: std::cell::Cell<usize>,
    gets: std::cell::Cell<usize>,
}

impl joy_witness::Http for Fake {
    fn post(&self, url: &str, _body: &[u8]) -> anyhow::Result<Option<Vec<u8>>> {
        self.posts.set(self.posts.get() + 1);
        let mut pending = vec![0x00u8, 0x83, 0xdf, 0xe3, 0x0d, 0x2e, 0xf9, 0x0c, 0x8e];
        let uri = url.as_bytes();
        pending.push((uri.len() + 1) as u8);
        pending.push(uri.len() as u8);
        pending.extend_from_slice(uri);
        Ok(Some(pending))
    }
    fn get(&self, _url: &str) -> anyhow::Result<Option<Vec<u8>>> {
        self.gets.set(self.gets.get() + 1);
        Ok(None)
    }
}

#[test]
fn one_stamp_covers_every_new_receipt_and_each_gets_its_own_proof() {
    let dir = tempfile::tempdir().unwrap();
    let key = Key::load_or_make(dir.path()).unwrap();
    let mut cids = vec![];
    for i in 0..5u64 {
        let k = sign(&key, build(&call(), &key.address, "p", 1_766_080_000_000 + i)).unwrap();
        keep(dir.path(), &k).unwrap();
        cids.push(k.cid);
    }
    let fake = Fake { posts: 0.into(), gets: 0.into() };
    assert_eq!(witness::stamp_new(dir.path(), &fake, 100).unwrap(), 5);
    // One 32-byte root per calendar, not one per receipt.
    assert_eq!(fake.posts.get(), joy_witness::ots::CALENDARS.len());
    assert_eq!(counts(dir.path()), (5, 5, 0));
    let p = proof_for(dir.path(), &cids[3]).expect("a proof for a stamped receipt");
    assert_eq!(p.digest(), digest_of(&cids[3]).unwrap(), "the proof starts from the receipt's own CID digest");
    assert!(proof_for(dir.path(), "bafynothere").is_none());

    // Nothing new: nothing sent. One more: only it goes in the next batch.
    assert_eq!(witness::stamp_new(dir.path(), &fake, 200).unwrap(), 0);
    let k = sign(&key, build(&call(), &key.address, "p", 1_766_080_000_100)).unwrap();
    keep(dir.path(), &k).unwrap();
    assert_eq!(witness::stamp_new(dir.path(), &fake, 300).unwrap(), 1);
    let b = witness::load(dir.path());
    assert_eq!((b[1].from, b[1].to), (5, 6));
    assert!(proof_for(dir.path(), &k.cid).is_some());

    // Calendars aren't asked about a stamp younger than two hours.
    witness::upgrade(dir.path(), &fake, 300 + 60).unwrap();
    assert_eq!(fake.gets.get(), 0);
    witness::upgrade(dir.path(), &fake, 300 + 3 * 3600).unwrap();
    assert!(fake.gets.get() > 0);
}

#[test]
fn the_bus_records_native_calls() {
    let dir = tempfile::tempdir().unwrap();
    install(dir.path()).unwrap();
    let dir = data_dir().unwrap();
    let before = counts(&dir).0;
    let out = handle("record", &json!({ "provider": "JoyCreate", "model": "joy-voice", "kind": "speech",
        "prompt_sha256": hex::encode(sha(b"hello")), "output_sha256": hex::encode(sha(b"mp3")), "ms": 900 })).unwrap();
    let cid = out["cid"].as_str().unwrap().to_string();
    assert_eq!(counts(&dir).0, before + 1);
    let got = handle("get", &json!({ "cid": cid })).unwrap();
    assert_eq!(got["check"]["issuer_signed"], true);
    assert_eq!(got["receipt"]["run"]["kind"], "speech");
    assert_eq!(got["receipt"]["payer"], got["receipt"]["issuer"]);
    assert!(handle("record", &json!({ "provider": "x", "model": "y", "prompt_sha256": "zz", "output_sha256": "00" })).is_err());
    let st = handle("status", &json!({})).unwrap();
    assert_eq!(st["on"], true);
    assert_eq!(handle("list", &json!({ "limit": 1 })).unwrap().as_array().unwrap().len(), 1);
}
