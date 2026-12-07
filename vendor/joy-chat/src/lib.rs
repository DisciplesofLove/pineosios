//! Decentralized chat: messages go straight from one person's PC to the
//! other's over libp2p, sealed so only the two ends can read them. There is
//! no server and no account; an address is a wallet address the person
//! proved, or a `jc…` address made from their chat key.
//!
//! - [`keys`]: identities, cards and sealing.
//! - this file: what is kept on this PC (contacts, conversations, messages,
//!   and the outbox of messages still to deliver).
//! - [`net`]: finding people and delivering, on the peer-to-peer network.
//!
//! Messages wait in the outbox while the other person is offline and go out
//! when both are on. Nothing is stored on anyone else's computer.

pub mod keys;
pub mod net;

pub use keys::{chat_address, Card, Envelope, Identity};

use anyhow::{anyhow, bail, Result};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

pub const PROTOCOL: &str = "/joycreate/chat/1";
pub const MAX_TEXT: usize = 16_000;
pub const MAX_MEMBERS: usize = 50;

/// Where on the network a person announces they can be reached.
pub fn topic(id: &str) -> [u8; 32] {
    Sha256::digest(format!("joycreate/chat/1/{}", id.to_lowercase()).as_bytes()).into()
}

/// The conversation two people share.
pub fn direct_id(a: &str, b: &str) -> String {
    let (x, y) = if a <= b { (a, b) } else { (b, a) };
    hex::encode(&Sha256::digest(format!("joycreate/chat/direct/{x}/{y}").as_bytes())[..16])
}

