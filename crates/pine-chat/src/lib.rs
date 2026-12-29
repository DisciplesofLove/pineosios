//! Messages for PineOS.
//!
//! Joy chats are JoyCreate's own chat (`joy-chat`, vendored): every person
//! has an address (`jc…`, or a wallet `0x…`), messages are sealed so only
//! the people in the conversation can read them, and they go straight from
//! device to device over libp2p (`joy-p2p`): mDNS on the same Wi-Fi, the
//! public DHT to find people anywhere, relays and hole punching through
//! routers. Nothing is stored on a server. A message for someone who is
//! offline waits in the outbox and goes out when both are on. Because it is
//! the same protocol, the phone talks to JoyCreate on any PC.
//!
//! The phone's text messages (SMS) sit in the same list. The system service
//! sends those through the modem: [`Messenger::handle`] answers a send in a
//! text thread with `{"sms": {"to", "body"}}` for it to deliver.
//!
//! Bus service `messages`: `view`, `open {id}`, `back`, `add`, `new {to,
//! title}`, `send {body}`, `me`, `name {name}`, `find {query}`, `delete`,
//! `status`. Joy uses `send_to {to, body}` too. `new` also takes a person's
//! Joy code (see [`person`]), scanned or tapped.

use joy_chat::{chat_address, Chat};
use pine_apps::log::Entry;
use pine_apps::messages::{Bubble, MessagesView, Person, Thread, ThreadRow};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub mod person;
pub mod team;

type R<T> = std::result::Result<T, String>;

#[derive(Default)]
struct Ui {
    open: Option<String>,
    adding: bool,
    showing_me: bool,
    query: String,
    /// Typed in the new message form to find someone to text.
    who: String,
    /// The name of whoever a new text conversation was started with.
    text_name: String,
    /// A picture waiting to go out in a text: (the conversation, its file on the phone).
    attach: Option<(String, String)>,
}

pub struct Messenger {
    chat: Arc<Chat>,
    ui: Mutex<Ui>,
    net: OnceLock<Net>,
    /// Set once the network is being started, so two callers can't start two.
    started: std::sync::atomic::AtomicBool,
    /// Newest incoming message already announced, per conversation (seconds).
    told: Mutex<std::collections::HashMap<String, u64>>,
    /// `<data>/chat`, where `net-error.txt` says why the network is down.
    dir: std::path::PathBuf,
    /// Team Channels spaces this phone joined (None if their store can't open).
    team: Option<Arc<team::Team>>,
    /// How the last look for each person went, by address.
    seen: Arc<Mutex<std::collections::HashMap<String, Seen>>>,
    /// When the conversation on screen was last opened or written in.
    used: Mutex<Option<Instant>>,
}

/// How the last look for someone went.
#[derive(Default, Clone, Copy)]
struct Seen {
    /// Their device last answered.
    answered: Option<Instant>,
    /// The last look ended without an answer.
    missed: Option<Instant>,
    /// Looks in a row without an answer.
    misses: u32,
    looking: bool,
}

/// An answer this recent counts as online.
const FRESH: Duration = Duration::from_secs(5 * 60);
/// A chat left on screen this long stops being looked up.
const IDLE: Duration = Duration::from_secs(15 * 60);

impl Seen {
    fn online(&self) -> bool { self.answered.is_some_and(|t| t.elapsed() < FRESH) }

    /// Time for another look: 5 minutes after an answer, and 5, 10, then 20 minutes after a miss.
    fn due(&self) -> bool {
        if self.looking || self.online() { return false }
        self.missed.is_none_or(|t| t.elapsed() >= FRESH * (1 << self.misses.saturating_sub(1).min(2)))
    }
}

struct Net {
    rt: tokio::runtime::Runtime,
    node: Arc<Mutex<Option<Arc<joy_chat::net::Node>>>>,
    /// The last reason the node couldn't start ("" once it runs).
    error: Arc<Mutex<String>>,
    /// This person's other devices (one address on all of them).
    devices: Arc<Mutex<Option<Arc<joy_chat_sync::Devices>>>>,
    /// How the last device link went (shown on My Joy code).
    linking: Arc<Mutex<String>>,
}

/// One line in `<data>/chat/trace.txt` (readable with adb run-as), so a
/// stuck step on the phone can be found without a debugger. Kept small.
fn trace(dir: &Path, line: &str) {
    use std::io::Write;
    let p = dir.join("trace.txt");
    if std::fs::metadata(&p).map(|m| m.len() > 200_000).unwrap_or(false) {
        let _ = std::fs::rename(&p, dir.join("trace.old.txt"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(f, "{t} {line}");
    }
}

/// Joy Meet's hub on a PC (joycreate-rust `joy_meet::PROTOCOL`).
const MEET_PROTOCOL: &str = "/joycreate/meet/1";
/// Where Report sends a chat (also on the support page).
pub const REPORT_EMAIL: &str = "troston@joymarketplace.io";

static ONE: OnceLock<Messenger> = OnceLock::new();

/// The phone's messenger, kept under `<data>/chat`. The same one for the
/// life of the app (the system service is rebuilt when Joy reconnects).
pub fn get(data_dir: &Path) -> R<&'static Messenger> {
    if let Some(m) = ONE.get() {
        return Ok(m);
    }
    // One caller opens it; others arriving meanwhile wait and get the same one.
    static OPENING: Mutex<()> = Mutex::new(());
    let _g = OPENING.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(m) = ONE.get() {
        return Ok(m);
    }
    let m = Messenger::open(data_dir)?;
    let _ = ONE.set(m);
    let m = ONE.get().unwrap();
    if cfg!(feature = "net") && std::env::var("PINEOS_CHAT_NET").as_deref() != Ok("off") {
        m.go_online();
    }
    Ok(m)
}

fn ms(secs: u64) -> i64 {
    (secs as i64) * 1000
}

fn e(err: impl std::fmt::Display) -> String {
    err.to_string()
}

fn arg<'a>(a: &'a Value, k: &str) -> R<&'a str> {
    a.get(k).and_then(Value::as_str).ok_or_else(|| format!("missing '{k}'"))
}

use pine_apps::log::number_key;

/// Conversations by text in the list, newest first, until you search.
const TEXT_ROWS: usize = 100;
/// Texts shown in an open conversation.
const TEXTS_SHOWN: usize = 200;

/// The text conversation (`Entry::thread`) behind a row's id.
/// A picture file the phone app made for a text (LauncherActivity.kt): nothing else may be attached or shown.
pub fn picked_picture(path: &str) -> bool {
    let p = std::path::Path::new(path);
    p.is_absolute() && !path.contains("..") && p.parent().and_then(|d| d.file_name()).is_some_and(|d| d == "pine-picked")
        && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("textpic-") && n.ends_with(".jpg"))
}

