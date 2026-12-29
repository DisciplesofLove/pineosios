//! One chat address on all of a person's devices (phone, PCs).
//!
//! - **Linking.** A device that already has the address makes a one-time
//!   link ([`Devices::offer`]): `joylink-` + its p2p peer id, addresses and
//!   a random code. The new device opens it ([`Devices::join`]): it dials
//!   that peer over libp2p (Noise-encrypted, so only that peer answers),
//!   gives the code, and gets the chat keys and contacts back. It keeps its
//!   own p2p seed, so each device stays its own peer on the network.
//! - **Sync.** Each device writes every message it sends or receives to its
//!   own signed Hypercore log (topic `joy-chat-devices:<address>`, in
//!   `<data>/chat/devices`). Devices with the same address find each other
//!   on the DHT (they all announce the address's chat topic), prove they
//!   hold the same keys, and run a Hypercore replication round
//!   (`joy_hyper::replicate::round`). What came from the other devices is
//!   merged into this device's chat ([`joy_chat::Chat::merge`]).
//!
//! Wire: protocols [`LINK`] and [`SYNC`] over joy-p2p streams. On each, the
//! opener writes one JSON line and the other answers with one; on SYNC the
//! stream then carries the Hypercore round.

use anyhow::{anyhow, bail, Context, Result};
use base64::Engine as _;
use joy_chat::net::Node;
use joy_chat::{Chat, Conversation, Message};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

pub const LINK: &str = "/joycreate/chat-link/1";
pub const SYNC: &str = "/joycreate/chat-sync/1";
/// How long a link works.
pub const LINK_LIFE: u64 = 15 * 60;
const SCOPE: &str = "joy-chat-devices";
const MAX_LINE: u64 = 1 << 20;

fn now() -> u64 {
    joy_chat::now()
}

/// What a link carries.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Link {
    /// The offering device's libp2p peer id and addresses.
    pub p: String,
    #[serde(default)]
    pub a: Vec<String>,
    /// One-time code.
    pub c: String,
    /// The chat address it hands over.
    pub id: String,
}

