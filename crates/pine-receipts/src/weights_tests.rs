use super::*;
use std::time::Duration;

fn write(path: &Path, bytes: &[u8]) {
    std::fs::write(path, bytes).unwrap();
}

fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

#[test]
fn hashes_files_and_reads_upstream_hashes() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("m.task");
    write(&p, b"LiteRT weights");
    assert_eq!(sha256_file(&p).unwrap(), sha(b"LiteRT weights"));
    let h = sha(b"x");
    // Hugging Face's X-Linked-Etag comes in quotes; JoyCreate's sources as sha256:…
    assert_eq!(clean(&format!("\"{h}\"")).as_deref(), Some(h.as_str()));
    assert_eq!(clean(&format!("sha256:{}", h.to_uppercase())).as_deref(), Some(h.as_str()));
    // A Git ETag (40 hex) or anything else is no hash at all.
    assert_eq!(clean("\"0123456789abcdef0123456789abcdef01234567\""), None);
    assert_eq!(clean(""), None);
}

#[test]
fn a_download_that_isnt_the_upstream_file_is_deleted() {
    let d = tempfile::tempdir().unwrap();
    let h = Hashes::open(d.path()).unwrap();
    let p = d.path().join("qwen.task");
    write(&p, b"real model");
    let e = h.pin(&p, Some(&format!("\"{}\"", sha(b"real model"))), "huggingface", Some("qwen2.5-0.5b-instruct-q8")).unwrap();
    assert_eq!((e.source.as_str(), e.models.clone()), ("huggingface", vec!["qwen2.5-0.5b-instruct-q8".to_string()]));
    assert_eq!(h.check(&p, Some("qwen2.5-0.5b-instruct-q8"), None).unwrap().status, "checked");

    let bad = d.path().join("bad.task");
    write(&bad, b"swapped");
    let err = h.pin(&bad, Some(&sha(b"real model")), "huggingface", None).unwrap_err();
    assert!(format!("{err:#}").contains("doesn't match"), "{err:#}");
    assert!(!bad.exists(), "deleted");
    assert_eq!(h.alerts(5).len(), 1);
}

#[test]
fn downloading_again_without_a_hash_must_give_the_same_bytes() {
    let d = tempfile::tempdir().unwrap();
    let h = Hashes::open(d.path()).unwrap();
    let p = d.path().join("qwen.task");
    write(&p, b"real model");
    h.pin(&p, Some(&sha(b"real model")), "huggingface", None).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    write(&p, b"something else");
    assert!(h.pin(&p, None, "huggingface", None).is_err());
    assert!(!p.exists(), "deleted");
}

#[test]
fn a_changed_file_is_refused_on_load_until_downloaded_again() {
    let d = tempfile::tempdir().unwrap();
    let h = Hashes::open(d.path()).unwrap();
    let p = d.path().join("m.task");
    write(&p, b"first weights");
    let w = h.check(&p, Some("m"), None).unwrap();
    assert_eq!((w.sha256.clone(), w.status), (sha(b"first weights"), "first-seen"));
    assert_eq!(h.check(&p, Some("m"), None).unwrap().sha256, w.sha256);

    std::thread::sleep(Duration::from_millis(20));
    write(&p, b"other weights");
    let err = h.check(&p, Some("m"), None).unwrap_err();
    assert!(format!("{err:#}").contains("won't use it"), "{err:#}");
    assert!(h.check(&p, Some("m"), None).is_err(), "stays refused");
    let a = &h.alerts(1)[0];
    assert_eq!((a.model.as_str(), a.want.clone(), a.got.clone()), ("m", sha(b"first weights"), sha(b"other weights")));

    // Removed in Settings and downloaded again: allowed.
    h.forget(&p).unwrap();
    write(&p, b"fresh download");
    h.pin(&p, Some(&sha(b"fresh download")), "huggingface", Some("m")).unwrap();
    assert_eq!(h.check(&p, Some("m"), None).unwrap().sha256, sha(b"fresh download"));
}

#[test]
fn a_file_changed_behind_the_apps_back_is_caught_after_a_restart() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("m.task");
    write(&p, b"good");
    Hashes::open(d.path()).unwrap().pin(&p, Some(&sha(b"good")), "huggingface", None).unwrap();
    std::thread::sleep(Duration::from_millis(20));
    write(&p, b"evil");
    // A new app start hashes in full the first time.
    assert!(Hashes::open(d.path()).unwrap().check(&p, None, None).is_err());
}

#[test]
fn the_list_is_signed_like_joycreates() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("m.task");
    write(&p, b"w");
    {
        let h = Hashes::open(d.path()).unwrap();
        h.check(&p, Some("m"), None).unwrap();
    }
    let h = Hashes::open(d.path()).unwrap();
    assert!(h.trusted());
    assert_eq!(h.entry(&p).unwrap().sha256, sha(b"w"));
    // JoyCreate's format: v, signer (the receipt key's address), entries, sig over
    // "Joy model hashes\n" + the entries' digest.
    let book: Value = serde_json::from_str(&std::fs::read_to_string(d.path().join(BOOK)).unwrap()).unwrap();
    let key = Key::load_or_make(d.path()).unwrap();
    assert_eq!(book["signer"], key.address.as_str());
    let entries: Vec<Entry> = serde_json::from_value(book["entries"].clone()).unwrap();
    let signer = joy_witness::receipt::recover(&format!("{SIGNED_TEXT}{}", entries_digest(&entries)), book["sig"].as_str().unwrap()).unwrap();
    assert!(signer.eq_ignore_ascii_case(&key.address));

    // Someone edits the list to vouch for other weights: the signature fails and an alert says so.
    let file = d.path().join(BOOK);
    let text = std::fs::read_to_string(&file).unwrap().replace(&sha(b"w"), &sha(b"evil"));
    std::fs::write(&file, text).unwrap();
    let h = Hashes::open(d.path()).unwrap();
    assert!(!h.trusted());
    assert!(h.alerts(5).iter().any(|a| a.what.contains("signature")));
}

#[test]
fn the_receipt_names_the_weights_that_answered() {
    let w = Weights { sha256: "c".repeat(64), status: "checked" };
    let call = crate::Call { model: "qwen2.5-0.5b-instruct-q8".into(), provider: "MediaPipe".into(), on_phone: true, weights: Some(w), ..Default::default() };
    let r = crate::build(&call, "0xabc", "0xabc", 1);
    assert_eq!(r["model"]["sha256"], "c".repeat(64));
    assert_eq!(r["run"]["weights"], "checked");
    // Without weights the receipt is exactly what it was.
    let plain = crate::build(&crate::Call { weights: None, ..call.clone() }, "0xabc", "0xabc", 1);
    assert!(plain["model"].get("sha256").is_none() && plain["run"].get("weights").is_none());
    assert_ne!(crate::cid_of(&r).unwrap(), crate::cid_of(&plain).unwrap());
}