fn text_thread(id: &str) -> Option<String> {
    id.strip_prefix("texts:").map(String::from).or_else(|| id.strip_prefix("sms:").map(number_key))
}

impl Messenger {
    /// Opens (or makes, the first time) this phone's chat keys and messages.
    pub fn open(data_dir: &Path) -> R<Messenger> {
        let chat = Arc::new(Chat::open(data_dir).map_err(e)?);
        // A phone that linked before former addresses were kept has its old
        // keys backed up here: remember that address so nothing waits for it.
        let backup = data_dir.join("chat").join("identity.pre-link.json");
        if let Some(old) = std::fs::read_to_string(&backup).ok().and_then(|t| serde_json::from_str::<joy_chat::Identity>(&t).ok()) {
            let _ = chat.add_former(&old.id());
        }
        // Note to self is always there, even before the first note.
        let _ = chat.note_to_self();
        Ok(Messenger { chat, ui: Mutex::new(Ui::default()), net: OnceLock::new(), started: Default::default(), told: Mutex::new(Default::default()), dir: data_dir.join("chat"), team: team::Team::open(data_dir).ok().map(Arc::new), seen: Default::default(), used: Mutex::new(None) })
    }

    pub fn chat(&self) -> &Arc<Chat> {
        &self.chat
    }

    /// Starts the p2p node on its own threads. It keeps announcing this
    /// address and delivering the outbox for as long as the app runs.
    pub fn go_online(&self) {
        if self.started.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        trace(&self.dir, "go_online: starting");
        let rt = match tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().thread_name("pine-chat").build() {
            Ok(rt) => rt,
            Err(e) => {
                trace(&self.dir, &format!("go_online: no runtime: {e}"));
                self.started.store(false, std::sync::atomic::Ordering::SeqCst);
                return;
            }
        };
        let slot: Arc<Mutex<Option<Arc<joy_chat::net::Node>>>> = Arc::new(Mutex::new(None));
        let error: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
        let (chat, s, err) = (self.chat.clone(), slot.clone(), error.clone());
        let note = self.dir.join("net-error.txt");
        let devices: Arc<Mutex<Option<Arc<joy_chat_sync::Devices>>>> = Arc::new(Mutex::new(None));
        let (devs, data, tdir) = (devices.clone(), self.dir.parent().map(Path::to_path_buf).unwrap_or_default(), self.dir.clone());
        let team = self.team.clone();
        if let Some(t) = team.clone() {
            // What's already on the phone shows before the network is up.
            rt.spawn(async move { t.reload().await });
        }
        rt.spawn(async move {
            // The network can be missing when the app starts: keep trying.
            loop {
                match joy_chat::net::Node::start(chat.clone(), None).await {
                    Ok(node) => {
                        trace(&tdir, &format!("node started, peer {}", node.p2p.peer_id()));
                        err.lock().unwrap().clear();
                        let _ = std::fs::remove_file(&note);
                        *s.lock().unwrap() = Some(node.clone());
                        // Team Channels spaces sync over the same node.
                        if let Some(t) = team.clone() {
                            static ONCE: std::sync::Once = std::sync::Once::new();
                            let p2p = node.p2p.clone();
                            ONCE.call_once(move || { tokio::spawn(t.run(p2p)); });
                        }
                        // Keeps this phone's chats the same as the person's other devices'.
                        match joy_chat_sync::Devices::start(chat.clone(), node.clone(), &data, "phone").await {
                            Ok(d) => {
                                trace(&tdir, "device sync started");
                                *devs.lock().unwrap() = Some(d.clone());
                                tokio::spawn(d.clone().run(std::time::Duration::from_secs(240)));
                                // How syncing with the other devices goes, in the trace.
                                let (d2, t2) = (d.clone(), tdir.clone());
                                tokio::spawn(async move {
                                    let mut last = String::new();
                                    loop {
                                        tokio::time::sleep(std::time::Duration::from_secs(30)).await;
                                        let st = d2.status();
                                        let line = format!("sync: devices {} last {} error {}", st.devices, st.last_sync, st.error);
                                        if line != last {
                                            trace(&t2, &line);
                                            last = line;
                                        }
                                    }
                                });
                            }
                            Err(e) => trace(&tdir, &format!("device sync didn't start: {e:#}")),
                        }
                        node.run().await;
                    }
                    Err(e) => {
                        let text = format!("{e:#}");
                        trace(&tdir, &format!("node didn't start: {text}"));
                        // Readable without the screen (adb run-as), for fixing the phone.
                        let _ = std::fs::write(&note, &text);
                        *err.lock().unwrap() = text;
                        tokio::time::sleep(std::time::Duration::from_secs(20)).await
                    }
                }
            }
        });
        let _ = self.net.set(Net { rt, node: slot, error, devices, linking: Arc::new(Mutex::new(String::new())) });
        trace(&self.dir, "go_online: runtime running");
    }

    /// The name others see in a space.
    fn my_name(&self) -> String {
        let n = self.chat.identity().map(|i| i.name).unwrap_or_default();
        if n.trim().is_empty() { "Joy phone".into() } else { n }
    }

    fn team_read(&self, id: &str) {
        if let (Some(t), Some((topic, channel))) = (&self.team, id.strip_prefix("team:").and_then(team::split_id)) {
            t.mark_read(topic, channel);
        }
    }

