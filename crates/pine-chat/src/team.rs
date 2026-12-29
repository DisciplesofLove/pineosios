//! Team Channels on the phone: JoyCreate's shared spaces, peer to peer.
//!
//! A shared space is one open Hypercore log topic (scope `team-space`).
//! Every member writes channels, messages and "joined" into their own core
//! for the topic, and reading merges everyone's (the same records the PC
//! writes, see joycreate-rust `joy-team-ui/src/sync.rs`).
//!
//! The PC passes these cores over hyperdht, which needs Node. A phone
//! can't run that, so it syncs the same topic over joy-p2p streams
//! ([`PROTOCOL`]) with whoever is on it: the PC that made the invite (its
//! peer id rides in the invite), anyone found on the libp2p DHT for the
//! topic, and other phones. Nothing sits on a server.
//!
//! In Messages every channel of a joined space is one row,
//! `team:<topic>:<channel>`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use joy_hyper::{Hyper, Kind};
use pine_apps::messages::{Bubble, Person, Thread, ThreadRow};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

type R<T> = std::result::Result<T, String>;

pub const SCOPE: &str = "team-space";
/// A stream on this protocol is one public Hypercore round for one space.
pub const PROTOCOL: &str = "/joycreate/team-space/1";
const PREFIX: &str = "joyspace-";
const MAX_PEERS: usize = 6;

fn e(x: impl std::fmt::Display) -> String {
    format!("{x:#}")
}

/// What a space invite holds. `peer` and `addrs` (new) say where the
/// inviting PC is on the peer-to-peer network.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Invite {
    pub link: String,
    pub name: String,
    pub icon: String,
    pub from: String,
    pub peer: String,
    pub addrs: Vec<String>,
}

impl Invite {
    /// The first Team Channels invite in some text. A Joy Space visit code
    /// also starts with `joyspace-`; only an invite carries a topic link.
    pub fn find(text: &str) -> Option<Invite> {
        text.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_')).filter(|w| w.starts_with(PREFIX)).find_map(|w| Invite::parse(w).ok())
    }

    pub fn parse(code: &str) -> R<Invite> {
        let body = code.trim().strip_prefix(PREFIX).ok_or("That isn't a space invite (they start with joyspace-).")?;
        let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(body.trim()).map_err(|_| "That invite is cut off or mistyped.".to_string())?;
        let v: Value = serde_json::from_slice(&raw).map_err(|_| "That invite is cut off or mistyped.".to_string())?;
        let s = |k: &str, n: usize| v[k].as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(n).collect::<String>();
        let link = s("l", 400);
        let (kind, scope, _, _) = joy_hyper::public::parse_link(&link).map_err(|_| "That invite isn't for a Team Channels space.".to_string())?;
        if scope != SCOPE || kind != Kind::Log {
            return Err("That invite isn't for a Team Channels space.".into());
        }
        let addrs = v["a"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).take(12).collect();
        Ok(Invite { link, name: s("n", 40), icon: s("i", 4), from: s("f", 60), peer: s("p", 80), addrs })
    }

    pub fn to_code(&self) -> String {
        let mut v = json!({ "l": self.link, "n": self.name, "i": self.icon, "f": self.from });
        if !self.peer.is_empty() {
            v["p"] = json!(self.peer);
            v["a"] = json!(self.addrs);
        }
        format!("{PREFIX}{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(v.to_string()))
    }
}

/// A space this phone joined (kept in `<data>/team/spaces.json`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Space {
    topic: String,
    link: String,
    name: String,
    icon: String,
    from: String,
    /// Where members were last reached: peer id and addresses.
    #[serde(default)]
    peers: Vec<(String, Vec<String>)>,
    /// Per channel: the newest message time already read (ms).
    #[serde(default)]
    read: BTreeMap<String, i64>,
    /// When this phone last synced it with anyone (ms).
    #[serde(default)]
    synced: i64,
    /// People this phone blocked in this space (by the name they post under):
    /// their messages are not shown.
    #[serde(default)]
    blocked: Vec<String>,
}

