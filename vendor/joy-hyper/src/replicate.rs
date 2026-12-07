//! One replication round with a paired PC over any two-way stream.
//!
//! 1. Both sides send a hello line (JSON): their shared topics and every
//!    writer core they know for each. Each side then follows the other's
//!    topics and learns its writers.
//! 2. The stream switches to the Hypercore wire protocol
//!    (`hypercore-protocol`: Noise XX handshake, then one channel per core).
//!    Whoever is behind on a core asks for the upgrade and the missing
//!    blocks; every block is checked against the core's signature before it
//!    is stored.
//! 3. The round ends once nothing has moved for a moment.

use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use futures::StreamExt;
use hypercore_handshake::state_machine::{hc_specific::generate_keypair, SecStream};
use hypercore_handshake::Cipher;
use hypercore_protocol::schema::{Data, Range, Request, Synchronize};
use hypercore_schema::{RequestBlock, RequestUpgrade};
use hypercore_protocol::{discovery_key, Channel, Event, Message, Protocol};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio_util::compat::TokioAsyncReadCompatExt;
use uint24le_framing::Uint24LELengthPrefixedFraming;

use crate::{Hyper, Kind};

/// Quiet time that ends a round.
const IDLE: Duration = Duration::from_millis(1500);
/// Longest a round may take.
/// Longest a round may take (big drives finish over later rounds).
const MAX_ROUND: Duration = Duration::from_secs(30 * 60);
/// Nothing at all from the other side for this long ends a round even
/// when a channel never finished (a big transfer keeps it busy, so this
/// only ends a stuck round, which would otherwise hold up every later one).
const STALL: Duration = Duration::from_secs(20);
/// Blocks asked for at once.
const BATCH: u64 = 64;
const MAX_HELLO: usize = 1 << 20;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HelloWriter {
    pub key: String,
    /// The sender's own core.
    #[serde(default)]
    pub own: bool,
    /// The name of the PC that writes it, when the sender knows it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pc: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HelloTopic {
    pub scope: String,
    pub subject: String,
    pub kind: Kind,
    pub dk: String,
    pub writers: Vec<HelloWriter>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Hello {
    v: u32,
    app: String,
    device: String,
    name: String,
    topics: Vec<HelloTopic>,
}

/// What a round did.
#[derive(Debug, Clone, Default)]
pub struct Round {
    pub channels: usize,
    pub received: u64,
}

struct Progress {
    last: AtomicI64,
    received: AtomicU64,
    open: AtomicUsize,
    done: AtomicUsize,
    start: Instant,
    /// The last channel that failed, if any.
    error: std::sync::Mutex<Option<String>>,
}

impl Progress {
    fn touch(&self) {
        self.last.store(self.start.elapsed().as_millis() as i64, Ordering::Relaxed);
    }
    fn idle(&self) -> Duration {
        Duration::from_millis((self.start.elapsed().as_millis() as i64 - self.last.load(Ordering::Relaxed)).max(0) as u64)
    }
}

/// Who is on the other end of a round.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    /// One of the owner's paired PCs: every shared topic, and its topics
    /// and writers are followed.
    Paired,
    /// Anyone else (a stranger found on the public network, or a group
    /// member's PC): only public topics, only the one the initiator names,
    /// and only writers this PC trusts for it.
    Public {
        /// The topic's discovery key (hex); the initiator must name one.
        topic: Option<String>,
    },
}

/// Runs one round with a paired PC. `initiator` is the side that opened the connection.
pub async fn round<S>(hyper: &Hyper, stream: S, initiator: bool, my_name: &str) -> Result<Round>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    round_with(hyper, stream, initiator, my_name, Mode::Paired).await
}

/// Syncs one public topic with anyone over any two-way stream (for
/// example a joy-p2p stream to a group member's PC). The side that opened
/// the stream passes the topic; the other passes `None` and answers for
/// whichever public topic is asked for. Only writers this PC trusts for
/// the topic are taken in (see [`Hyper::follow`] and [`Hyper::trust_writer`]).
pub async fn sync_public<S>(hyper: &Hyper, stream: S, topic: Option<(&str, &str)>) -> Result<Round>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let initiator = topic.is_some();
    let topic = topic.map(|(scope, subject)| crate::topic_key_hex(scope, subject));
    round_with(hyper, stream, initiator, "", Mode::Public { topic }).await
}