    /// Runs a short piece of async work from a bus call: on the network's
    /// threads when they're up, else on a small runtime of its own.
    fn wait<T: Send + 'static>(&self, f: impl std::future::Future<Output = T> + Send + 'static) -> R<T> {
        match self.net.get() {
            Some(net) => Ok(net.rt.block_on(f)),
            None => Ok(tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(e)?.block_on(f)),
        }
    }

    fn node(&self) -> Option<Arc<joy_chat::net::Node>> {
        self.net.get().and_then(|n| n.node.lock().unwrap().clone())
    }

    fn devices(&self) -> Option<Arc<joy_chat_sync::Devices>> {
        self.net.get().and_then(|n| n.devices.lock().unwrap().clone())
    }

    fn nudge(&self) {
        if let Some(n) = self.node() {
            n.nudge();
        }
        if let Some(d) = self.devices() {
            d.nudge();
        }
    }

    /// Looks people up on the network in the background (their cards say
    /// their names and how to reach them), then sends what waits for them.
    fn look_up(&self, ids: Vec<String>) {
        let (Some(net), Some(node)) = (self.net.get(), self.node()) else { return };
        let seen = self.seen.clone();
        for id in &ids { seen.lock().unwrap().entry(id.clone()).or_default().looking = true }
        net.rt.spawn(async move {
            for id in ids {
                let found = tokio::time::timeout(Duration::from_secs(40), node.find(&id, Duration::from_secs(10))).await.is_ok_and(|r| r.is_ok());
                let mut all = seen.lock().unwrap();
                let s = all.entry(id).or_default();
                s.looking = false;
                if found { (s.answered, s.missed, s.misses) = (Some(Instant::now()), None, 0) } else { (s.missed, s.misses) = (Some(Instant::now()), s.misses + 1) }
            }
            node.nudge();
        });
    }

    /// The other person in a one-to-one Joy chat, unless blocked.
    fn person_in(&self, open: Option<&str>) -> Option<String> {
        let c = self.chat.conversation(open?.strip_prefix("chat:")?)?;
        let me = self.address();
        let who = c.members.iter().find(|m| **m != me)?.clone();
        let gone = c.group || self.chat.former().contains(&who) || self.chat.contact(&who).is_some_and(|c| c.blocked);
        (!gone).then_some(who)
    }

    /// Looks for the person whose chat is on screen, when it's time to. Only
    /// that one person, and only while the chat is being used: looking people
    /// up over and over is what runs a battery down.
    fn look_for_them(&self) {
        if !self.used.lock().unwrap().is_some_and(|t| t.elapsed() < IDLE) || self.node().is_none() { return }
        let open = self.ui.lock().unwrap().open.clone();
        let Some(who) = self.person_in(open.as_deref()) else { return };
        if self.seen.lock().unwrap().get(&who).copied().unwrap_or_default().due() { self.look_up(vec![who]) }
    }

    /// "Nearby", "Online" or that messages wait, for the chat on screen.
    fn around(&self, open: Option<&str>) -> String {
        let (Some(who), Some(node)) = (self.person_in(open), self.node()) else { return String::new() };
        let mut s = self.seen.lock().unwrap().get(&who).copied().unwrap_or_default();
        // Something they wrote in the last minutes says it too.
        let wrote = self.chat.messages(&joy_chat::direct_id(&self.address(), &who)).iter().rev().find(|m| m.from == who).map(|m| m.at);
        if wrote.is_some_and(|at| joy_chat::now().saturating_sub(at) < FRESH.as_secs()) { s.answered = Some(Instant::now()) }
        if s.online() {
            let peer = self.chat.contact(&who).map(|c| c.peer).unwrap_or_default();
            return if !peer.is_empty() && node.p2p.nearby().iter().any(|(p, _)| *p == peer) { "Nearby, on this Wi-Fi" } else { "Online" }.into();
        }
        if s.looking { "Looking for them…" } else if s.missed.is_some() { "Not online now. Will send when they're on." } else { "" }.into()
    }

    /// This person's own Joy code.
    fn my_code(&self) -> String { self.chat.identity().ok().and_then(|i| person::code(&i.card())).unwrap_or_default() }

    /// Keeps the person whose Joy code was scanned or tapped, and opens a
    /// chat with them. Nothing is sent to them.
    fn add_person(&self, text: &str) -> R<Value> {
        let card = person::find(text).ok_or("That Joy code is cut off or changed. Ask them to share it again.")?;
        if card.id == self.address() || self.chat.former().contains(&card.id) { return Err("That's your own Joy code. Let someone else scan it to add you.".into()) }
        let known = self.chat.contact(&card.id);
        if let Some(c) = known.as_ref().filter(|c| c.blocked) { return Err(format!("You blocked {}. Unblock them in your chat first.", c.label())) }
        self.chat.save_card(&card, "", &[]).map_err(e)?;
        let conv = self.start(&card.id, "")?;
        self.show(format!("chat:{conv}"));
        let name = self.chat.label(&card.id);
        Ok(json!({ "conversation": conv, "name": name, "toast": if known.is_some() { format!("Here's your chat with {name}.") } else { format!("Added {name}. Say hello!") } }))
    }

    /// Puts a conversation on screen.
    fn show(&self, id: String) {
        *self.used.lock().unwrap() = Some(Instant::now());
        let mut ui = self.ui.lock().unwrap();
        ui.open = Some(id);
        ui.adding = false;
        ui.showing_me = false;
    }

    pub fn address(&self) -> String {
        self.chat.identity().map(|i| i.id()).unwrap_or_default()
    }

    /// New messages since the last call, as (who, text), for notifications.
    pub fn take_new(&self) -> Vec<(String, String)> {
        let mut told = self.told.lock().unwrap();
        let first = told.is_empty();
        let mut out = Vec::new();
        let open = self.ui.lock().unwrap().open.clone();
        for c in self.chat.conversations() {
            let was = told.insert(c.id.clone(), c.last_at).unwrap_or(0);
            if first || c.unread == 0 || c.last_at <= was || open.as_deref() == Some(&format!("chat:{}", c.id)) {
                continue;
            }
            out.push((self.chat.title(&c), c.last_text.clone()));
        }
        out
    }

    fn rows(&self, sms: &[Entry]) -> Vec<ThreadRow> {
        let mut rows: Vec<ThreadRow> = self
            .chat
            .conversations()
            .into_iter()
            .map(|c| {
                let title = self.chat.title(&c);
                ThreadRow { id: format!("chat:{}", c.id), initials: pine_apps::contacts::initials(&title), hue: pine_apps::contacts::hue(&title), title, last: c.last_text.clone(), at: ms(c.last_at), unread: c.unread, group: c.group, joy: true }
            })
            .collect();
        let mut by_number: std::collections::BTreeMap<String, ThreadRow> = Default::default();
        for m in sms.iter().filter(|m| m.kind == "sms") {
            let key = m.thread();
            let group = !m.group.is_empty();
            let id = || if group { format!("texts:{key}") } else { format!("sms:{}", m.number) };
            let row = by_number.entry(key.clone()).or_insert_with(|| ThreadRow { id: id(), group, joy: false, ..Default::default() });
            if m.at >= row.at {
                row.at = m.at;
                row.last = m.body.clone();
                row.id = id();
            }
            row.unread += m.unread as u32;
            let name = if group { &m.title } else { &m.name };
            if row.title.is_empty() || !name.is_empty() {
                row.title = if !name.is_empty() { name.clone() } else if group { m.group.join(", ") } else { m.number.clone() };
            }
        }
        for mut r in by_number.into_values() {
            r.initials = if r.title.chars().any(char::is_alphabetic) { pine_apps::contacts::initials(&r.title) } else { "#".into() };
            r.hue = pine_apps::contacts::hue(&r.title);
            rows.push(r);
        }
        if let Some(t) = &self.team {
            rows.extend(t.rows());
        }
        rows.sort_by(|a, b| b.at.cmp(&a.at));
        // Note to self stays at the top, where it's easy to find.
        if let Some(i) = rows.iter().position(|r| r.id.strip_prefix("chat:").is_some_and(|c| self.chat.is_note_to_self(c))) {
            let mut note = rows.remove(i);
            if note.last.is_empty() {
                note.last = "Lists, reminders, anything. Only you see it.".into();
            }
            rows.insert(0, note);
        }
        rows
    }

    fn thread(&self, id: &str, sms: &[Entry]) -> Option<Thread> {
        if id.starts_with("team:") {
            return self.team.as_ref()?.thread(id);
        }
        if let Some(conv) = id.strip_prefix("chat:") {
            let c = self.chat.conversation(conv)?;
            let me = self.address();
            let title = self.chat.title(&c);
            let others: Vec<String> = c.members.iter().filter(|m| **m != me).cloned().collect();
            let former = self.chat.former();
            let history = !others.is_empty() && others.iter().all(|m| former.contains(m));
            let sub = if others.is_empty() {
                "On your phone and PC".to_string()
            } else if !c.group && history {
                "Your old address. Your devices share one address now, so this chat is kept as history.".to_string()
            } else if c.group {
                others.iter().map(|m| self.chat.label(m)).collect::<Vec<_>>().join(", ")
            } else {
                others.first().cloned().unwrap_or_default()
            };
            let bubbles = self
                .chat
                .messages(conv)
                .into_iter()
                .map(|m| {
                    // Joy's answers in Note to self sit on the other side, labelled.
                    let joy = m.by == "joy";
                    let from = if joy { "Joy".to_string() } else if c.group && m.from != me { self.chat.label(&m.from) } else { String::new() };
                    Bubble { mine: m.from == me && !joy, from, id: m.id, text: m.text, at: ms(m.at), state: m.state, media: vec![] }
                })
                .collect();
            let people = if history { vec![] } else {
                others.iter().map(|m| Person { key: m.clone(), name: self.chat.label(m), blocked: self.chat.contact(m).is_some_and(|c| c.blocked) }).collect()
            };
            return Some(Thread { id: id.into(), title, group: c.group, joy: true, sub, members: c.members.clone(), bubbles, history, elsewhere: String::new(), people });
        }
        let key = text_thread(id)?;
        let mut texts: Vec<&Entry> = sms.iter().filter(|m| m.kind == "sms" && m.thread() == key).collect();
        texts.sort_by_key(|m| m.at);
        texts.drain(..texts.len().saturating_sub(TEXTS_SHOWN));
        let group = id.starts_with("texts:");
        let number = id.split_once(':').map_or("", |x| x.1);
        // Who wrote each one, in a group.
        let from = |m: &Entry| if !group || m.direction == "out" { String::new() } else if m.name.is_empty() { m.number.clone() } else { m.name.clone() };
        let name = |m: &Entry| if group { m.title.clone() } else { m.name.clone() };
        let title = texts.iter().rev().map(|m| name(m)).find(|n| !n.is_empty()).unwrap_or_else(|| number.to_string());
        let elsewhere = if group { "Joy can't answer group texts yet. Your phone's texting app can." } else if number.chars().any(char::is_alphabetic) { "This sender can't be texted from Joy. Your phone's texting app may let you answer." } else { "" };
        let bubbles = texts.iter().map(|m| Bubble { id: m.id.clone(), mine: m.direction == "out", from: from(m), text: if m.media.is_empty() { m.body.clone() } else { pine_apps::log::words_only(&m.body) }, at: m.at, state: if m.direction == "out" { "sent".into() } else { "in".into() }, media: m.media.clone() }).collect();
        Some(Thread { id: id.into(), title, group, joy: false, sub: if group { "Group text".into() } else { number.into() }, members: vec![], bubbles, history: false, elsewhere: elsewhere.into(), people: vec![] })
    }

    /// What's typed to find someone to text, while the new message form is showing.
    pub fn looking_for(&self) -> Option<String> { let ui = self.ui.lock().unwrap(); ui.adding.then(|| ui.who.clone()) }

    /// Opens the text conversation with a number, new or not.
    pub fn open_number(&self, number: &str, name: &str) {
        let mut ui = self.ui.lock().unwrap();
        ui.open = Some(format!("sms:{number}"));
        ui.text_name = name.into();
        ui.adding = false;
        ui.showing_me = false;
    }

    /// The text conversation on screen (`Entry::thread`), if one is.
    pub fn open_text(&self) -> Option<String> { text_thread(self.ui.lock().unwrap().open.as_deref()?) }

    /// Everyone in the text conversation on screen, to open it in the phone's texting app.
    pub fn open_text_people(&self, sms: &[Entry]) -> Vec<String> {
        let Some(key) = self.open_text() else { return vec![] };
        sms.iter().rev().find(|m| m.kind == "sms" && m.thread() == key)
            .map(|m| if m.group.is_empty() { vec![m.number.clone()] } else { m.group.clone() }).unwrap_or_default()
    }

    pub fn view(&self, sms: &[Entry]) -> MessagesView {
        let ui = self.ui.lock().unwrap();
        let mut list = self.rows(sms);
        if !ui.query.is_empty() {
            let q = ui.query.to_lowercase();
            list.retain(|r| r.title.to_lowercase().contains(&q) || r.last.to_lowercase().contains(&q) || r.id.to_lowercase().contains(&q));
        }
        let mut texts = 0;
        list.retain(|r| r.joy || { texts += 1; texts <= TEXT_ROWS });
        let mut open = ui.open.as_deref().and_then(|id| self.thread(id, sms));
        // Nothing written yet: called by the contact it was started with.
        let around = if open.as_ref().is_some_and(|t| t.joy) { self.around(ui.open.as_deref()) } else { String::new() };
        if let Some(t) = open.as_mut().filter(|t| !t.joy && t.bubbles.is_empty() && !ui.text_name.is_empty()) { t.title = ui.text_name.clone() }
        let me = self.chat.identity().ok();
        MessagesView {
            address: me.as_ref().map(|i| i.id()).unwrap_or_default(),
            code: if ui.showing_me { person::scan_text(&self.my_code()) } else { String::new() },
            around,
            name: me.map(|i| i.name).unwrap_or_default(),
            peers: self.node().map(|n| n.p2p.connections()).unwrap_or(0),
            nearby: self.node().map(|n| n.p2p.nearby().len()).unwrap_or(0),
            devices: self.devices().map(|d| d.status().devices).unwrap_or(0),
            synced: self.devices().map(|d| ms(d.status().last_sync)).unwrap_or(0),
            linking: self.net.get().map(|n| n.linking.lock().unwrap().clone()).unwrap_or_default(),
            net_error: match self.net.get() { None => "The p2p network is off.".into(), Some(n) => n.error.lock().unwrap().clone() },
            waiting: self.chat.outbox().len(),
            list,
            open,
            adding: ui.adding,
            showing_me: ui.showing_me,
            who: ui.who.clone(),
            contacts: vec![],
            query: ui.query.clone(),
            phone: false,
            attached: ui.attach.as_ref().is_some_and(|(t, _)| Some(t) == ui.open.as_ref()),
        }
    }

    /// Starts (or finds) a conversation: one address is a chat with that
    /// person, several (comma or space separated) make a group.
    pub fn start(&self, to: &str, title: &str) -> R<String> {
        let addrs: Vec<String> = to.split(|c: char| c == ',' || c.is_whitespace()).filter(|s| !s.is_empty()).map(String::from).collect();
        let conv = match addrs.len() {
            0 => return Err("Paste the other person's chat address first.".into()),
            1 => self.chat.start_direct(&addrs[0]).map_err(e)?,
            _ => self.chat.create_group(title, &addrs).map_err(e)?,
        };
        let me = self.address();
        self.look_up(conv.members.iter().filter(|m| **m != me).cloned().collect());
        Ok(conv.id)
    }

    /// True for this person's Note to self (`chat:<id>` or the bare id).
    pub fn is_note_to_self(&self, id: &str) -> bool {
        self.chat.is_note_to_self(id.strip_prefix("chat:").unwrap_or(id))
    }

    /// Joy's answer in Note to self, after it did what a note asked.
    pub fn joy_note(&self, id: &str, text: &str) -> R<()> {
        self.chat.joy_note(id.strip_prefix("chat:").unwrap_or(id), text).map_err(e)?;
        self.nudge();
        Ok(())
    }

    /// Writes into a Joy chat and sends it as soon as the network allows.
    pub fn send(&self, conv: &str, body: &str) -> R<Value> {
        let m = self.chat.compose(conv, body).map_err(e)?;
        *self.used.lock().unwrap() = Some(Instant::now());
        self.nudge();
        Ok(json!({ "sent": true, "id": m.id, "state": m.state }))
    }

    /// One bus call. `sms` is the phone's text log, for text threads.
    pub fn handle(&self, method: &str, a: &Value, sms: &[Entry]) -> R<Value> {
        match method {
            "view" => {
                // Opening the app starts at the list.
                if a.get("fresh") == Some(&json!(true)) {
                    let mut ui = self.ui.lock().unwrap();
                    ui.open = None;
                    ui.adding = false;
                    ui.showing_me = false;
                }
                // Opening a conversation reads it.
                let open = self.ui.lock().unwrap().open.clone().unwrap_or_default();
                if let Some(conv) = open.strip_prefix("chat:") {
                    self.chat.mark_read(conv);
                }
                self.team_read(&open);
                self.look_for_them();
                Ok(json!(pine_apps::View::Messages(self.view(sms))))
            }
            "open" => {
                let id = arg(a, "id")?.to_string();
                if let Some(conv) = id.strip_prefix("chat:") {
                    self.chat.mark_read(conv);
                }
                self.team_read(&id);
                self.show(id);
                Ok(json!({}))
            }
            "back" => {
                let mut ui = self.ui.lock().unwrap();
                if ui.open.is_some() { ui.open = None } else { ui.adding = false; ui.showing_me = false }
                Ok(json!({}))
            }
            "add" => {
                let mut ui = self.ui.lock().unwrap();
                ui.adding = !ui.adding;
                ui.who.clear();
                ui.showing_me = false;
                Ok(json!({}))
            }
            "me" => {
                let mut ui = self.ui.lock().unwrap();
                ui.showing_me = !ui.showing_me;
                ui.adding = false;
                Ok(json!({ "address": self.address() }))
            }
            "find" => {
                self.ui.lock().unwrap().query = a.get("query").and_then(Value::as_str).unwrap_or("").trim().to_string();
                Ok(json!({}))
            }
            "who" => {
                self.ui.lock().unwrap().who = a.get("query").and_then(Value::as_str).unwrap_or("").trim().to_string();
                Ok(json!({}))
            }
            "name" => {
                let name = arg(a, "name")?.to_string();
                self.chat.update_identity(|i| { i.set_name(&name); Ok(()) }).map_err(e)?;
                // People who look this phone up get the new name.
                if let Some(n) = self.node() { n.announce() }
                Ok(json!({ "name": name }))
            }
            // A Team Channels invite (`joyspace-…`) joins that space.
            "new" | "join_space" if team::Invite::find(a.get("to").or(a.get("invite")).and_then(Value::as_str).unwrap_or("")).is_some() => {
                let inv = team::Invite::find(a.get("to").or(a.get("invite")).and_then(Value::as_str).unwrap_or("")).ok_or("That invite is cut off or mistyped.")?;
                let t = self.team.clone().ok_or("Team Channels couldn't open its storage on this phone.")?;
                self.go_online();
                let me = self.my_name();
                let row = self.wait(async move { t.join(&inv, &me).await })??;
                let mut ui = self.ui.lock().unwrap();
                ui.open = Some(row.clone());
                ui.adding = false;
                ui.showing_me = false;
                Ok(json!({ "space": row, "name": self.thread(&row, &[]).map(|t| t.title).unwrap_or_default() }))
            }
            "join_space" => Err("That isn't a space invite (they start with joyspace-).".into()),
            // Someone's Joy code, scanned, tapped or pasted.
            "new" if person::is_code(a.get("to").and_then(Value::as_str).unwrap_or("")) => self.add_person(arg(a, "to")?),
            "new" => {
                let conv = self.start(arg(a, "to")?, a.get("title").and_then(Value::as_str).unwrap_or(""))?;
                self.show(format!("chat:{conv}"));
                Ok(json!({ "conversation": conv }))
            }
            // A picture the owner picked or took for the text conversation on screen. It goes with Send.
            "attach" => {
                let from = arg(a, "from")?;
                if !picked_picture(from) { return Err("That isn't a picture picked for a text.".into()) }
                let mut ui = self.ui.lock().unwrap();
                let open = ui.open.clone().filter(|o| o.starts_with("sms:")).ok_or("Pictures go in a text conversation. Open one first.")?;
                ui.attach = Some((open, from.to_string()));
                Ok(json!({}))
            }
            "detach" => { self.ui.lock().unwrap().attach = None; Ok(json!({})) }
            "attached" => self.ui.lock().unwrap().attach.as_ref().map(|(_, p)| json!({ "path": p })).ok_or("No picture is waiting.".into()),
            "send" => {
                let open = a.get("id").and_then(Value::as_str).map(String::from).or_else(|| self.ui.lock().unwrap().open.clone()).ok_or("Open a conversation first.")?;
                // The system service sends a picture message through the phone, and takes the picture off once it's on its way.
                let picture = self.ui.lock().unwrap().attach.clone().filter(|(t, _)| *t == open);
                if let (Some((_, path)), Some(("sms", number))) = (picture, open.split_once(':')) {
                    return Ok(json!({ "mms": { "to": number, "body": a["body"].as_str().unwrap_or("").trim(), "path": path } }));
                }
                let body = arg(a, "body")?;
                match open.split_once(':') {
                    Some(("chat", conv)) => self.send(conv, body),
                    Some(("team", rest)) => {
                        let (topic, channel) = team::split_id(rest).ok_or("Open a conversation first.")?;
                        let t = self.team.clone().ok_or("Team Channels couldn't open its storage on this phone.")?;
                        self.go_online();
                        let (topic, channel, body, me) = (topic.to_string(), channel.to_string(), body.to_string(), self.my_name());
                        self.wait(async move { t.send(&topic, &channel, &body, &me).await })?
                    }
                    // The system service sends texts through the modem.
                    Some(("sms", number)) => Ok(json!({ "sms": { "to": number, "body": body } })),
                    _ => Err("Open a conversation first.".into()),
                }
            }
            // For Joy: a chat address (or a contact's nickname) and the words.
            "send_to" => {
                let to = arg(a, "to")?;
                let body = arg(a, "body")?;
                let id = match chat_address(to) {
                    Some(addr) => self.start(&addr, "")?,
                    None => {
                        let t = to.trim().to_lowercase();
                        let c = self.chat.contacts().into_iter().find(|c| c.label().to_lowercase() == t).ok_or_else(|| format!("No chat contact called {to}."))?;
                        self.start(&c.card.id, "")?
                    }
                };
                self.send(&id, body)
            }
            "delete" => {
                let open = self.ui.lock().unwrap().open.take().ok_or("Open a conversation first.")?;
                if let Some(conv) = open.strip_prefix("chat:") {
                    self.chat.delete_conversation(conv).map_err(e)?;
                }
                // Deleting a channel's row leaves its whole space.
                if let (Some(t), Some((topic, _))) = (&self.team, open.strip_prefix("team:").and_then(team::split_id)) {
                    t.leave(topic);
                }
                Ok(json!({}))
            }
            // Block (or unblock) someone: in a chat by address (their messages
            // are no longer kept), in a team channel by name (no longer shown).
            "block" => {
                let blocked = a.get("blocked").and_then(Value::as_bool).unwrap_or(true);
                let who = arg(a, "address")?;
                let name = a.get("name").and_then(Value::as_str).unwrap_or(who).to_string();
                if let Some(id) = a.get("team").and_then(Value::as_str) {
                    self.team.as_ref().ok_or("Team Channels aren't on.")?.block(id, who, blocked)?;
                } else {
                    // Anyone who has written is on file (their signed card), so the block sticks.
                    if self.chat.contact(who).is_none() { return Err(format!("{name} hasn't written to you yet, so there's nothing to block.")) }
                    self.chat.set_blocked(who, blocked).map_err(e)?;
                }
                Ok(json!({ "toast": if blocked { format!("{name} is blocked. You won't see their messages.") } else { format!("{name} is unblocked.") } }))
            }
            // Report a chat to the Joy team: opens an email with what was said.
            "report" => {
                let open = self.ui.lock().unwrap().open.clone().ok_or("Open a conversation first.")?;
                let t = self.thread(&open, &[]).ok_or("That conversation is gone.")?;
                let said: Vec<String> = t.bubbles.iter().rev().filter(|b| !b.mine).take(20).collect::<Vec<_>>().into_iter().rev()
                    .map(|b| format!("{}: {}", if b.from.is_empty() { t.title.clone() } else { b.from.clone() }, b.text)).collect();
                let who: Vec<String> = t.people.iter().map(|p| if p.key == p.name { p.name.clone() } else { format!("{} ({})", p.name, p.key) }).collect();
                let body = format!(
                    "I'm reporting this Joy chat.\n\nWhat's wrong (please tell us):\n\n\nChat: {}\nPeople: {}\nMy address: {}\n\nRecent messages from them:\n{}\n",
                    t.title, who.join(", "), self.address(), if said.is_empty() { "(none)".to_string() } else { said.join("\n") });
                Ok(json!({ "email_out": { "to": REPORT_EMAIL, "subject": format!("Report: {}", t.title), "body": body } }))
            }
            // This person's other device hands its address to this one.
            // It runs in the background (it can take a minute to reach the
            // other device) and My Joy code says how it went.
            "link" => {
                let link = arg(a, "link")?.trim().to_string();
                // Scanning the same computer's code again: already one address, nothing to do.
                if joy_chat_sync::Link::parse(&link).is_some_and(|l| !l.id.is_empty() && l.id == self.address()) {
                    return Ok(json!({ "linking": false, "same": true, "toast": "Messages already syncs with that computer." }));
                }
                let net = self.net.get().ok_or("The p2p network is off.")?;
                let d = self.devices().ok_or("Messages is still connecting. Try again in a moment.")?;
                let (note, dir) = (net.linking.clone(), self.dir.clone());
                *note.lock().unwrap() = "Linking with your other device...".into();
                trace(&dir, "link: started");
                net.rt.spawn(async move {
                    let r = match tokio::time::timeout(std::time::Duration::from_secs(90), d.join(&link)).await {
                        Ok(Ok(id)) => Ok(id),
                        Ok(Err(e)) => Err(format!("{e:#}")),
                        Err(_) => Err("Couldn't reach the other device in time. Check both are online, then make a new link.".to_string()),
                    };
                    trace(&dir, &format!("link: {r:?}"));
                    *note.lock().unwrap() = match r {
                        Ok(id) => format!("This phone now uses your address {id}. Your chats show up here as they sync."),
                        Err(e) => format!("Linking didn't work: {e}"),
                    };
                });
                Ok(json!({ "linking": true, "toast": "Linking with your other device. This can take up to a minute." }))
            }
            // A Joy Meet invite (`joymeet-…`): reach the host's PC over the
            // peer-to-peer network and answer the meeting's page, on a port of
            // this phone. The phone's web view joins with camera and mic; the
            // video and sound then go straight between the people in the call.
            "meet" => {
                use base64::Engine;
                let text = arg(a, "invite")?;
                let word = text.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_'))
                    .find(|w| w.starts_with("joymeet-")).ok_or("That isn't a Joy Meet invite (they start with joymeet-).")?;
                let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(&word["joymeet-".len()..]).map_err(|_| "That invite is cut off or mistyped.".to_string())?;
                let inv: Value = serde_json::from_slice(&raw).map_err(|_| "That invite is cut off or mistyped.".to_string())?;
                let s = |k: &str| inv[k].as_str().unwrap_or("").to_string();
                let (peer, room, key, title) = (s("p"), s("r"), s("k"), s("t"));
                let ok_part = |x: &str| !x.is_empty() && x.len() < 200 && x.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
                if peer.is_empty() || !ok_part(&room) || !ok_part(&key) { return Err("That invite is cut off or mistyped.".into()) }
                let addrs: Vec<String> = inv["a"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
                self.go_online();
                let (Some(net), Some(node)) = (self.net.get(), self.node()) else { return Err("Joy is still getting on the peer-to-peer network. Try again in a moment.".into()) };
                let port = net.rt.block_on(async {
                    tokio::time::timeout(std::time::Duration::from_secs(40), node.p2p.port_for_protocol(&peer, &addrs, MEET_PROTOCOL)).await
                }).map_err(|_| "I couldn't reach the meeting's host in time. Check their JoyCreate is open.".to_string())?
                    .map_err(|e| format!("I couldn't reach the meeting's host. {e:#}"))?;
                Ok(json!({ "url": format!("http://127.0.0.1:{port}/meet/g/{room}/{key}"), "title": if title.is_empty() { "Joy Meet".to_string() } else { title } }))
            }
            // A link for this person's next device (opens the share sheet).
            "offer" => {
                let d = self.devices().ok_or("Messages is still connecting. Try again in a moment.")?;
                let link = d.offer().map_err(e)?;
                Ok(json!({ "share_out": format!("Only open this on your own device: it gives that device your chat address. Paste it in JoyCreate Chat > Link a device, or in Joy on a phone, Messages > My Joy code. Works once, for 15 minutes.\n{link}") }))
            }
            // Share sheet text (the app opens the phone's share sheet).
            "share" => Ok(json!({ "share_out": a.get("text").and_then(Value::as_str).map(String::from).unwrap_or_else(|| format!("Add me on Joy: {}", person::link(&self.my_code()))) })),
            "status" => Ok(json!({
                "address": self.address(),
                "online": self.node().is_some(),
                "peers": self.node().map(|n| n.p2p.connections()).unwrap_or(0),
                "nearby": self.node().map(|n| n.p2p.nearby().len()).unwrap_or(0),
                "addresses": self.node().map(|n| n.p2p.addresses()).unwrap_or_default(),
                "waiting": self.chat.outbox().len(),
                "unread": self.chat.unread(),
                // Conversations with something new (Joy chats and team
                // channels), for the phone's alerts and its icon badge.
                "news": self.rows(&[]).into_iter().filter(|r| r.unread > 0).map(|r| json!({ "id": r.id, "title": r.title, "last": r.last, "at": r.at, "unread": r.unread })).collect::<Vec<_>>(),
                "devices": self.devices().map(|d| d.status().devices).unwrap_or(0),
                "synced": self.devices().map(|d| d.status().last_sync).unwrap_or(0),
                "sync_error": self.devices().map(|d| d.status().error).unwrap_or_default(),
                "linking": self.net.get().map(|n| n.linking.lock().unwrap().clone()).unwrap_or_default(),
            })),
            m => Err(format!("Messages can't '{m}'")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sms(n: &str, dir: &str, body: &str, at: i64, name: &str) -> Entry {
        Entry { id: format!("{n}{at}"), kind: "sms".into(), direction: dir.into(), number: n.into(), name: name.into(), body: body.into(), at, ..Default::default() }
    }

    #[test]
    fn texts_and_joy_chats_in_one_list() {
        let d = tempfile::tempdir().unwrap();
        let m = Messenger::open(d.path()).unwrap();
        let log = vec![sms("+1 555 010 0001", "in", "Dinner at 7?", 1_000, "Mom"), sms("5550100001", "out", "Yes!", 2_000, ""), sms("+15550100002", "in", "hi", 500, "")];
        let v = m.view(&log);
        assert!(v.address.starts_with("jc"));
        // Note to self, and texts grouped by number.
        assert_eq!(v.list.len(), 3, "texts grouped by number");
        assert!(v.list.iter().any(|r| r.title == "Note to self" && r.joy));
        assert_eq!(v.list[0].title, "Note to self", "Note to self stays at the top");
        let mom = v.list.iter().find(|r| !r.joy && r.title == "Mom").unwrap();
        assert_eq!(mom.last.as_str(), "Yes!");

        // A Joy chat with someone by address; it waits until they are found.
        let other = joy_chat::Identity::create("Ann").id();
        m.handle("new", &json!({ "to": other }), &log).unwrap();
        m.handle("send", &json!({ "body": "Hello Ann" }), &log).unwrap();
        let v = m.view(&log);
        let t = v.open.clone().unwrap();
        assert!(t.joy && !t.group);
        assert_eq!((t.bubbles.len(), t.bubbles[0].mine, t.bubbles[0].state.as_str()), (1, true, "queued"));
        assert_eq!(v.waiting, 1);
        assert_eq!(v.list.len(), 4);

        // A text thread: send goes back to the system service for the modem.
        m.handle("open", &json!({ "id": "sms:+1 555 010 0001" }), &log).unwrap();
        let r = m.handle("send", &json!({ "body": "On my way" }), &log).unwrap();
        assert_eq!(r["sms"]["to"], "+1 555 010 0001");
        let t = m.view(&log).open.unwrap();
        assert_eq!(t.bubbles.iter().map(|b| b.text.as_str()).collect::<Vec<_>>(), vec!["Dinner at 7?", "Yes!"]);

        // A group text: one row, who wrote each, answered in the phone's texting app.
        let family = |from: &str, name: &str, dir: &str, body: &str, at| Entry { group: vec!["+15550100001".into(), "+15550100003".into()], title: "Mom, Sam".into(), unread: dir == "in", ..sms(from, dir, body, at, name) };
        let log = [log, vec![family("+15550100003", "Sam", "in", "Pizza?", 3_000), family("", "", "out", "Yes", 4_000)]].concat();
        let v = m.view(&log);
        let row = v.list.iter().find(|r| r.title == "Mom, Sam").unwrap();
        assert_eq!((row.group, row.joy, row.last.as_str(), row.unread), (true, false, "Yes", 1));
        assert!(v.list.iter().any(|r| r.title == "Mom" && !r.group), "Mom's own texts stay apart");
        m.handle("open", &json!({ "id": row.id }), &log).unwrap();
        let t = m.view(&log).open.unwrap();
        assert_eq!(t.bubbles.iter().map(|b| (b.from.as_str(), b.mine)).collect::<Vec<_>>(), vec![("Sam", false), ("", true)]);
        assert!(!t.elsewhere.is_empty());
        assert_eq!(m.open_text_people(&log).len(), 2);
        assert!(m.handle("send", &json!({ "body": "hi" }), &log).is_err(), "nothing goes to a group as separate texts");

        // Several addresses make a group.
        let b = joy_chat::Identity::create("Bob").id();
        m.handle("new", &json!({ "to": format!("{other}, {b}"), "title": "Family" }), &log).unwrap();
        let t = m.view(&log).open.unwrap();
        assert!(t.group);
        assert_eq!(t.title, "Family");
        assert!(m.handle("new", &json!({ "to": "not-an-address" }), &log).is_err());
    }

    #[test]
    fn a_joy_code_opens_a_chat_by_name() {
        let (da, db) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (a, b) = (Messenger::open(da.path()).unwrap(), Messenger::open(db.path()).unwrap());
        b.handle("name", &json!({ "name": "Bob" }), &[]).unwrap();
        // Bob's phone shows its code; it isn't worked out when it isn't on screen.
        assert!(b.view(&[]).code.is_empty());
        b.handle("me", &json!({}), &[]).unwrap();
        let shown = b.view(&[]).code;
        let link = b.handle("share", &json!({}), &[]).unwrap()["share_out"].as_str().unwrap().to_string();
        assert!(!shown.is_empty() && link.contains("https://"));

        // Scanned: the chat is Bob's by name, though he was never online. Nothing goes out.
        let r = a.handle("new", &json!({ "to": shown }), &[]).unwrap();
        assert_eq!((r["name"].as_str(), r["toast"].as_str()), (Some("Bob"), Some("Added Bob. Say hello!")));
        let v = a.view(&[]);
        assert_eq!((v.open.unwrap().title.as_str(), v.waiting, v.around.as_str()), ("Bob", 0, ""));
        // The link leads to the same chat.
        let again = a.handle("new", &json!({ "to": link }), &[]).unwrap();
        assert_eq!(again["conversation"], r["conversation"]);

        // My own code, a broken one, and someone I blocked.
        a.handle("me", &json!({}), &[]).unwrap();
        let mine = a.view(&[]).code;
        assert!(a.handle("new", &json!({ "to": mine }), &[]).unwrap_err().contains("your own"));
        assert!(a.handle("new", &json!({ "to": &shown[..80] }), &[]).unwrap_err().contains("cut off"));
        a.handle("block", &json!({ "address": b.address() }), &[]).unwrap();
        assert!(a.handle("new", &json!({ "to": shown }), &[]).unwrap_err().contains("blocked"));
    }

    #[test]
    fn looks_for_someone_are_spaced_out() {
        let ago = |m: u64| Instant::now().checked_sub(Duration::from_secs(m * 60));
        assert!(Seen::default().due(), "never looked");
        assert!(!Seen { looking: true, ..Default::default() }.due());
        assert!(!Seen { answered: ago(1), ..Default::default() }.due() && Seen { answered: ago(6), ..Default::default() }.due());
        for (misses, minutes) in [(1, 5), (2, 10), (3, 20), (9, 20)] {
            assert!(!Seen { missed: ago(minutes - 1), misses, ..Default::default() }.due(), "{misses} misses");
            assert!(Seen { missed: ago(minutes + 1), misses, ..Default::default() }.due(), "{misses} misses");
        }
    }
}

#[cfg(all(test, feature = "net"))]
mod net_tests {
    use super::*;

    /// Two phones on the same network find each other (mDNS) and chat, no
    /// server. Needs a network that passes multicast, so it's opt-in:
    /// `cargo test -p pine-chat -- --ignored`.
    #[test]
    #[ignore]
    fn two_phones_chat_on_the_same_wifi() {
        let (da, db) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (a, b) = (Messenger::open(da.path()).unwrap(), Messenger::open(db.path()).unwrap());
        b.handle("name", &json!({ "name": "Bob" }), &[]).unwrap();
        a.go_online();
        b.go_online();
        let conv = a.start(&b.address(), "").unwrap();
        a.send(&conv, "hello over p2p").unwrap();
        let mut got = false;
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_secs(1));
            a.nudge();
            if b.chat.messages(&conv).iter().any(|m| m.text == "hello over p2p") { got = true; break }
        }
        assert!(got, "Bob's phone got the message");
        assert_eq!(a.chat.messages(&conv)[0].state, "sent");
        assert_eq!(a.chat.label(&b.address()), "Bob");
        a.handle("open", &json!({ "id": format!("chat:{conv}") }), &[]).unwrap();
        a.handle("view", &json!({}), &[]).unwrap();
        for _ in 0..60 {
            if a.view(&[]).around.starts_with("Nearby") { break }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        assert_eq!(a.view(&[]).around, "Nearby, on this Wi-Fi");
    }

    #[test]
    #[ignore]
    fn a_phone_links_to_a_pc_through_the_app() {
        let (da, db) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (pc, phone) = (Messenger::open(da.path()).unwrap(), Messenger::open(db.path()).unwrap());
        pc.go_online();
        phone.go_online();
        let mut link = String::new();
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_secs(1));
            if let Ok(v) = pc.handle("offer", &json!({}), &[]) { link = v["share_out"].as_str().unwrap().lines().last().unwrap().to_string(); break }
        }
        assert!(link.starts_with("joylink-"), "pc made a link");
        for _ in 0..30 {
            std::thread::sleep(std::time::Duration::from_secs(1));
            if phone.devices().is_some() { break }
        }
        let t = std::time::Instant::now();
        let r = phone.handle("link", &json!({ "link": link }), &[]);
        assert!(t.elapsed() < std::time::Duration::from_secs(2), "link answers at once: {r:?}");
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_secs(1));
            if phone.address() == pc.address() { break }
        }
        eprintln!("linked after {:?}: {}", t.elapsed(), phone.handle("status", &json!({}), &[]).unwrap());
        assert_eq!(phone.address(), pc.address());
    }
}