#[derive(Debug, Clone)]
struct Msg {
    gid: String,
    channel: String,
    author: String,
    text: String,
    at: i64,
    mine: bool,
    system: bool,
}

#[derive(Debug, Clone, Default)]
struct Cache {
    channels: Vec<String>,
    msgs: Vec<Msg>,
    people: Vec<String>,
}

pub struct Team {
    dir: PathBuf,
    hyper: Hyper,
    spaces: Mutex<Vec<Space>>,
    cache: Mutex<BTreeMap<String, Cache>>,
    kick: tokio::sync::Notify,
    /// Per space: when to search the public network for its members again, and when it was last told this phone is in it.
    search: Mutex<BTreeMap<String, (joy_p2p::Search, joy_p2p::Announced)>>,
}

fn row_id(topic: &str, channel: &str) -> String {
    format!("team:{topic}:{channel}")
}

/// (topic, channel) from `team:<topic>:<channel>` or `<topic>:<channel>`.
pub fn split_id(id: &str) -> Option<(&str, &str)> {
    id.strip_prefix("team:").unwrap_or(id).split_once(':')
}

fn clean(s: &str, n: usize) -> String {
    s.chars().filter(|c| !c.is_control() || *c == '\n').take(n).collect::<String>().trim().to_string()
}

impl Team {
    pub fn open(data_dir: &Path) -> R<Team> {
        let dir = data_dir.join("team");
        std::fs::create_dir_all(&dir).map_err(e)?;
        let hyper = Hyper::open(&dir).map_err(e)?;
        let spaces = std::fs::read(dir.join("spaces.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Ok(Team { dir, hyper, spaces: Mutex::new(spaces), cache: Default::default(), kick: tokio::sync::Notify::new(), search: Default::default() })
    }

    fn save(&self) {
        let s = self.spaces.lock().unwrap().clone();
        let _ = std::fs::write(self.dir.join("spaces.json"), serde_json::to_vec_pretty(&s).unwrap_or_default());
    }

    pub fn any(&self) -> bool {
        !self.spaces.lock().unwrap().is_empty()
    }

    /// Syncs soon (after a send or a join).
    pub fn nudge(&self) {
        self.kick.notify_one();
    }

    /// Joins a space from an invite. Gives the row to open.
    pub async fn join(&self, inv: &Invite, me: &str) -> R<String> {
        let (_, _, topic, _) = joy_hyper::public::parse_link(&inv.link).map_err(e)?;
        let known = self.spaces.lock().unwrap().iter().any(|s| s.topic == topic);
        if !known {
            self.hyper.follow(&inv.link, true).await.map_err(|x| format!("Couldn't follow that space. {x:#}"))?;
            self.hyper.append(SCOPE, &topic, json!({ "t": "join", "a": clean(me, 60) })).await.map_err(e)?;
            let name = if inv.name.is_empty() { "Shared space".to_string() } else { inv.name.clone() };
            self.spaces.lock().unwrap().push(Space { topic: topic.clone(), link: inv.link.clone(), name, icon: inv.icon.clone(), from: inv.from.clone(), ..Default::default() });
        }
        if !inv.peer.is_empty() {
            let mut spaces = self.spaces.lock().unwrap();
            if let Some(s) = spaces.iter_mut().find(|s| s.topic == topic) {
                s.peers.retain(|(p, _)| *p != inv.peer);
                s.peers.insert(0, (inv.peer.clone(), inv.addrs.clone()));
            }
        }
        self.save();
        self.reload().await;
        self.nudge();
        let first = self.cache.lock().unwrap().get(&topic).and_then(|c| c.channels.first().cloned()).unwrap_or_else(|| "general".into());
        Ok(row_id(&topic, &first))
    }

    /// Leaves a space: it goes from this phone (the others keep theirs).
    pub fn leave(&self, topic: &str) {
        self.spaces.lock().unwrap().retain(|s| s.topic != topic);
        self.cache.lock().unwrap().remove(topic);
        self.save();
    }

    /// Writes a message into a channel; it reaches the others on the next round.
    pub async fn send(&self, topic: &str, channel: &str, text: &str, me: &str) -> R<Value> {
        if !self.spaces.lock().unwrap().iter().any(|s| s.topic == topic) {
            return Err("That space isn't on this phone any more.".into());
        }
        let text = clean(text, 8000);
        if text.is_empty() {
            return Err("Write something first.".into());
        }
        let at = joy_hyper::now_ms() / 1000;
        let r = self.hyper.append(SCOPE, topic, json!({ "t": "msg", "ch": channel, "cd": "", "k": "person", "a": clean(me, 60), "x": text, "at": at, "re": Value::Null })).await.map_err(e)?;
        self.reload().await;
        self.mark_read(topic, channel);
        self.nudge();
        Ok(json!({ "sent": true, "id": format!("own:{}", r.seq.saturating_sub(1)), "state": "queued" }))
    }

    /// Reads every space's records into what the screen shows.
    pub async fn reload(&self) {
        let spaces = self.spaces.lock().unwrap().clone();
        for s in spaces {
            let Ok(records) = self.hyper.records(SCOPE, &s.topic, joy_hyper::MAX_READ).await else { continue };
            let mut c = Cache::default();
            let mut joins: Vec<(String, String, i64, bool)> = Vec::new();
            let add_channel = |c: &mut Cache, name: &str| {
                let name = clean(name, 60);
                if !name.is_empty() && !c.channels.contains(&name) {
                    c.channels.push(name);
                }
            };
            let mut records = records;
            records.sort_by_key(|r| r.t);
            for r in records {
                let v = &r.value;
                let gid = format!("{}:{}", r.writer, r.index);
                let str_of = |k: &str| v[k].as_str().unwrap_or("").to_string();
                match v["t"].as_str().unwrap_or("") {
                    "chan" => add_channel(&mut c, &str_of("ch")),
                    "join" => {
                        let who = clean(&str_of("a"), 60);
                        if !who.is_empty() && !c.people.contains(&who) {
                            c.people.push(who.clone());
                        }
                        joins.push((gid, who, r.t, r.own));
                    }
                    "msg" => {
                        let channel = clean(&str_of("ch"), 60);
                        if channel.is_empty() {
                            continue;
                        }
                        add_channel(&mut c, &channel);
                        let kind = str_of("k");
                        let author = clean(&str_of("a"), 60);
                        if kind == "person" && !author.is_empty() && !c.people.contains(&author) {
                            c.people.push(author.clone());
                        }
                        let at = v["at"].as_i64().map(|s| s * 1000).unwrap_or(r.t);
                        c.msgs.push(Msg { gid, channel, author, text: clean(&str_of("x"), 8000), at, mine: r.own && kind == "person", system: kind == "system" });
                    }
                    _ => {}
                }
            }
            if c.channels.is_empty() {
                c.channels.push("general".into());
            }
            let first = c.channels[0].clone();
            for (gid, who, at, own) in joins {
                if !own {
                    c.msgs.push(Msg { gid, channel: first.clone(), author: String::new(), text: format!("{} joined the space.", if who.is_empty() { "Someone" } else { &who }), at, mine: false, system: true });
                }
            }
            c.msgs.sort_by_key(|m| m.at);
            self.cache.lock().unwrap().insert(s.topic.clone(), c);
        }
    }

    pub fn mark_read(&self, topic: &str, channel: &str) {
        let newest = self.cache.lock().unwrap().get(topic).and_then(|c| c.msgs.iter().filter(|m| m.channel == channel).map(|m| m.at).max()).unwrap_or(0);
        let mut changed = false;
        if let Some(s) = self.spaces.lock().unwrap().iter_mut().find(|s| s.topic == topic) {
            let r = s.read.entry(channel.to_string()).or_insert(0);
            if newest > *r {
                *r = newest;
                changed = true;
            }
        }
        if changed {
            self.save();
        }
    }

    /// One row per channel of every joined space.
    pub fn rows(&self) -> Vec<ThreadRow> {
        let spaces = self.spaces.lock().unwrap().clone();
        let cache = self.cache.lock().unwrap();
        let mut rows = Vec::new();
        for s in spaces {
            let empty = Cache { channels: vec!["general".into()], ..Default::default() };
            let c = cache.get(&s.topic).unwrap_or(&empty);
            for ch in &c.channels {
                let read = s.read.get(ch).copied().unwrap_or(0);
                let last = c.msgs.iter().rev().find(|m| m.channel == *ch);
                let unread = c.msgs.iter().filter(|m| m.channel == *ch && !m.mine && !m.system && m.at > read).count() as u32;
                let title = format!("#{ch} · {}", s.name);
                rows.push(ThreadRow {
                    id: row_id(&s.topic, ch),
                    last: match last {
                        Some(m) if m.mine || m.system || m.author.is_empty() => m.text.clone(),
                        Some(m) => format!("{}: {}", m.author, m.text),
                        None if s.synced == 0 => "Getting this space from the team…".into(),
                        None => "No messages yet.".into(),
                    },
                    at: last.map(|m| m.at).unwrap_or(0),
                    unread,
                    group: true,
                    joy: true,
                    initials: if s.icon.is_empty() { "#".into() } else { s.icon.clone() },
                    hue: pine_apps::contacts::hue(&s.name),
                    title,
                });
            }
        }
        rows
    }

    pub fn thread(&self, id: &str) -> Option<Thread> {
        let (topic, channel) = split_id(id)?;
        let s = self.spaces.lock().unwrap().iter().find(|s| s.topic == topic).cloned()?;
        let cache = self.cache.lock().unwrap();
        let c = cache.get(topic).cloned().unwrap_or_default();
        let bubbles = c
            .msgs
            .iter()
            .filter(|m| m.channel == channel && (m.mine || !s.blocked.contains(&m.author)))
            .map(|m| Bubble { id: m.gid.clone(), mine: m.mine, from: if m.mine || m.system { String::new() } else { m.author.clone() }, text: m.text.clone(), at: m.at, state: if m.mine { if s.synced >= m.at { "sent".into() } else { "queued".into() } } else { "in".into() }, media: vec![] })
            .collect();
        let sub = if c.people.is_empty() {
            if s.from.is_empty() { "Team Channels, peer to peer".to_string() } else { format!("Team Channels · invited by {}", s.from) }
        } else {
            format!("Team Channels · {}", c.people.join(", "))
        };
        let mut names: Vec<String> = c.msgs.iter().filter(|m| !m.mine && !m.system && !m.author.is_empty()).map(|m| m.author.clone()).collect();
        names.extend(s.blocked.iter().cloned());
        names.sort();
        names.dedup();
        let people = names.into_iter().map(|n| Person { blocked: s.blocked.contains(&n), key: n.clone(), name: n }).collect();
        Some(Thread { id: row_id(topic, channel), title: format!("#{channel} · {}", s.name), group: true, joy: true, sub, members: c.people.clone(), bubbles, history: false, elsewhere: String::new(), people })
    }

    /// Blocks (or unblocks) someone in a space: their messages stop showing.
    pub fn block(&self, id: &str, name: &str, blocked: bool) -> R<()> {
        let (topic, _) = split_id(id).ok_or("That isn't a team channel.")?;
        {
            let mut spaces = self.spaces.lock().unwrap();
            let s = spaces.iter_mut().find(|s| s.topic == topic).ok_or("You're not in that space any more.")?;
            s.blocked.retain(|n| n != name);
            if blocked { s.blocked.push(name.to_string()) }
        }
        self.save();
        Ok(())
    }

    /// Answers other members' rounds (other phones, PCs that call this one).
    pub async fn serve(self: &Arc<Self>, p2p: &joy_p2p::P2p) -> R<joy_p2p::Served> {
        let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.map_err(e)?;
        let port = listener.local_addr().map_err(e)?.port();
        let me = self.clone();
        tokio::spawn(async move {
            loop {
                let Ok((s, _)) = listener.accept().await else { continue };
                let me = me.clone();
                tokio::spawn(async move {
                    if let Ok(Ok(r)) = tokio::time::timeout(Duration::from_secs(120), joy_hyper::replicate::sync_public(&me.hyper, s, None)).await {
                        if r.received > 0 {
                            me.reload().await;
                        }
                    }
                });
            }
        });
        p2p.serve_protocol(PROTOCOL, port).map_err(e)
    }

    /// One round with the members that can be reached, for every space.
    /// Gives how many rounds worked.
    ///
    /// Members are tried where they were last reached. The public network is told
    /// about this phone, and searched for more members, only now and then or when
    /// nobody answers: each of those talks to dozens of computers.
    pub async fn pass(&self, p2p: &joy_p2p::P2p) -> usize {
        let spaces = self.spaces.lock().unwrap().clone();
        let me = p2p.peer_id();
        let mut ok = 0;
        for s in spaces {
            let dk = joy_hyper::public::dht_topic(SCOPE, &s.topic);
            let mut at = p2p.addresses();
            at.sort();
            let tell = {
                let mut all = self.search.lock().unwrap();
                let told = &mut all.entry(s.topic.clone()).or_default().1;
                let due = told.due(&me, &at);
                if due { told.said(&me, at) }
                due
            };
            if tell { p2p.provide(&dk) }
            let mut peers = s.peers.clone();
            peers.retain(|(p, _)| *p != me);
            let mut reached = self.rounds(p2p, &s.topic, &peers).await;
            let due = self.search.lock().unwrap().get_mut(&s.topic).is_some_and(|x| x.0.due(!reached.is_empty()));
            if due {
                let mut found = Vec::new();
                for (p, a) in p2p.providers(&dk, Duration::from_secs(8)).await {
                    if p == me || reached.iter().any(|(r, _)| *r == p) { continue }
                    match peers.iter_mut().find(|(k, _)| *k == p) {
                        Some(known) => { if !a.is_empty() { known.1 = a } found.push(known.clone()) }
                        None => { peers.push((p.clone(), a.clone())); found.push((p, a)) }
                    }
                }
                reached.extend(self.rounds(p2p, &s.topic, &found).await);
                if let Some(x) = self.search.lock().unwrap().get_mut(&s.topic) { x.0.done(!reached.is_empty()) }
            }
            ok += reached.len();
            if !reached.is_empty() {
                let mut all = self.spaces.lock().unwrap();
                if let Some(x) = all.iter_mut().find(|x| x.topic == s.topic) {
                    x.synced = joy_hyper::now_ms();
                    // Reached ones first next time; keep a few others to retry.
                    let mut keep = reached.clone();
                    keep.extend(peers.iter().filter(|(p, _)| !reached.iter().any(|(r, _)| r == p)).cloned());
                    keep.truncate(12);
                    x.peers = keep;
                }
                drop(all);
                self.save();
            }
        }
        if ok > 0 {
            self.reload().await;
        }
        ok
    }

    /// One round with each of these; gives the ones that worked.
    async fn rounds(&self, p2p: &joy_p2p::P2p, topic: &str, peers: &[(String, Vec<String>)]) -> Vec<(String, Vec<String>)> {
        let mut reached = Vec::new();
        for (peer, addrs) in peers.iter().take(MAX_PEERS) {
            let round = async {
                let port = p2p.port_for_protocol(peer, addrs, PROTOCOL).await?;
                let stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await?;
                joy_hyper::replicate::sync_public(&self.hyper, stream, Some((SCOPE, topic))).await
            };
            if let Ok(Ok(_)) = tokio::time::timeout(Duration::from_secs(90), round).await {
                let at = p2p.reached_at(peer).filter(|a| !addrs.contains(a));
                reached.push((peer.clone(), at.into_iter().chain(addrs.iter().cloned()).take(12).collect()));
            }
        }
        reached
    }

    /// Keeps the spaces in step for as long as the app runs.
    pub async fn run(self: Arc<Self>, p2p: Arc<joy_p2p::P2p>) {
        let _served = self.serve(&p2p).await;
        self.reload().await;
        // While nobody answers, less and less often; they call this phone when they're back.
        let (soon, late) = (Duration::from_secs(25), Duration::from_secs(5 * 60));
        let mut wait = soon;
        loop {
            if self.any() {
                wait = if self.pass(&p2p).await > 0 { soon } else { (wait * 2).min(late) };
            }
            tokio::select! {
                _ = self.kick.notified() => {
                    wait = soon;
                    tokio::time::sleep(Duration::from_millis(600)).await
                }
                _ = tokio::time::sleep(wait) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invite_for(topic: &str, writer: &str) -> Invite {
        Invite { link: joy_hyper::public::link(Kind::Log, SCOPE, topic, writer), name: "Crew".into(), icon: "🚀".into(), from: "Terry".into(), peer: String::new(), addrs: vec![] }
    }

    #[test]
    fn invites_round_trip_and_differ_from_visits() {
        let inv = Invite { peer: "12D3KooWQ".into(), addrs: vec!["/ip4/10.0.0.2/tcp/4001".into()], ..invite_for("abc-123", &"ab".repeat(32)) };
        let code = inv.to_code();
        assert_eq!(Invite::parse(&code).unwrap(), inv);
        assert_eq!(Invite::find(&format!("join us: {code}.")).unwrap().name, "Crew");
        // A Joy Space visit code has the same start but no topic link.
        let visit = format!("joyspace-{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(r#"{"v":1,"n":"Sam"}"#));
        assert!(Invite::find(&visit).is_none());
    }

    /// A PC shares a space; a phone joins from the invite, they sync over one
    /// stream (what a joy-p2p stream carries), and each sees the other's words.
    #[tokio::test(flavor = "multi_thread")]
    async fn phone_and_pc_trade_messages() {
        let (pc_dir, phone_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        // The PC: shares the topic as joy-team-ui does and writes.
        let pc = Hyper::open(pc_dir.path()).unwrap();
        let topic = "space1-abcdefghij0123456789";
        let info = pc.open_topic(SCOPE, topic, Kind::Log, true).await.unwrap();
        let own = info.writers.iter().find(|w| w.own).unwrap().key.clone();
        let link = joy_hyper::public::link(Kind::Log, SCOPE, topic, &own);
        pc.follow(&link, true).await.unwrap();
        pc.append(SCOPE, topic, json!({ "t": "chan", "ch": "general", "cd": "" })).await.unwrap();
        pc.append(SCOPE, topic, json!({ "t": "msg", "ch": "general", "cd": "", "k": "person", "a": "Terry", "x": "hello phone", "at": joy_hyper::now_ms() / 1000 + 10, "re": null })).await.unwrap();

        let phone = Team::open(phone_dir.path()).unwrap();
        let row = phone.join(&invite_for(topic, &own), "Eli").await.unwrap();
        assert_eq!(row, format!("team:{topic}:general"));
        phone.send(topic, "general", "hello PC", "Eli").await.unwrap();

        let round = |a: Hyper, b: Hyper| async move {
            let (x, y) = tokio::io::duplex(1 << 16);
            let answer = tokio::spawn(async move { joy_hyper::replicate::sync_public(&a, x, None).await });
            joy_hyper::replicate::sync_public(&b, y, Some((SCOPE, topic))).await.unwrap();
            answer.await.unwrap().unwrap();
        };
        // Twice: the first round teaches each side the other's writer.
        round(pc.clone(), phone.hyper.clone()).await;
        round(pc.clone(), phone.hyper.clone()).await;
        phone.reload().await;

        let t = phone.thread(&row).unwrap();
        let texts: Vec<(&str, bool)> = t.bubbles.iter().map(|b| (b.text.as_str(), b.mine)).collect();
        assert!(texts.contains(&("hello phone", false)), "{texts:?}");
        assert!(texts.contains(&("hello PC", true)), "{texts:?}");
        assert_eq!(phone.rows()[0].unread, 1);
        phone.mark_read(topic, "general");
        assert_eq!(phone.rows()[0].unread, 0);

        // Block the PC's writer: their messages go, mine stay; unblock brings them back.
        let who = t.people.iter().find(|p| !p.blocked).expect("someone to block").key.clone();
        phone.block(&row, &who, true).unwrap();
        let t = phone.thread(&row).unwrap();
        assert!(t.bubbles.iter().all(|b| b.text != "hello phone") && t.bubbles.iter().any(|b| b.text == "hello PC"));
        assert!(t.people.iter().any(|p| p.key == who && p.blocked));
        phone.block(&row, &who, false).unwrap();
        assert!(phone.thread(&row).unwrap().bubbles.iter().any(|b| b.text == "hello phone"));

        let seen: Vec<Value> = pc.records(SCOPE, topic, 100).await.unwrap().into_iter().filter(|r| !r.own).map(|r| r.value).collect();
        assert!(seen.iter().any(|v| v["t"] == "join" && v["a"] == "Eli"), "{seen:?}");
        assert!(seen.iter().any(|v| v["x"] == "hello PC"), "{seen:?}");
    }

    /// The same over real joy-p2p streams on this machine: the PC serves
    /// [`PROTOCOL`], the phone finds it from the invite's peer id.
    #[tokio::test(flavor = "multi_thread")]
    async fn syncs_over_joy_p2p() {
        let (pc_dir, phone_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let pc = Hyper::open(pc_dir.path()).unwrap();
        let topic = "space2-abcdefghij0123456789";
        let info = pc.open_topic(SCOPE, topic, Kind::Log, true).await.unwrap();
        let own = info.writers.iter().find(|w| w.own).unwrap().key.clone();
        pc.follow(&joy_hyper::public::link(Kind::Log, SCOPE, topic, &own), true).await.unwrap();
        pc.append(SCOPE, topic, json!({ "t": "msg", "ch": "general", "cd": "", "k": "person", "a": "Terry", "x": "over p2p", "at": joy_hyper::now_ms() / 1000, "re": null })).await.unwrap();
        let pc_net = joy_p2p::P2p::start(&"11".repeat(32), 1, false).await.unwrap();
        let l = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let _served = pc_net.serve_protocol(PROTOCOL, l.local_addr().unwrap().port()).unwrap();
        let pc2 = pc.clone();
        tokio::spawn(async move {
            while let Ok((s, _)) = l.accept().await {
                let h = pc2.clone();
                tokio::spawn(async move { let _ = joy_hyper::replicate::sync_public(&h, s, None).await; });
            }
        });

        let phone = Arc::new(Team::open(phone_dir.path()).unwrap());
        let phone_net = joy_p2p::P2p::start(&"22".repeat(32), 1, false).await.unwrap();
        let inv = Invite { peer: pc_net.peer_id(), addrs: pc_net.loopback_addresses(), ..invite_for(topic, &own) };
        let row = phone.join(&Invite::parse(&inv.to_code()).unwrap(), "Eli").await.unwrap();
        phone.send(topic, "general", "from the phone", "Eli").await.unwrap();
        let mut ok = false;
        for _ in 0..20 {
            phone.pass(&phone_net).await;
            let got = phone.thread(&row).unwrap().bubbles.iter().any(|b| b.text == "over p2p");
            let there = pc.records(SCOPE, topic, 100).await.unwrap().iter().any(|r| r.value["x"] == "from the phone");
            if got && there { ok = true; break }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        assert!(ok, "phone and PC traded messages over joy-p2p");
        assert_eq!(phone.thread(&row).unwrap().bubbles.iter().find(|b| b.mine).unwrap().state, "sent");
    }
}