async fn read_hello<R: tokio::io::AsyncBufRead + Unpin>(stream: &mut R) -> Result<Hello> {
    let mut theirs = Vec::new();
    let n = tokio::time::timeout(Duration::from_secs(20), stream.take(MAX_HELLO as u64).read_until(b'\n', &mut theirs))
        .await
        .context("the other PC didn't say hello")??;
    if n == 0 || theirs.last() != Some(&b'\n') {
        bail!("the other PC closed the link");
    }
    let theirs: Hello = serde_json::from_slice(&theirs).context("bad hello from the other PC")?;
    if theirs.v != 1 {
        bail!("the other PC runs another Hypercore version");
    }
    Ok(theirs)
}

pub async fn round_with<S>(hyper: &Hyper, stream: S, initiator: bool, my_name: &str, mode: Mode) -> Result<Round>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    // The protocol wants a stream it can share between threads; a pipe
    // pumped from the link gives it one.
    let (near, mut far) = tokio::io::duplex(256 * 1024);
    let mut link = stream;
    tokio::spawn(async move {
        let _ = tokio::io::copy_bidirectional(&mut link, &mut far).await;
    });
    let mut stream = BufReader::new(near);
    // 1. Hello. With strangers the initiator speaks first and names its
    // topic, so the other side tells it nothing else.
    let public = matches!(mode, Mode::Public { .. });
    let mut theirs = None;
    let topics = match &mode {
        Mode::Paired => hello_topics(hyper, hyper.shared_topics(), true),
        Mode::Public { topic: Some(dk) } => hello_topics(hyper, hyper.public_topics().into_iter().filter(|t| &crate::topic_key_hex(&t.scope, &t.subject) == dk).collect(), false),
        Mode::Public { topic: None } if initiator => bail!("name the topic to sync"),
        Mode::Public { topic: None } => {
            let h = read_hello(&mut stream).await?;
            let asked: std::collections::HashSet<String> = h.topics.iter().map(|t| t.dk.clone()).collect();
            theirs = Some(h);
            hello_topics(hyper, hyper.public_topics().into_iter().filter(|t| asked.contains(&crate::topic_key_hex(&t.scope, &t.subject))).collect(), false)
        }
    };
    if public && topics.is_empty() {
        bail!("this PC doesn't have that public topic");
    }
    let names: std::collections::HashSet<String> = topics.iter().map(|t| t.dk.clone()).collect();
    let name = if public { String::new() } else { my_name.to_string() };
    let mine = Hello { v: 1, app: "joycreate-rust".into(), device: if public { String::new() } else { hyper.device_key().into() }, name, topics };
    let mut line = serde_json::to_vec(&mine)?;
    line.push(b'\n');
    stream.get_mut().write_all(&line).await?;
    stream.get_mut().flush().await?;
    let theirs = match theirs {
        Some(t) => t,
        None => read_hello(&mut stream).await?,
    };
    let cores_from: Vec<crate::TopicRec> = if public {
        hyper.learn_public(&theirs.topics)?;
        hyper.public_topics().into_iter().filter(|t| names.contains(&crate::topic_key_hex(&t.scope, &t.subject))).collect()
    } else {
        hyper.learn(&theirs.topics, &theirs.name)?;
        hyper.shared_topics()
    };

    // Every core of the topics in this round (for paired PCs, including
    // the topics just followed), by discovery key. A core is only offered
    // when the other PC asks for it by its discovery key, which it can
    // only know from the core's key.
    let mut cores: HashMap<[u8; 32], [u8; 32]> = HashMap::new();
    for t in cores_from {
        for w in std::iter::once(&t.own).chain(t.writers.iter()) {
            if let Some(k) = hex::decode(w).ok().and_then(|b| <[u8; 32]>::try_from(b).ok()) {
                cores.insert(discovery_key(&k), k);
            }
        }
    }

    // 2. The Hypercore protocol on the same stream.
    let framed = Uint24LELengthPrefixedFraming::new(stream.compat());
    let cipher = if initiator {
        Cipher::new(Some(Box::new(framed)), SecStream::new_initiator_xx(&[])?.into())
    } else {
        let kp = generate_keypair()?;
        Cipher::new(Some(Box::new(framed)), SecStream::new_responder_xx(&kp, &[])?.into())
    };
    let mut protocol = Protocol::new(Box::new(cipher));
    let progress = Arc::new(Progress { last: AtomicI64::new(0), received: AtomicU64::new(0), open: AtomicUsize::new(0), done: AtomicUsize::new(0), start: Instant::now(), error: Default::default() });
    let mut tasks = tokio::task::JoinSet::new();
    let mut handshake = false;
    loop {
        if progress.start.elapsed() > MAX_ROUND {
            break;
        }
        let all_done = progress.done.load(Ordering::Relaxed) >= progress.open.load(Ordering::Relaxed);
        if handshake && all_done && progress.idle() > IDLE {
            break;
        }
        if progress.idle() > STALL {
            if !handshake {
                bail!("the other PC stopped answering");
            }
            *progress.error.lock().unwrap() = Some("the other PC stopped answering mid-round".into());
            break;
        }
        let ev = match tokio::time::timeout(Duration::from_millis(200), protocol.next()).await {
            Err(_) => continue,
            Ok(None) => break,
            Ok(Some(Err(e))) => {
                if handshake {
                    break;
                }
                return Err(e).context("Hypercore handshake failed");
            }
            Ok(Some(Ok(ev))) => ev,
        };
        progress.touch();
        match ev {
            Event::Handshake(_) => {
                handshake = true;
                if initiator {
                    for k in cores.values() {
                        protocol.open(*k).await?;
                    }
                }
            }
            Event::DiscoveryKey(dk) => {
                if let Some(k) = cores.get(&dk) {
                    protocol.open(*k).await?;
                }
            }
            Event::Channel(ch) => {
                let key = hex::encode(ch.key());
                let core = match hyper.core(&key).await {
                    Ok(c) => c,
                    Err(e) => {
                        *progress.error.lock().unwrap() = Some(format!("{e:#}"));
                        continue;
                    }
                };
                progress.open.fetch_add(1, Ordering::Relaxed);
                let (p, h) = (progress.clone(), hyper.clone());
                tasks.spawn(async move {
                    let mut peer = Peer::default();
                    let _ = sync_core(core, ch, &mut peer, p.clone(), h).await;
                    // A channel that failed is finished too: the round must not
                    // wait on it until MAX_ROUND, holding up every later sync.
                    if !peer.done {
                        p.done.fetch_add(1, Ordering::Relaxed);
                    }
                });
            }
            _ => {}
        }
    }
    tasks.abort_all();
    let received = progress.received.load(Ordering::Relaxed);
    if received > 0 {
        hyper.bump();
    }
    if let Some(e) = progress.error.lock().unwrap().take() {
        if received == 0 {
            bail!("{e}");
        }
    }
    Ok(Round { channels: progress.open.load(Ordering::Relaxed), received })
}