impl Link {
    pub fn text(&self) -> String {
        format!("joylink-{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(serde_json::to_vec(self).unwrap_or_default()))
    }

    pub fn parse(text: &str) -> Option<Link> {
        let t = text.trim();
        let start = t.find("joylink-")?;
        let body: String = t[start + 8..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').collect();
        let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(body).ok()?;
        serde_json::from_slice(&bytes).ok()
    }
}

/// One entry in a device's log.
#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(tag = "t", rename_all = "lowercase")]
enum Entry {
    Msg { conv: Conversation, msg: Message },
    /// Someone's card (and nickname, block) as this device knows it.
    Contact { contact: joy_chat::Contact },
    /// An address one of this person's devices had before linking. Older
    /// devices skip entries they don't know.
    Former { id: String },
}

#[derive(Default, Serialize, Deserialize)]
struct Seen {
    /// Message id -> state already written to this device's log.
    #[serde(default)]
    logged: HashMap<String, String>,
    /// Contact cards already written: address -> hash of what was written.
    #[serde(default)]
    cards: HashMap<String, String>,
    /// Former addresses already written.
    #[serde(default)]
    former: Vec<String>,
    /// Other writers' entries already merged here: writer -> count.
    #[serde(default)]
    applied: HashMap<String, u64>,
}

/// How syncing has gone.
#[derive(Serialize, Clone, Debug, Default)]
pub struct Status {
    /// This person's other devices seen at the last look.
    pub devices: usize,
    /// When a round with another device last finished (seconds since 1970).
    pub last_sync: u64,
    pub error: String,
}

pub struct Devices {
    chat: Arc<Chat>,
    node: Arc<Node>,
    hyper: joy_hyper::Hyper,
    dir: PathBuf,
    name: String,
    offers: Mutex<Vec<(String, u64)>>,
    seen: Mutex<Seen>,
    status: Mutex<Status>,
    gate: tokio::sync::Mutex<()>,
    wake: tokio::sync::Notify,
    /// When to search the public network for this person's devices again.
    search: Mutex<joy_p2p::Search>,
    /// Things this device has told the others since it started.
    logged: std::sync::atomic::AtomicUsize,
    /// Rounds other devices started here.
    rounds_done: std::sync::atomic::AtomicUsize,
    _served: Vec<joy_p2p::Served>,
}

/// How one pass over this person's devices went.
#[derive(Default)]
struct Tally {
    /// Answered and proved they hold this address's keys.
    reached: HashSet<String>,
    /// Finished a round.
    good: HashSet<String>,
    rounds: usize,
    error: String,
}

/// The secret only devices with this address's keys can work out.
fn device_secret(chat: &Chat) -> Result<[u8; 32]> {
    let keys = chat.identity_json()?;
    let sign = keys["sign_secret"].as_str().ok_or_else(|| anyhow!("no chat keys"))?;
    Ok(Sha256::digest(format!("joycreate/chat-sync/1/{sign}").as_bytes()).into())
}

fn proof(secret: &[u8; 32], role: &str, a: &str, b: &str) -> String {
    let mut h = Sha256::new();
    h.update(secret);
    h.update(format!("/{role}/{a}/{b}").as_bytes());
    hex::encode(h.finalize())
}

fn nonce() -> String {
    hex::encode(rand::random::<[u8; 16]>())
}

async fn read_line<R: tokio::io::AsyncBufRead + Unpin>(r: &mut R) -> Result<Value> {
    use tokio::io::AsyncReadExt;
    let mut buf = Vec::new();
    let n = tokio::time::timeout(Duration::from_secs(20), r.take(MAX_LINE).read_until(b'\n', &mut buf)).await.context("the other device didn't answer")??;
    if n == 0 {
        bail!("the other device closed the link");
    }
    Ok(serde_json::from_slice(&buf)?)
}

async fn write_line<W: tokio::io::AsyncWrite + Unpin>(w: &mut W, v: &Value) -> Result<()> {
    let mut t = v.to_string();
    t.push('\n');
    w.write_all(t.as_bytes()).await?;
    w.flush().await?;
    Ok(())
}

impl Devices {
    /// Starts linking and syncing for this device. `data_dir` is the folder
    /// `Chat::open` was given; `name` is what other devices call this one.
    pub async fn start(chat: Arc<Chat>, node: Arc<Node>, data_dir: &Path, name: &str) -> Result<Arc<Devices>> {
        let dir = data_dir.join("chat").join("devices");
        std::fs::create_dir_all(&dir)?;
        let hyper = joy_hyper::Hyper::open(&dir)?;
        let seen: Seen = std::fs::read_to_string(dir.join("seen.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let link_l = TcpListener::bind(("127.0.0.1", 0)).await?;
        let sync_l = TcpListener::bind(("127.0.0.1", 0)).await?;
        let served = vec![node.p2p.serve_protocol(LINK, link_l.local_addr()?.port())?, node.p2p.serve_protocol(SYNC, sync_l.local_addr()?.port())?];
        let d = Arc::new(Devices {
            chat,
            node,
            hyper,
            dir,
            name: name.to_string(),
            offers: Mutex::new(Vec::new()),
            seen: Mutex::new(seen),
            status: Mutex::new(Status::default()),
            gate: tokio::sync::Mutex::new(()),
            wake: tokio::sync::Notify::new(),
            search: Default::default(),
            logged: Default::default(),
            rounds_done: Default::default(),
            _served: served,
        });
        let d1 = d.clone();
        tokio::spawn(async move {
            while let Ok((s, _)) = link_l.accept().await {
                let d = d1.clone();
                tokio::spawn(async move {
                    let _ = d.answer_link(s).await;
                });
            }
        });
        let d2 = d.clone();
        tokio::spawn(async move {
            while let Ok((s, _)) = sync_l.accept().await {
                let d = d2.clone();
                tokio::spawn(async move {
                    let r = d.answer_sync(s).await;
                    d.after_round(r);
                });
            }
        });
        Ok(d)
    }

    fn subject(&self) -> Result<String> {
        Ok(self.chat.identity()?.id())
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    fn save_seen(&self) {
        let s = self.seen.lock().unwrap();
        if let Ok(t) = serde_json::to_string(&*s) {
            let tmp = self.dir.join("seen.tmp");
            if std::fs::write(&tmp, t).is_ok() {
                let _ = std::fs::rename(&tmp, self.dir.join("seen.json"));
            }
        }
    }

    // ------------------------------------------------------------- linking

    /// A one-time link that hands this address to the person's new device.
    pub fn offer(&self) -> Result<String> {
        let code = nonce();
        let mut offers = self.offers.lock().unwrap();
        offers.retain(|(_, until)| *until > now());
        offers.push((code.clone(), now() + LINK_LIFE));
        Ok(Link { p: self.node.p2p.peer_id(), a: self.node.p2p.addresses(), c: code, id: self.subject()? }.text())
    }

    async fn answer_link(&self, s: TcpStream) -> Result<()> {
        let (r, mut w) = s.into_split();
        let mut r = BufReader::new(r);
        let ask = read_line(&mut r).await?;
        let code = ask["code"].as_str().unwrap_or("");
        let ok = {
            let mut offers = self.offers.lock().unwrap();
            let before = offers.len();
            offers.retain(|(c, until)| !(c == code && *until > now()));
            !code.is_empty() && offers.len() < before
        };
        if !ok {
            // Same answer for a wrong code and a used one.
            tokio::time::sleep(Duration::from_millis(500)).await;
            return write_line(&mut w, &json!({ "error": "That link has been used or is too old. Make a new one." })).await;
        }
        let contacts = self.chat.contacts();
        write_line(&mut w, &json!({ "keys": self.chat.identity_json()?, "contacts": contacts, "from": self.name })).await
    }

    /// Opens a link from this person's other device: this device takes on
    /// that address and its contacts. Returns the address.
    pub async fn join(&self, link: &str) -> Result<String> {
        let link = Link::parse(link).ok_or_else(|| anyhow!("That isn't a device link. It starts with joylink-."))?;
        if link.p == self.node.p2p.peer_id() {
            bail!("That link is from this device.");
        }
        // Same Wi-Fi first (what mDNS saw), then direct addresses, then relays.
        let mut addrs: Vec<String> = self.node.p2p.nearby().into_iter().filter(|(p, _)| *p == link.p).flat_map(|(_, a)| a).collect();
        addrs.extend(link.a.iter().filter(|a| !a.contains("p2p-circuit")).cloned());
        addrs.extend(link.a.iter().filter(|a| a.contains("p2p-circuit")).cloned());
        addrs.dedup();
        let port = self.node.p2p.port_for_protocol(&link.p, &addrs, LINK).await?;
        let mut last = anyhow!("Couldn't reach the other device.");
        for _ in 0..5 {
            match self.ask_link(port, &link.c).await {
                Ok(v) => {
                    if let Some(e) = v["error"].as_str() {
                        bail!("{e}");
                    }
                    let me = self.chat.adopt_identity(&v["keys"])?;
                    if me.id() != link.id {
                        bail!("The other device sent a different address than its link said.");
                    }
                    if let Ok(list) = serde_json::from_value::<Vec<joy_chat::Contact>>(v["contacts"].clone()) {
                        for c in list.iter().take(5000) {
                            if c.card.id != me.id() {
                                let _ = self.chat.save_card(&c.card, &c.peer, &c.addrs);
                                if !c.nickname.is_empty() {
                                    let _ = self.chat.set_nickname(&c.card.id, &c.nickname);
                                }
                                if c.blocked {
                                    let _ = self.chat.set_blocked(&c.card.id, true);
                                }
                            }
                        }
                    }
                    // The linking device is this address's other device: sync with it first.
                    self.remember(&link.p, &addrs);
                    self.node.announce();
                    self.wake.notify_one();
                    return Ok(me.id());
                }
                Err(e) => {
                    last = e;
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            }
        }
        Err(last)
    }

    async fn ask_link(&self, port: u16, code: &str) -> Result<Value> {
        let s = TcpStream::connect(("127.0.0.1", port)).await?;
        let (r, mut w) = s.into_split();
        write_line(&mut w, &json!({ "code": code })).await?;
        read_line(&mut BufReader::new(r)).await
    }

    // ---------------------------------------------------------------- sync

    /// Writes what this device sent or received since last time into its log.
    pub async fn record(&self) -> Result<usize> {
        let subject = self.subject()?;
        self.hyper.open_topic(SCOPE, &subject, joy_hyper::Kind::Log, true).await?;
        let mut todo = Vec::new();
        {
            let seen = self.seen.lock().unwrap();
            for (conv, msgs) in self.chat.snapshot() {
                for m in msgs {
                    if seen.logged.get(&m.id) != Some(&m.state) {
                        todo.push(Entry::Msg { conv: Conversation { unread: 0, last_text: String::new(), last_at: 0, ..conv.clone() }, msg: m });
                    }
                }
            }
        }
        let card_hash = |c: &joy_chat::Contact| hex::encode(Sha256::digest(serde_json::to_vec(&(&c.card, &c.nickname, c.blocked, &c.peer)).unwrap_or_default()));
        {
            let seen = self.seen.lock().unwrap();
            for c in self.chat.contacts() {
                if c.card.id != subject && seen.cards.get(&c.card.id) != Some(&card_hash(&c)) {
                    todo.push(Entry::Contact { contact: c });
                }
            }
        }
        {
            let seen = self.seen.lock().unwrap();
            for id in self.chat.former() {
                if !seen.former.contains(&id) {
                    todo.push(Entry::Former { id });
                }
            }
        }
        for e in &todo {
            self.hyper.append(SCOPE, &subject, serde_json::to_value(e)?).await?;
            self.logged.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let mut seen = self.seen.lock().unwrap();
            match e {
                Entry::Msg { msg, .. } => { seen.logged.insert(msg.id.clone(), msg.state.clone()); }
                Entry::Contact { contact } => { seen.cards.insert(contact.card.id.clone(), card_hash(contact)); }
                Entry::Former { id } => seen.former.push(id.clone()),
            }
        }
        if !todo.is_empty() {
            self.save_seen();
        }
        Ok(todo.len())
    }

    /// Merges what the other devices wrote into this device's chat.
    pub async fn apply(&self) -> Result<usize> {
        let subject = self.subject()?;
        let records = self.hyper.records(SCOPE, &subject, joy_hyper::MAX_READ).await?;
        let mut merged = 0;
        let mut counts: HashMap<String, u64> = HashMap::new();
        for r in records.iter().filter(|r| !r.own) {
            let done = self.seen.lock().unwrap().applied.get(&r.writer).copied().unwrap_or(0);
            if r.index < done {
                continue;
            }
            if let Ok(Entry::Contact { contact: c }) = serde_json::from_value::<Entry>(r.value.clone()) {
                // Cards prove themselves; a nickname or block set on the other device comes along.
                if c.card.id != subject && self.chat.save_card(&c.card, &c.peer, &c.addrs).is_ok() {
                    if !c.nickname.is_empty() { let _ = self.chat.set_nickname(&c.card.id, &c.nickname); }
                    let _ = self.chat.set_blocked(&c.card.id, c.blocked);
                    if let Some(now_c) = self.chat.contact(&c.card.id) {
                        let h = hex::encode(Sha256::digest(serde_json::to_vec(&(&now_c.card, &now_c.nickname, now_c.blocked, &now_c.peer)).unwrap_or_default()));
                        self.seen.lock().unwrap().cards.insert(c.card.id.clone(), h);
                    }
                }
            } else if let Ok(Entry::Former { id }) = serde_json::from_value::<Entry>(r.value.clone()) {
                if id != subject && self.chat.add_former(&id).unwrap_or(false) {
                    merged += 1;
                }
                let mut seen = self.seen.lock().unwrap();
                if !seen.former.contains(&id) {
                    seen.former.push(id);
                }
            } else if let Ok(Entry::Msg { conv, msg }) = serde_json::from_value::<Entry>(r.value.clone()) {
                if let Ok(true) = self.chat.merge(&conv, &msg) {
                    merged += 1;
                }
                // What came in is in this device's chat now; no need to log it back.
                let state = self.chat.messages(&conv.id).into_iter().find(|m| m.id == msg.id).map(|m| m.state);
                if let Some(st) = state {
                    self.seen.lock().unwrap().logged.entry(msg.id.clone()).or_insert(st);
                }
            }
            let c = counts.entry(r.writer.clone()).or_insert(done);
            *c = (*c).max(r.index + 1);
        }
        if !counts.is_empty() {
            self.seen.lock().unwrap().applied.extend(counts);
            self.save_seen();
        }
        Ok(merged)
    }

    /// Returns the stream still wrapped in its reader: the other device may
    /// already have sent the start of the round, and those bytes are in it.
    async fn auth_open(&self, s: TcpStream) -> Result<BufReader<TcpStream>> {
        let secret = device_secret(&self.chat)?;
        let mut r = BufReader::new(s);
        let a = nonce();
        write_line(r.get_mut(), &json!({ "v": 1, "id": self.subject()?, "n": a, "peer": self.node.p2p.peer_id(), "addrs": self.node.p2p.addresses() })).await?;
        let back = read_line(&mut r).await?;
        if let Some(e) = back["error"].as_str() {
            bail!("{e}");
        }
        let b = back["n"].as_str().unwrap_or("").to_string();
        if back["p"].as_str() != Some(&proof(&secret, "answer", &a, &b)) {
            bail!("That device doesn't hold this address's keys.");
        }
        write_line(r.get_mut(), &json!({ "p": proof(&secret, "open", &a, &b) })).await?;
        Ok(r)
    }

    async fn answer_sync(&self, s: TcpStream) -> Result<joy_hyper::replicate::Round> {
        let secret = device_secret(&self.chat)?;
        let mut r = BufReader::new(s);
        let hello = read_line(&mut r).await?;
        if hello["id"].as_str() != Some(self.subject()?.as_str()) {
            write_line(r.get_mut(), &json!({ "error": "Not this address." })).await?;
            bail!("a device for another address");
        }
        let a = hello["n"].as_str().unwrap_or("").to_string();
        let b = nonce();
        write_line(r.get_mut(), &json!({ "n": b, "p": proof(&secret, "answer", &a, &b) })).await?;
        let back = read_line(&mut r).await?;
        if back["p"].as_str() != Some(&proof(&secret, "open", &a, &b)) {
            bail!("That device doesn't hold this address's keys.");
        }
        // It holds this address's keys, so it is this person's other device: from
        // now on this side can start a round with it too, without searching for it.
        // (Older versions don't say who they are; those are found by searching.)
        if let Some(peer) = hello["peer"].as_str().filter(|p| *p != self.node.p2p.peer_id()) {
            let addrs: Vec<String> = hello["addrs"].as_array().into_iter().flatten().filter_map(|a| a.as_str().map(String::from)).collect();
            self.remember(peer, &addrs);
            self.node.p2p.keep_too(peer);
        }
        // The opening device sends the round's first line right after its
        // proof, so it may already be in `r`'s buffer: the round reads on from `r`.
        // Both devices can start a round with each other at the same moment,
        // each holding its own gate: the one answering gives way, and the
        // other side tries again shortly.
        let Ok(_g) = tokio::time::timeout(Duration::from_secs(3), self.gate.lock()).await else {
            bail!("busy with another round");
        };
        self.record().await?;
        let round = joy_hyper::replicate::round(&self.hyper, r, false, &self.name).await?;
        self.apply().await?;
        Ok(round)
    }

    fn after_round(&self, r: Result<joy_hyper::replicate::Round>) {
        self.rounds_done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut st = self.status.lock().unwrap();
        let mut news = false;
        match r {
            Ok(round) => {
                st.last_sync = now();
                st.error.clear();
                news = round.received > 0;
            }
            Err(e) => st.error = format!("{e:#}"),
        }
        drop(st);
        // Something new is passed on to this person's other devices. A round that
        // brought nothing must not start another: two devices would then set each
        // other off without end.
        if news {
            self.wake.notify_one();
        }
    }

    /// One round with each of this person's other devices that can be found.
    pub async fn sync_now(&self) -> Result<usize> {
        let id = self.subject()?;
        let me = self.node.p2p.peer_id();
        // Where they were last reached, and devices on the same Wi-Fi (a
        // stranger's fails the key check and is skipped).
        let mut peers: Vec<(String, Vec<String>)> = self.known().into_iter().filter(|(p, _)| *p != me).collect();
        let mut quiet: HashSet<String> = HashSet::new();
        for (p, addrs) in self.node.p2p.nearby() {
            match peers.iter_mut().find(|(x, _)| *x == p) {
                // Its address on this Wi-Fi may be newer than the one remembered.
                Some(known) => {
                    let mut all = addrs;
                    all.extend(known.1.drain(..).filter(|a| !all.contains(a)).collect::<Vec<_>>());
                    known.1 = all;
                }
                None if p != me => {
                    quiet.insert(p.clone());
                    peers.push((p, addrs));
                }
                None => {}
            }
        }
        let mut tally = Tally::default();
        self.rounds(peers, &quiet, &mut tally).await;
        // The public network is only searched when none of them could be reached,
        // and now and then for a device that is new: a search talks to dozens of computers.
        if self.search.lock().unwrap().due(!tally.reached.is_empty()) {
            let found = self.node.p2p.providers(&joy_chat::topic(&id), Duration::from_secs(8)).await;
            let more = found.into_iter().filter(|(p, _)| *p != me && !tally.reached.contains(p)).collect();
            self.rounds(more, &HashSet::new(), &mut tally).await;
            self.search.lock().unwrap().done(!tally.reached.is_empty());
        }
        // Their connection stays open, so what is written on one shows on the other at once.
        if !tally.reached.is_empty() {
            self.node.p2p.keep(&tally.reached.iter().cloned().collect::<Vec<_>>());
        }
        {
            // Only worth showing when no device could be reached at all.
            let mut st = self.status.lock().unwrap();
            st.devices = tally.good.len();
            st.error = if tally.good.is_empty() { tally.error } else { String::new() };
        }
        self.apply().await?;
        Ok(tally.rounds)
    }

    /// One round with each of these, counted in `tally`.
    async fn rounds(&self, peers: Vec<(String, Vec<String>)>, quiet: &HashSet<String>, tally: &mut Tally) {
        for (peer, addrs) in peers.into_iter().take(12) {
            let Ok(port) = self.node.p2p.port_for_protocol(&peer, &addrs, SYNC).await else { continue };
            let mut r = self.round_with(port, &peer, tally).await;
            if r.as_ref().is_err_and(|e| !e.to_string().contains("keys")) {
                // Most often the other device was starting a round with this
                // one at the same moment: wait a moment (not the same as it) and try once more.
                tokio::time::sleep(Duration::from_millis(500 + rand::random::<u64>() % 2500)).await;
                r = self.round_with(port, &peer, tally).await;
            }
            match &r {
                Ok(_) => {
                    tally.good.insert(peer.clone());
                    // Where it really answered first, then the other places it may be.
                    let mut at: Vec<String> = self.node.p2p.reached_at(&peer).into_iter().collect();
                    at.extend(addrs.iter().filter(|a| !at.contains(a)).cloned().collect::<Vec<_>>());
                    self.remember(&peer, &at);
                    tally.rounds += 1;
                    self.status.lock().unwrap().last_sync = now();
                }
                // A stranger's PC on the same DHT topic can't happen (the topic is the
                // address), but a device that lost the keys can: skip it quietly.
                Err(e) if !e.to_string().contains("keys") && !quiet.contains(&peer) => tally.error = format!("{e:#}"),
                Err(_) => {}
            }
        }
    }

    async fn round_with(&self, port: u16, peer: &str, tally: &mut Tally) -> Result<joy_hyper::replicate::Round> {
        let s = tokio::time::timeout(Duration::from_secs(20), TcpStream::connect(("127.0.0.1", port))).await??;
        let s = self.auth_open(s).await?;
        // It answered and holds this address's keys, however the round goes.
        tally.reached.insert(peer.to_string());
        let _g = self.gate.lock().await;
        self.record().await?;
        joy_hyper::replicate::round(&self.hyper, s, true, &self.name).await
    }

    fn known(&self) -> Vec<(String, Vec<String>)> {
        std::fs::read_to_string(self.dir.join("devices.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    fn remember(&self, peer: &str, addrs: &[String]) {
        let mut all = self.known();
        all.retain(|(p, _)| p != peer);
        all.insert(0, (peer.to_string(), addrs.iter().take(12).cloned().collect()));
        all.truncate(8);
        if let Ok(t) = serde_json::to_string(&all) {
            let _ = std::fs::write(self.dir.join("devices.json"), t);
        }
    }

    /// How many rounds other devices have started with this one.
    pub fn rounds_done(&self) -> usize {
        self.rounds_done.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Asks for a round soon (after sending or receiving something).
    pub fn nudge(&self) {
        self.wake.notify_one();
    }

    /// Keeps the devices in step for as long as the app runs: a round when
    /// something changed here, and at least every `every`.
    pub async fn run(self: Arc<Self>, every: Duration) {
        // While none can be reached: a minute, then less and less often, up to `every`.
        let mut alone = Duration::from_secs(60).min(every);
        loop {
            // Read before the round: something written while it runs is news for the next.
            let mut last = self.chat.changes();
            let _ = self.record().await;
            let logged = self.logged.load(std::sync::atomic::Ordering::Relaxed);
            let _ = self.sync_now().await;
            let _ = self.apply().await;
            let pause = if self.status().devices > 0 { alone = Duration::from_secs(60).min(every); every } else { let a = alone; alone = (alone * 2).min(every); a };
            let wait = tokio::time::sleep(pause);
            tokio::pin!(wait);
            loop {
                tokio::select! {
                    _ = &mut wait => break,
                    _ = self.wake.notified() => break,
                    _ = tokio::time::sleep(Duration::from_secs(3)) => {
                        // A device dropped off (a phone changed networks): reach it again now,
                        // so the next message doesn't have to wait. If that fails, `devices` is 0.
                        if self.status().devices > 0 && self.node.p2p.lost_one() { break }
                        let seen = self.chat.changes();
                        if seen != last {
                            last = seen;
                            // What came from another device needs no round back.
                            let _g = self.gate.lock().await;
                            let _ = self.record().await;
                            if self.logged.load(std::sync::atomic::Ordering::Relaxed) != logged { break }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn device(name: &str) -> (tempfile::TempDir, Arc<Chat>, Arc<Node>, Arc<Devices>) {
        let d = tempfile::tempdir().unwrap();
        let chat = Arc::new(Chat::open(d.path()).unwrap());
        chat.update_identity(|i| {
            i.set_name(name);
            Ok(())
        })
        .unwrap();
        let node = Node::start(chat.clone(), Some(joy_p2p::Options { bootstrap: false, kad_server: true })).await.unwrap();
        let dev = Devices::start(chat.clone(), node.clone(), d.path(), name).await.unwrap();
        (d, chat, node, dev)
    }

    #[test]
    fn links_read_back() {
        let l = Link { p: "12D3KooW".into(), a: vec!["/ip4/1.2.3.4/tcp/1".into()], c: "abc".into(), id: "jc00".into() };
        assert_eq!(Link::parse(&format!("Open this: {} thanks", l.text())), Some(l));
        assert_eq!(Link::parse("joyshare-xyz"), None);
    }

    /// A PC links a phone, then a message either one gets shows on both.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_phone_takes_the_pcs_address_and_chats_stay_the_same() {
        std::env::set_var("JOY_P2P_NO_MDNS", "1");
        let (_dp, pc, pc_node, pc_dev) = device("Terry").await;
        let (_dh, phone, phone_node, phone_dev) = device("phone").await;
        let (_df, friend, friend_node, _fdev) = device("Ann").await;
        let phone_old = phone.identity().unwrap().id();
        // Before linking, the PC wrote to the phone's own address; that waits.
        let old_chat = pc.start_direct(&phone_old).unwrap();
        pc.compose(&old_chat.id, "to the phone's old address").unwrap();
        // Everyone can find everyone through the PC's DHT node.
        let pc_addr = pc_node.p2p.loopback_addresses().into_iter().find(|a| a.contains("/tcp/")).unwrap();
        for n in [&phone_node, &friend_node] {
            n.p2p.add_dht_peer(&pc_node.p2p.peer_id(), &pc_addr).unwrap();
        }

        // A wrong code is refused; the real link hands over the address.
        let link = pc_dev.offer().unwrap();
        let mut bad = Link::parse(&link).unwrap();
        bad.c = "nope".into();
        assert!(phone_dev.join(&bad.text()).await.is_err());
        let id = phone_dev.join(&link).await.unwrap();
        assert_eq!(id, pc.identity().unwrap().id());
        assert_eq!(phone.identity().unwrap().name, "Terry");
        assert_ne!(phone_node.p2p.peer_id(), pc_node.p2p.peer_id(), "each device keeps its own network address");
        assert!(phone_dev.join(&link).await.is_err(), "a link works once");

        // Ann writes to Terry; whichever device she reaches, both end up with it.
        for n in [&pc_node, &phone_node] {
            n.announce();
        }
        let conv = friend.start_direct(&id).unwrap();
        friend.compose(&conv.id, "Hi Terry").unwrap();
        let mut sent = false;
        for _ in 0..20 {
            tokio::time::sleep(Duration::from_millis(500)).await;
            if friend_node.flush().await.0 == 1 {
                sent = true;
                break;
            }
        }
        assert!(sent, "Ann's message went to one of Terry's devices");
        for _ in 0..10 {
            let _ = phone_dev.sync_now().await;
            let _ = pc_dev.sync_now().await;
            if [&pc, &phone].iter().all(|c| c.messages(&conv.id).iter().any(|m| m.text == "Hi Terry")) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        for c in [&pc, &phone] {
            assert!(c.messages(&conv.id).iter().any(|m| m.text == "Hi Terry" && m.state == "in"), "both devices have Ann's message");
        }

        // Terry answers from the phone; the PC shows the answer as his.
        phone.compose(&conv.id, "Hi Ann, from my phone").unwrap();
        assert_eq!(phone_node.flush().await.0, 1);
        for _ in 0..10 {
            let _ = phone_dev.sync_now().await;
            if pc.messages(&conv.id).iter().any(|m| m.text == "Hi Ann, from my phone") {
                break;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        let on_pc: Vec<(String, String)> = pc.messages(&conv.id).into_iter().map(|m| (m.text, m.state)).collect();
        assert!(on_pc.contains(&("Hi Ann, from my phone".into(), "sent".into())), "{on_pc:?}");
        assert!(pc.outbox().is_empty(), "the PC doesn't send it again, nor wait for the phone's old address");
        assert_eq!(pc.former(), vec![phone_old.clone()], "the phone's old address came over by sync");
        assert_eq!(pc.messages(&old_chat.id)[0].state, "failed");
        assert!(pc.compose(&old_chat.id, "hello?").is_err());

        // A note to self written on the phone shows on the PC, and goes nowhere else.
        let note = phone.note_to_self().unwrap();
        phone.compose(&note.id, "Grocery list: milk, eggs").unwrap();
        for _ in 0..10 {
            let _ = phone_dev.sync_now().await;
            if pc.messages(&note.id).iter().any(|m| m.text == "Grocery list: milk, eggs") {
                break;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        assert!(pc.messages(&note.id).iter().any(|m| m.text == "Grocery list: milk, eggs" && m.state == "sent"), "the note came over");
        // The chat itself is written a moment after its message.
        for _ in 0..20 {
            if pc.conversation(&note.id).is_some() { break }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(pc.outbox().is_empty() && phone.outbox().is_empty());
        assert_eq!(pc.title(&pc.conversation(&note.id).unwrap()), "Note to self");

        // Both devices start a round with each other at the same moment: both get through.
        for _ in 0..3 {
            let (a, b) = tokio::join!(phone_dev.sync_now(), pc_dev.sync_now());
            assert!(a.unwrap() >= 1 && b.unwrap() >= 1, "both rounds went through");
            for d in [&phone_dev, &pc_dev] {
                let st = d.status();
                assert_eq!((st.devices, st.error.as_str()), (1, ""));
            }
        }
        assert_eq!(friend.messages(&conv.id).iter().filter(|m| m.text == "Hi Ann, from my phone").count(), 1);
    }

    /// Nothing to say: linked devices stay connected and quiet, and what is
    /// written on one is still on the other within seconds.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn idle_devices_are_quiet_and_still_quick() {
        std::env::set_var("JOY_P2P_NO_MDNS", "1");
        let (_dp, pc, pc_node, pc_dev) = device("Terry").await;
        let (_dh, phone, phone_node, phone_dev) = device("phone").await;
        let pc_addr = pc_node.p2p.loopback_addresses().into_iter().find(|a| a.contains("/tcp/")).unwrap();
        phone_node.p2p.add_dht_peer(&pc_node.p2p.peer_id(), &pc_addr).unwrap();
        phone_dev.join(&pc_dev.offer().unwrap()).await.unwrap();
        for d in [&pc_dev, &phone_dev] {
            tokio::spawn(d.clone().run(Duration::from_secs(240)));
        }
        // The first syncs carry the contacts and the old address over.
        tokio::time::sleep(Duration::from_secs(20)).await;
        let count = || (pc_dev.rounds_done(), phone_dev.rounds_done(), pc_node.p2p.searches() + phone_node.p2p.searches());
        let before = count();
        // Longer than an idle connection is kept: this one must stay open.
        tokio::time::sleep(Duration::from_secs(45)).await;
        let idle = count();
        assert!(idle.0 + idle.1 <= before.0 + before.1 + 2, "hardly a sync while nothing happens: {before:?} {idle:?}");
        assert_eq!(idle.2, before.2, "and no searches");
        assert!(phone_node.p2p.connections() >= 1 && pc_node.p2p.connections() >= 1, "still connected");

        for (from, to) in [(&pc, &phone), (&phone, &pc)] {
            let note = from.note_to_self().unwrap();
            let text = format!("written at {:?}", std::time::Instant::now());
            from.compose(&note.id, &text).unwrap();
            let t = std::time::Instant::now();
            while !to.messages(&note.id).iter().any(|m| m.text == text) {
                assert!(t.elapsed() < Duration::from_secs(12), "the note is on the other device soon");
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
        tokio::time::sleep(Duration::from_secs(10)).await;
        let after = count();
        assert!(after.0 + after.1 <= before.0 + before.1 + 8, "a note takes a few syncs, not an endless run: {before:?} {after:?}");
        assert_eq!(after.2, before.2, "and no searches");
    }
}
