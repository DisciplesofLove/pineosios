//! Public topics, the phone's part: following a topic someone published by
//! its link (`joyhyper://<kind>/<scope>/<subject>/<writer key>`). The PC
//! version also runs the hyperdht network; a phone syncs these topics over
//! joy-p2p streams instead ([`crate::replicate::sync_public`]).

use anyhow::{bail, Context, Result};

use crate::{lock, now_ms, topic, Hyper, Kind, TopicInfo, TopicRec};

pub fn link(kind: Kind, scope: &str, subject: &str, writer: &str) -> String {
    format!("joyhyper://{}/{scope}/{subject}/{writer}", crate::kind_name(kind).replace("key-value", "kv"))
}

/// (kind, scope, subject, writer) from a link.
pub fn parse_link(text: &str) -> Result<(Kind, String, String, String)> {
    let rest = text.trim().strip_prefix("joyhyper://").context("A Hypercore link starts with joyhyper://")?;
    let parts: Vec<&str> = rest.trim_end_matches('/').split('/').collect();
    let [kind, scope, subject, writer] = parts[..] else { bail!("That Hypercore link is incomplete.") };
    let kind = match kind {
        "log" => Kind::Log,
        "kv" => Kind::Kv,
        "drive" => Kind::Drive,
        _ => bail!("That Hypercore link is for something this version doesn't know."),
    };
    topic::check(scope, subject)?;
    if writer.len() != 64 || hex::decode(writer).is_err() {
        bail!("That Hypercore link has a bad key.");
    }
    Ok((kind, scope.into(), subject.into(), writer.to_lowercase()))
}

/// Where a topic meets on a DHT (the same value the PC uses).
pub fn dht_topic(scope: &str, subject: &str) -> [u8; 32] {
    let mut h = <blake2::Blake2b512 as blake2::Digest>::new();
    blake2::Digest::update(&mut h, b"joycreate-rust/hyper/public/");
    blake2::Digest::update(&mut h, topic::topic_key(scope, subject));
    let mut out = [0u8; 32];
    out.copy_from_slice(&blake2::Digest::finalize(h)[..32]);
    out
}

impl Hyper {
    /// Follows someone's published topic by its link. `open` takes in every
    /// writer others name (a group where everyone may write), otherwise only
    /// the link's writer.
    pub async fn follow(&self, link_text: &str, open: bool) -> Result<TopicInfo> {
        let (kind, scope, subject, writer) = parse_link(link_text)?;
        {
            let mut reg = lock(&self.0.reg);
            let id = format!("{scope}:{subject}");
            let own = hex::encode(crate::signing_key(&self.0.primary, &topic::core_name(&scope, &subject)).verifying_key().to_bytes());
            let r = reg.topics.entry(id).or_insert_with(|| TopicRec { scope: scope.clone(), subject: subject.clone(), kind, own: own.clone(), writers: vec![], shared: true, opened: now_ms(), public: true, trusted: vec![], open });
            if r.kind != kind {
                bail!("{scope}:{subject} is already a {} topic here.", crate::kind_name(r.kind));
            }
            r.public = true;
            r.open |= open;
            if writer != r.own {
                if !r.trusted.contains(&writer) {
                    r.trusted.push(writer.clone());
                }
                if !r.writers.contains(&writer) {
                    r.writers.push(writer.clone());
                }
            }
            let r2 = reg.clone();
            drop(reg);
            self.save(&r2)?;
        }
        self.core(&writer).await?;
        self.topic(&scope, &subject).await
    }
}