fn hello_topics(hyper: &Hyper, topics: Vec<crate::TopicRec>, names: bool) -> Vec<HelloTopic> {
    topics
        .into_iter()
        .map(|t| {
            let mut writers = vec![HelloWriter { key: t.own.clone(), own: true, pc: None }];
            writers.extend(t.writers.iter().map(|w| HelloWriter { key: w.clone(), own: false, pc: if names { hyper.name_of(w) } else { None } }));
            HelloTopic { dk: crate::topic_key_hex(&t.scope, &t.subject), scope: t.scope, subject: t.subject, kind: t.kind, writers }
        })
        .collect()
}

#[derive(Default)]
struct Peer {
    synced: bool,
    remote_fork: u64,
    remote_length: u64,
    length_acked: u64,
    inflight: u64,
    next_id: u64,
    done: bool,
}

/// One core's channel: say what this PC has, answer requests, and fetch
/// what the other PC has that this one doesn't.
async fn sync_core(core: crate::Core, mut ch: Channel, peer: &mut Peer, progress: Arc<Progress>, hyper: Hyper) -> Result<()> {
    let info = core.lock().await.info();
    let sync = Message::Synchronize(Synchronize { fork: info.fork, length: info.length, remote_length: 0, can_upgrade: true, uploading: true, downloading: true });
    if info.contiguous_length > 0 {
        ch.send_batch(&[sync, Message::Range(Range { drop: false, start: 0, length: info.contiguous_length })]).await?;
    } else {
        ch.send(sync).await?;
    }
    let mark_done = |peer: &mut Peer, progress: &Progress| {
        if !peer.done {
            peer.done = true;
            progress.done.fetch_add(1, Ordering::Relaxed);
        }
    };
    while let Some(msg) = ch.next().await {
        progress.touch();
        let mut out = Vec::new();
        match msg {
            Message::Synchronize(m) => {
                let first = !peer.synced;
                let changed = m.length != peer.remote_length;
                let info = core.lock().await.info();
                peer.synced = true;
                peer.remote_fork = m.fork;
                peer.remote_length = m.length;
                peer.length_acked = if m.fork == info.fork { m.remote_length } else { 0 };
                if first {
                    out.push(Message::Synchronize(Synchronize { fork: info.fork, length: info.length, remote_length: peer.remote_length, can_upgrade: true, uploading: true, downloading: true }));
                }
                // The other PC has more of this core than this one: ask for the
                // newer part. (Asking only on its first or changed length
                // left a core this PC already had part of waiting forever,
                // because the length arrives before the other PC has heard
                // this PC's.)
                let _ = changed;
                if peer.remote_length > info.length && peer.inflight == 0 {
                    peer.next_id += 1;
                    peer.inflight += 1;
                    out.push(Message::Request(Request {
                        id: peer.next_id,
                        fork: info.fork,
                        hash: None,
                        block: None,
                        seek: None,
                        upgrade: Some(RequestUpgrade { start: info.length, length: peer.remote_length - info.length }),
                        manifest: false,
                        priority: 0,
                    }));
                } else if peer.inflight == 0 {
                    // Blocks this PC knows of but doesn't hold yet.
                    out.extend(request_missing(&core, peer).await?);
                }
                if peer.inflight == 0 && peer.remote_length <= info.contiguous_length {
                    mark_done(peer, &progress);
                }
            }
            Message::Request(m) => {
                let (info, proof) = {
                    let mut c = core.lock().await;
                    let proof = c.create_proof(m.block, m.hash, m.seek, m.upgrade).await?;
                    (c.info(), proof)
                };
                if let Some(p) = proof {
                    out.push(Message::Data(Data { request: m.id, fork: info.fork, hash: p.hash, block: p.block, seek: p.seek, upgrade: p.upgrade }));
                }
            }
            Message::Data(m) => {
                peer.inflight = peer.inflight.saturating_sub(1);
                let got_block = m.block.is_some();
                let upgrade = m.upgrade.as_ref().map(|u| u.length);
                let applied = core.lock().await.verify_and_apply_proof(&m.into_proof()).await?;
                if applied && got_block {
                    progress.received.fetch_add(1, Ordering::Relaxed);
                }
                let info = core.lock().await.info();
                if let Some(len) = upgrade {
                    out.push(Message::Synchronize(Synchronize { fork: info.fork, length: len, remote_length: peer.remote_length, can_upgrade: false, uploading: true, downloading: true }));
                }
                if peer.inflight == 0 {
                    out.extend(request_missing(&core, peer).await?);
                }
                if peer.inflight == 0 {
                    let _ = &hyper;
                    mark_done(peer, &progress);
                }
            }
            _ => {}
        }
        if !out.is_empty() {
            ch.send_batch(&out).await?;
        }
    }
    mark_done(peer, &progress);
    Ok(())
}

/// Asks for the next batch of blocks this PC lacks and the other PC has.
async fn request_missing(core: &crate::Core, peer: &mut Peer) -> Result<Vec<Message>> {
    let mut c = core.lock().await;
    let info = c.info();
    let upto = info.length.min(peer.remote_length);
    let mut out = Vec::new();
    let mut i = info.contiguous_length;
    while i < upto && (out.len() as u64) < BATCH {
        if !c.has(i) {
            let nodes = c.missing_nodes(i).await?;
            peer.next_id += 1;
            peer.inflight += 1;
            out.push(Message::Request(Request {
                id: peer.next_id,
                fork: info.fork,
                hash: None,
                block: Some(RequestBlock { index: i, nodes }),
                seek: None,
                upgrade: None,
                manifest: false,
                priority: 0,
            }));
        }
        i += 1;
    }
    Ok(out)
}