fn is_conv_id(s: &str) -> bool {
    s.len() == 32 && s.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

fn random_id() -> String {
    use rand::RngCore;
    let mut b = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut b);
    hex::encode(b)
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Contact {
    pub card: Card,
    #[serde(default)]
    pub nickname: String,
    #[serde(default)]
    pub blocked: bool,
    /// Where they were last reached.
    #[serde(default)]
    pub peer: String,
    #[serde(default)]
    pub addrs: Vec<String>,
}

impl Contact {
    pub fn label(&self) -> String {
        if !self.nickname.is_empty() {
            self.nickname.clone()
        } else if !self.card.name.is_empty() {
            self.card.name.clone()
        } else {
            short(&self.card.id)
        }
    }
}

pub fn short(id: &str) -> String {
    if id.len() > 12 { format!("{}…{}", &id[..6], &id[id.len() - 4..]) } else { id.to_string() }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub struct Conversation {
    pub id: String,
    pub group: bool,
    pub title: String,
    /// Everyone in it, this person included.
    pub members: Vec<String>,
    pub last_at: u64,
    pub last_text: String,
    pub unread: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Message {
    pub id: String,
    pub from: String,
    pub text: String,
    pub at: u64,
    /// "in" (received), "queued" (waiting for the other side), "sent" or "failed".
    pub state: String,
    /// "joy" when Joy wrote it (an answer in your Note to self).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by: String,
}

/// One delivery still owed: this message, to this person.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Owed {
    pub conv: String,
    pub msg: String,
    pub to: String,
}

/// What travels inside an envelope.
#[derive(Serialize, Deserialize)]
struct Payload {
    conv: String,
    group: bool,
    #[serde(default)]
    title: String,
    #[serde(default)]
    members: Vec<String>,
    id: String,
    text: String,
    at: u64,
}

pub struct Chat {
    dir: PathBuf,
    gate: Mutex<()>,
    changes: AtomicU64,
}

fn read<T: DeserializeOwned + Default>(path: &Path) -> T {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write<T: Serialize>(path: &Path, v: &T) -> Result<()> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_string(v)?)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

impl Chat {
    /// Opens chat under `<data>/chat`, making this person's keys the first time.
    pub fn open(data_dir: &Path) -> Result<Chat> {
        let dir = data_dir.join("chat");
        std::fs::create_dir_all(dir.join("messages"))?;
        let chat = Chat { dir, gate: Mutex::new(()), changes: AtomicU64::new(0) };
        if !chat.dir.join("identity.json").exists() {
            write(&chat.dir.join("identity.json"), &Identity::create(""))?;
        }
        Ok(chat)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ()> {
        self.gate.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn touch(&self) {
        self.changes.fetch_add(1, Ordering::Relaxed);
    }

    /// Goes up whenever anything changed; pages watch it to redraw.
    pub fn changes(&self) -> u64 {
        self.changes.load(Ordering::Relaxed)
    }

    pub fn identity(&self) -> Result<Identity> {
        serde_json::from_str(&std::fs::read_to_string(self.dir.join("identity.json"))?).map_err(|_| anyhow!("The chat keys on this PC can't be read."))
    }

    /// Changes this person's identity (name, wallet). Conversations with two
    /// people are tied to the address, so they start fresh when it changes.
    pub fn update_identity(&self, change: impl FnOnce(&mut Identity) -> Result<()>) -> Result<Identity> {
        let _g = self.lock();
        let mut me = self.identity()?;
        change(&mut me)?;
        write(&self.dir.join("identity.json"), &me)?;
        self.touch();
        Ok(me)
    }

    pub fn contacts(&self) -> Vec<Contact> {
        read(&self.dir.join("contacts.json"))
    }

    pub fn contact(&self, id: &str) -> Option<Contact> {
        self.contacts().into_iter().find(|c| c.card.id == id)
    }

    /// What to call someone: the nickname or name on file, else a short address.
    pub fn label(&self, id: &str) -> String {
        self.contact(id).map(|c| c.label()).unwrap_or_else(|| short(id))
    }

    fn edit_contacts(&self, f: impl FnOnce(&mut Vec<Contact>) -> Result<()>) -> Result<()> {
        let mut all = self.contacts();
        f(&mut all)?;
        write(&self.dir.join("contacts.json"), &all)?;
        self.touch();
        Ok(())
    }

    /// Keeps a card that already passed [`Card::verify`]. A `jc…` address can
    /// never change keys; a wallet address may, with a fresh wallet proof.
    pub fn save_card(&self, card: &Card, peer: &str, addrs: &[String]) -> Result<()> {
        card.verify()?;
        let _g = self.lock();
        self.edit_contacts(|all| {
            match all.iter_mut().find(|c| c.card.id == card.id) {
                Some(c) => {
                    c.card = card.clone();
                    if !peer.is_empty() {
                        c.peer = peer.to_string();
                        c.addrs = addrs.iter().take(12).cloned().collect();
                    }
                }
                None => all.push(Contact { card: card.clone(), nickname: String::new(), blocked: false, peer: peer.to_string(), addrs: addrs.iter().take(12).cloned().collect() }),
            }
            Ok(())
        })
    }

    pub fn set_nickname(&self, id: &str, nickname: &str) -> Result<()> {
        let _g = self.lock();
        self.edit_contacts(|all| {
            let c = all.iter_mut().find(|c| c.card.id == id).ok_or_else(|| anyhow!("No such contact."))?;
            c.nickname = nickname.chars().filter(|c| !c.is_control()).take(60).collect::<String>().trim().to_string();
            Ok(())
        })
    }

    pub fn set_blocked(&self, id: &str, blocked: bool) -> Result<()> {
        let _g = self.lock();
        self.edit_contacts(|all| {
            all.iter_mut().find(|c| c.card.id == id).ok_or_else(|| anyhow!("No such contact."))?.blocked = blocked;
            Ok(())
        })
    }

    /// Conversations, newest first.
    pub fn conversations(&self) -> Vec<Conversation> {
        let mut all: Vec<Conversation> = read(&self.dir.join("conversations.json"));
        all.sort_by(|a, b| b.last_at.cmp(&a.last_at));
        all
    }

    pub fn conversation(&self, id: &str) -> Option<Conversation> {
        self.conversations().into_iter().find(|c| c.id == id)
    }

    fn put_conversation(&self, conv: &Conversation) -> Result<()> {
        let mut all: Vec<Conversation> = read(&self.dir.join("conversations.json"));
        all.retain(|c| c.id != conv.id);
        all.push(conv.clone());
        write(&self.dir.join("conversations.json"), &all)
    }

    /// What to show as a conversation's name.
    pub fn title(&self, conv: &Conversation) -> String {
        if conv.group {
            return if conv.title.is_empty() { "Group".into() } else { conv.title.clone() };
        }
        let me = self.identity().map(|i| i.id()).unwrap_or_default();
        conv.members.iter().find(|m| **m != me).map(|m| self.label(m)).unwrap_or_else(|| "Note to self".into())
    }

    /// The conversation with one person, made if it isn't there yet.
    pub fn start_direct(&self, other: &str) -> Result<Conversation> {
        let other = chat_address(other).ok_or_else(|| anyhow!("That isn't a chat address. It is a wallet address (0x…) or starts with jc."))?;
        let _g = self.lock();
        let me = self.identity()?.id();
        if other == me {
            drop(_g);
            return self.note_to_self();
        }
        let id = direct_id(&me, &other);
        if let Some(c) = self.conversation(&id) {
            return Ok(c);
        }
        let conv = Conversation { id, group: false, members: vec![me, other], last_at: now(), ..Default::default() };
        self.put_conversation(&conv)?;
        self.touch();
        Ok(conv)
    }

    /// The chat with yourself: notes, lists, things to remember. Nothing in
    /// it is sent to anyone, but it is the same on all of your devices.
    pub fn note_to_self(&self) -> Result<Conversation> {
        let _g = self.lock();
        let me = self.identity()?.id();
        let id = direct_id(&me, &me);
        if let Some(c) = self.conversation(&id) {
            return Ok(c);
        }
        let conv = Conversation { id, group: false, members: vec![me], last_at: now(), ..Default::default() };
        self.put_conversation(&conv)?;
        self.touch();
        Ok(conv)
    }

    /// True for this person's Note to self.
    pub fn is_note_to_self(&self, conv: &str) -> bool {
        self.identity().is_ok_and(|i| conv == direct_id(&i.id(), &i.id()))
    }

    /// Joy's answer in your Note to self (after it did what a note asked).
    pub fn joy_note(&self, conv: &str, text: &str) -> Result<Message> {
        if !self.is_note_to_self(conv) {
            bail!("Joy only writes in your Note to self.");
        }
        let text: String = text.trim().chars().take(MAX_TEXT).collect();
        let _g = self.lock();
        let me = self.identity()?.id();
        let mut c = self.conversation(conv).ok_or_else(|| anyhow!("That conversation is gone."))?;
        let msg = Message { id: random_id(), from: me, text: text.clone(), at: now(), state: "sent".into(), by: "joy".into() };
        let mut all = self.messages(conv);
        all.push(msg.clone());
        write(&self.messages_file(conv), &all)?;
        c.last_at = msg.at;
        c.last_text = text.chars().take(120).collect();
        self.put_conversation(&c)?;
        self.touch();
        Ok(msg)
    }

    pub fn create_group(&self, title: &str, others: &[String]) -> Result<Conversation> {
        let _g = self.lock();
        let me = self.identity()?.id();
        let mut members = vec![me];
        for o in others {
            let o = chat_address(o).ok_or_else(|| anyhow!("{o} isn't a chat address."))?;
            if !members.contains(&o) {
                members.push(o);
            }
        }
        if members.len() < 2 {
            bail!("Add at least one other person.");
        }
        if members.len() > MAX_MEMBERS {
            bail!("A group can have at most {MAX_MEMBERS} people.");
        }
        let conv = Conversation { id: random_id(), group: true, title: title.chars().filter(|c| !c.is_control()).take(80).collect::<String>().trim().to_string(), members, last_at: now(), ..Default::default() };
        self.put_conversation(&conv)?;
        self.touch();
        Ok(conv)
    }

    pub fn delete_conversation(&self, id: &str) -> Result<()> {
        let _g = self.lock();
        let mut all: Vec<Conversation> = read(&self.dir.join("conversations.json"));
        all.retain(|c| c.id != id);
        write(&self.dir.join("conversations.json"), &all)?;
        if is_conv_id(id) {
            let _ = std::fs::remove_file(self.messages_file(id));
        }
        let mut owed = self.outbox();
        owed.retain(|o| o.conv != id);
        write(&self.dir.join("outbox.json"), &owed)?;
        self.touch();
        Ok(())
    }

    fn messages_file(&self, conv: &str) -> PathBuf {
        self.dir.join("messages").join(format!("{conv}.json"))
    }

    pub fn messages(&self, conv: &str) -> Vec<Message> {
        if !is_conv_id(conv) {
            return Vec::new();
        }
        read(&self.messages_file(conv))
    }

    pub fn mark_read(&self, conv: &str) {
        let _g = self.lock();
        if let Some(mut c) = self.conversation(conv).filter(|c| c.unread > 0) {
            c.unread = 0;
            if self.put_conversation(&c).is_ok() {
                self.touch();
            }
        }
    }

    pub fn unread(&self) -> u32 {
        self.conversations().iter().map(|c| c.unread).sum()
    }

    pub fn outbox(&self) -> Vec<Owed> {
        read(&self.dir.join("outbox.json"))
    }

    /// Writes a message into a conversation and queues it for everyone else in it.
    pub fn compose(&self, conv: &str, text: &str) -> Result<Message> {
        let text = text.trim();
        if text.is_empty() {
            bail!("Write something first.");
        }
        if text.chars().count() > MAX_TEXT {
            bail!("That message is too long.");
        }
        let _g = self.lock();
        let me = self.identity()?.id();
        let mut c = self.conversation(conv).ok_or_else(|| anyhow!("That conversation is gone."))?;
        let former = self.former();
        let others: Vec<&String> = c.members.iter().filter(|m| **m != me && !former.contains(m)).collect();
        if others.is_empty() && c.members.iter().any(|m| former.contains(m)) {
            bail!("That was your own old address. Your devices share one address now, so this chat is kept as history.");
        }
        let msg = Message { id: random_id(), from: me.clone(), text: text.to_string(), at: now(), state: if others.is_empty() { "sent".into() } else { "queued".into() }, by: String::new() };
        let mut all = self.messages(conv);
        all.push(msg.clone());
        write(&self.messages_file(conv), &all)?;
        let mut owed = self.outbox();
        owed.extend(others.iter().map(|o| Owed { conv: conv.to_string(), msg: msg.id.clone(), to: (*o).clone() }));
        write(&self.dir.join("outbox.json"), &owed)?;
        c.last_at = msg.at;
        c.last_text = text.chars().take(120).collect();
        self.put_conversation(&c)?;
        self.touch();
        Ok(msg)
    }

    /// Takes in a message one of this person's own other devices sent or
    /// received (they share the address; see the joy-chat-sync crate).
    /// Adds the conversation if it's new and the message if it isn't here,
    /// or moves its state on ("queued" -> "sent"/"failed"). Nothing is put
    /// in the outbox: the device that wrote it delivers it. `Ok(true)` when
    /// something changed.
    pub fn merge(&self, conv: &Conversation, msg: &Message) -> Result<bool> {
        if !is_conv_id(&conv.id) || !is_conv_id(&msg.id) || msg.text.chars().count() > MAX_TEXT || conv.members.len() > MAX_MEMBERS {
            bail!("That isn't a conversation JoyCreate knows.");
        }
        let my_id = self.identity()?.id();
        if !conv.members.contains(&my_id) || !conv.members.contains(&msg.from) {
            bail!("That conversation isn't this person's.");
        }
        let note = !conv.group && conv.members == [my_id.clone()] && conv.id == direct_id(&my_id, &my_id);
        if !conv.group && !note && (conv.members.len() != 2 || conv.id != direct_id(&conv.members[0], &conv.members[1])) {
            bail!("That conversation isn't this person's.");
        }
        let _g = self.lock();
        let mut c = match self.conversation(&conv.id) {
            Some(c) => c,
            None => Conversation { id: conv.id.clone(), group: conv.group, title: conv.title.chars().filter(|c| !c.is_control()).take(80).collect(), members: conv.members.clone(), ..Default::default() },
        };
        let mut msgs = self.messages(&c.id);
        let rank = |s: &str| match s { "queued" => 0, "sent" | "in" => 1, _ => 2 };
        match msgs.iter_mut().find(|m| m.id == msg.id) {
            Some(m) if rank(&msg.state) > rank(&m.state) => m.state = msg.state.clone(),
            Some(_) => return Ok(false),
            None => {
                let mut m = msg.clone();
                m.at = m.at.min(now() + 60);
                if m.from != my_id {
                    m.state = "in".into();
                    c.unread += 1;
                } else if m.state == "in" {
                    m.state = "sent".into();
                }
                if m.at >= c.last_at {
                    c.last_at = m.at;
                    c.last_text = m.text.chars().take(120).collect();
                }
                msgs.push(m);
                msgs.sort_by_key(|m| m.at);
            }
        }
        write(&self.messages_file(&c.id), &msgs)?;
        self.put_conversation(&c)?;
        self.touch();
        Ok(true)
    }

    /// Everything kept for this conversation: (conversation, messages).
    pub fn snapshot(&self) -> Vec<(Conversation, Vec<Message>)> {
        self.conversations().into_iter().map(|c| { let m = self.messages(&c.id); (c, m) }).collect()
    }

    /// The keys as JSON, to hand to this person's own new device (see
    /// joy-chat-sync's device link). Never show or send this anywhere else.
    pub fn identity_json(&self) -> Result<Value> {
        Ok(serde_json::to_value(self.identity()?)?)
    }

    /// Takes this person's keys from their other device, keeping this
    /// device's own p2p seed (each device has its own network address).
    /// The address this device had before is remembered as a former one.
    pub fn adopt_identity(&self, keys: &Value) -> Result<Identity> {
        let mut v = keys.clone();
        let old = self.identity()?;
        v["p2p_seed"] = Value::String(old.p2p_seed.clone());
        let new: Identity = serde_json::from_value(v).map_err(|_| anyhow!("Those aren't chat keys."))?;
        new.card().verify()?;
        {
            let _g = self.lock();
            write(&self.dir.join("identity.json"), &new)?;
            self.touch();
        }
        self.add_former(&old.id())?;
        Ok(new)
    }

    /// Addresses this person's devices used before they linked up and took
    /// on one shared address. Nothing more is sent to them.
    pub fn former(&self) -> Vec<String> {
        read(&self.dir.join("former.json"))
    }

    /// Remembers one of this person's old addresses: what still waits to go
    /// to it is dropped (no one holds those keys any more) and marked not
    /// sent. `Ok(true)` when it is new.
    pub fn add_former(&self, addr: &str) -> Result<bool> {
        let addr = chat_address(addr).ok_or_else(|| anyhow!("That isn't a chat address."))?;
        let _g = self.lock();
        let me = self.identity()?.id();
        let mut all = self.former();
        if addr == me || all.contains(&addr) {
            return Ok(false);
        }
        all.push(addr.clone());
        write(&self.dir.join("former.json"), &all)?;
        let mut owed = self.outbox();
        let dropped: Vec<Owed> = owed.iter().filter(|o| o.to == addr).cloned().collect();
        owed.retain(|o| o.to != addr);
        write(&self.dir.join("outbox.json"), &owed)?;
        for d in &dropped {
            if owed.iter().any(|o| o.conv == d.conv && o.msg == d.msg) {
                continue;
            }
            let mut msgs = self.messages(&d.conv);
            if let Some(m) = msgs.iter_mut().find(|m| m.id == d.msg && m.state == "queued") {
                m.state = "failed".into();
                write(&self.messages_file(&d.conv), &msgs)?;
            }
        }
        self.touch();
        Ok(true)
    }

    /// Seals one owed delivery for the person it goes to.
    pub fn envelope_for(&self, owed: &Owed, to: &Card) -> Result<Envelope> {
        let me = self.identity()?;
        let c = self.conversation(&owed.conv).ok_or_else(|| anyhow!("That conversation is gone."))?;
        let m = self.messages(&owed.conv).into_iter().find(|m| m.id == owed.msg).ok_or_else(|| anyhow!("That message is gone."))?;
        if to.id != owed.to {
            bail!("That card belongs to someone else.");
        }
        let p = Payload { conv: c.id, group: c.group, title: c.title, members: if c.group { c.members } else { vec![] }, id: m.id, text: m.text, at: m.at };
        keys::seal(&me, to, &serde_json::to_string(&p)?)
    }

    /// Takes a delivery off the outbox: it arrived, or (`delivered` false) the
    /// other side turned it down for good.
    pub fn settle(&self, owed: &Owed, delivered: bool) -> Result<()> {
        let _g = self.lock();
        let mut all = self.outbox();
        all.retain(|o| o != owed);
        write(&self.dir.join("outbox.json"), &all)?;
        let waiting = all.iter().any(|o| o.conv == owed.conv && o.msg == owed.msg);
        let mut msgs = self.messages(&owed.conv);
        if let Some(m) = msgs.iter_mut().find(|m| m.id == owed.msg) {
            if !delivered {
                m.state = "failed".into();
            } else if !waiting && m.state == "queued" {
                m.state = "sent".into();
            }
            write(&self.messages_file(&owed.conv), &msgs)?;
        }
        self.touch();
        Ok(())
    }

    /// Takes in an envelope from the network. `Ok(None)` when it was already here.
    pub fn receive(&self, env: &Envelope) -> Result<Option<(Conversation, Message)>> {
        let me = self.identity()?;
        let my_id = me.id();
        let plain = keys::open(&me, env)?;
        let from = env.from.id.clone();
        let _g = self.lock();
        if self.contact(&from).is_some_and(|c| c.blocked) {
            bail!("Blocked.");
        }
        let p: Payload = serde_json::from_str(&plain).map_err(|_| anyhow!("The message isn't in a shape JoyCreate knows."))?;
        if !is_conv_id(&p.conv) || !is_conv_id(&p.id) || p.text.trim().is_empty() || p.text.chars().count() > MAX_TEXT {
            bail!("The message isn't in a shape JoyCreate knows.");
        }
        let mut conv = match self.conversation(&p.conv) {
            Some(c) => {
                if !c.members.contains(&from) {
                    bail!("The sender isn't in that conversation.");
                }
                c
            }
            None if p.group => {
                let members: Vec<String> = p.members.iter().filter_map(|m| chat_address(m)).collect();
                if members.len() != p.members.len() || members.len() > MAX_MEMBERS || !members.contains(&from) || !members.contains(&my_id) {
                    bail!("The group in that message doesn't add up.");
                }
                Conversation { id: p.conv.clone(), group: true, title: p.title.chars().filter(|c| !c.is_control()).take(80).collect(), members, ..Default::default() }
            }
            None => {
                if p.conv != direct_id(&from, &my_id) {
                    bail!("The message names a conversation that isn't ours.");
                }
                Conversation { id: p.conv.clone(), group: false, members: vec![my_id.clone(), from.clone()], ..Default::default() }
            }
        };
        if conv.group != p.group {
            bail!("The message names a conversation that isn't ours.");
        }
        let mut msgs = self.messages(&conv.id);
        if msgs.iter().any(|m| m.id == p.id) {
            return Ok(None);
        }
        let at = p.at.min(now());
        let msg = Message { id: p.id, from: from.clone(), text: p.text, at, state: "in".into(), by: String::new() };
        msgs.push(msg.clone());
        msgs.sort_by_key(|m| m.at);
        write(&self.messages_file(&conv.id), &msgs)?;
        conv.last_at = conv.last_at.max(at);
        conv.last_text = msg.text.chars().take(120).collect();
        conv.unread += 1;
        self.put_conversation(&conv)?;
        // Remember who wrote, keeping any nickname and where they were last reached.
        self.edit_contacts(|all| {
            match all.iter_mut().find(|c| c.card.id == from) {
                Some(c) => c.card = env.from.clone(),
                None => all.push(Contact { card: env.from.clone(), nickname: String::new(), blocked: false, peer: String::new(), addrs: vec![] }),
            }
            Ok(())
        })?;
        Ok(Some((conv, msg)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(name: &str) -> (tempfile::TempDir, Chat) {
        let d = tempfile::tempdir().unwrap();
        let c = Chat::open(d.path()).unwrap();
        c.update_identity(|i| {
            i.set_name(name);
            Ok(())
        })
        .unwrap();
        (d, c)
    }

    /// Carries everything in `from`'s outbox that is for `to`.
    fn carry(from: &Chat, to: &Chat) -> usize {
        let card = to.identity().unwrap().card();
        let mut n = 0;
        for o in from.outbox().into_iter().filter(|o| o.to == card.id) {
            let env = from.envelope_for(&o, &card).unwrap();
            // Over the wire it is JSON.
            let env: Envelope = serde_json::from_str(&serde_json::to_string(&env).unwrap()).unwrap();
            to.receive(&env).unwrap();
            assert_eq!(to.receive(&env).unwrap(), None, "a repeat is ignored");
            from.settle(&o, true).unwrap();
            n += 1;
        }
        n
    }

    #[test]
    fn two_people_talk() {
        let ((_da, a), (_db, b)) = (person("Ann"), person("Bob"));
        let (ida, idb) = (a.identity().unwrap().id(), b.identity().unwrap().id());
        assert!(a.start_direct("nonsense").is_err());
        let conv = a.start_direct(&idb.to_uppercase()).unwrap();
        assert_eq!(a.start_direct(&idb).unwrap().id, conv.id);
        let sent = a.compose(&conv.id, "  Hello Bob ").unwrap();
        assert_eq!((sent.text.as_str(), sent.state.as_str()), ("Hello Bob", "queued"));
        assert!(a.compose(&conv.id, "   ").is_err());
        assert_eq!(carry(&a, &b), 1);
        assert_eq!(a.messages(&conv.id)[0].state, "sent");
        assert!(a.outbox().is_empty());
        // Bob got it in the same conversation, from Ann by name, and can answer.
        let got = &b.conversations()[0];
        assert_eq!((got.id.as_str(), got.unread, got.last_text.as_str()), (conv.id.as_str(), 1, "Hello Bob"));
        assert_eq!(b.title(got), "Ann");
        assert_eq!(b.unread(), 1);
        b.mark_read(&conv.id);
        assert_eq!(b.unread(), 0);
        b.compose(&conv.id, "Hi Ann").unwrap();
        assert_eq!(carry(&b, &a), 1);
        let texts: Vec<String> = a.messages(&conv.id).into_iter().map(|m| m.text).collect();
        assert_eq!(texts, vec!["Hello Bob", "Hi Ann"]);
        assert_eq!(a.title(&a.conversations()[0]), "Bob");
        a.set_nickname(&idb, "Bobby").unwrap();
        assert_eq!(a.label(&idb), "Bobby");
        assert_eq!(a.title(&a.start_direct(&ida).unwrap()), "Note to self", "your own address is your notes");

    }

    /// The phone chatted with the PC, then linked and took the PC's address:
    /// what still waited for its old address is dropped, and that chat stays
    /// as history that can't be written to.
    #[test]
    fn linking_retires_the_old_address() {
        let ((_dp, phone), (_dc, pc)) = (person("Phone"), person("PC"));
        let old = phone.identity().unwrap().id();
        let conv = phone.start_direct(&pc.identity().unwrap().id()).unwrap();
        phone.compose(&conv.id, "hi PC").unwrap();
        assert_eq!(carry(&phone, &pc), 1);
        pc.compose(&conv.id, "hi phone").unwrap();
        pc.compose(&conv.id, "still there?").unwrap();
        assert_eq!(pc.outbox().len(), 2);

        phone.adopt_identity(&pc.identity_json().unwrap()).unwrap();
        assert_eq!(phone.identity().unwrap().id(), pc.identity().unwrap().id());
        assert_eq!(phone.former(), vec![old.clone()]);

        // The PC hears about it (by sync) and stops waiting.
        assert!(pc.add_former(&old).unwrap());
        assert!(!pc.add_former(&old).unwrap(), "only once");
        assert!(!pc.add_former(&pc.identity().unwrap().id()).unwrap(), "never the current address");
        assert!(pc.outbox().is_empty());
        let states: Vec<String> = pc.messages(&conv.id).into_iter().map(|m| m.state).collect();
        assert_eq!(states, vec!["in", "failed", "failed"]);
        let e = pc.compose(&conv.id, "hello?").unwrap_err().to_string();
        assert!(e.contains("old address"), "{e}");
        assert!(pc.outbox().is_empty());
    }

    #[test]
    fn notes_to_self_stay_here_and_go_to_your_other_devices() {
        let ((_dp, phone), (_dc, pc)) = (person("Terry"), person("PC"));
        pc.adopt_identity(&phone.identity_json().unwrap()).unwrap();
        let me = phone.identity().unwrap().id();
        let note = phone.note_to_self().unwrap();
        assert_eq!(phone.start_direct(&me).unwrap().id, note.id, "your own address opens it");
        assert_eq!(phone.title(&note), "Note to self");
        let m = phone.compose(&note.id, "Grocery list: milk, eggs").unwrap();
        assert_eq!(m.state, "sent");
        assert!(phone.outbox().is_empty(), "nothing is sent to anyone");
        // Another device with the same address takes it in (by sync).
        assert!(pc.merge(&note, &m).unwrap());
        assert_eq!(pc.messages(&note.id)[0].text, "Grocery list: milk, eggs");
        assert_eq!(pc.conversations()[0].unread, 0, "your own note isn't unread");
        // Joy answers in it, and the answer travels too, marked as Joy's.
        assert!(phone.is_note_to_self(&note.id) && !phone.is_note_to_self(&"0".repeat(32)));
        let j = phone.joy_note(&note.id, "Added to Grocery list.").unwrap();
        assert_eq!((j.by.as_str(), j.state.as_str()), ("joy", "sent"));
        assert!(pc.merge(&note, &j).unwrap());
        assert_eq!(pc.messages(&note.id).last().unwrap().by, "joy");
        let other = phone.start_direct(&person("Ann").1.identity().unwrap().id()).unwrap();
        assert!(phone.joy_note(&other.id, "hi").is_err(), "only in Note to self");
        // Someone else can't put a note-to-self of theirs here.
        let (_dx, x) = person("Mallory");
        let theirs = x.note_to_self().unwrap();
        let tm = x.compose(&theirs.id, "hi").unwrap();
        assert!(phone.merge(&theirs, &tm).is_err());
    }

    #[test]
    fn a_group_reaches_everyone_and_keeps_strangers_out() {
        let ((_da, a), (_db, b), (_dc, c), (_dx, x)) = (person("Ann"), person("Bob"), person("Cy"), person("Mallory"));
        let ids: Vec<String> = [&b, &c].iter().map(|p| p.identity().unwrap().id()).collect();
        let g = a.create_group("Launch", &ids).unwrap();
        a.compose(&g.id, "Ready?").unwrap();
        assert_eq!(a.outbox().len(), 2);
        assert_eq!(carry(&a, &b), 1);
        assert_eq!(a.messages(&g.id)[0].state, "queued", "Cy hasn't got it yet");
        assert_eq!(carry(&a, &c), 1);
        assert_eq!(a.messages(&g.id)[0].state, "sent");
        assert_eq!(b.title(&b.conversations()[0]), "Launch");
        b.compose(&g.id, "Ready").unwrap();
        assert_eq!(carry(&b, &c) + carry(&b, &a), 2);
        assert_eq!(c.messages(&g.id).len(), 2);

        // Mallory knows the group's id but isn't in it: writing to it is refused.
        let fake = Conversation { id: g.id.clone(), group: true, title: "Launch".into(), members: vec![x.identity().unwrap().id(), ids[0].clone()], ..Default::default() };
        x.put_conversation(&fake).unwrap();
        x.compose(&g.id, "Let me in").unwrap();
        let o = x.outbox().remove(0);
        let env = x.envelope_for(&o, &b.identity().unwrap().card()).unwrap();
        assert!(b.receive(&env).is_err());
        assert_eq!(b.messages(&g.id).len(), 2);
    }

    #[test]
    fn blocked_people_and_wrong_conversations_are_refused() {
        let ((_da, a), (_db, b)) = (person("Ann"), person("Bob"));
        let (ida, idb) = (a.identity().unwrap().id(), b.identity().unwrap().id());
        let conv = a.start_direct(&idb).unwrap();
        a.compose(&conv.id, "one").unwrap();
        carry(&a, &b);
        b.set_blocked(&ida, true).unwrap();
        a.compose(&conv.id, "two").unwrap();
        let o = a.outbox().remove(0);
        assert!(b.receive(&a.envelope_for(&o, &b.identity().unwrap().card()).unwrap()).is_err());
        assert_eq!(b.messages(&conv.id).len(), 1);
        b.delete_conversation(&conv.id).unwrap();
        assert!(b.conversations().is_empty() && b.messages(&conv.id).is_empty());
        // A two-person message must name the pair's own conversation.
        let (_dc, c) = person("Cy");
        let me = a.identity().unwrap();
        let p = Payload { conv: random_id(), group: false, title: String::new(), members: vec![], id: random_id(), text: "hi".into(), at: 1 };
        let env = keys::seal(&me, &c.identity().unwrap().card(), &serde_json::to_string(&p).unwrap()).unwrap();
        assert!(c.receive(&env).is_err());
    }
}
