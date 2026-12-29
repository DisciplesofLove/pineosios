//! Chat on the network: a tiny HTTP server on 127.0.0.1 that the libp2p
//! swarm pipes the chat protocol into, finding people by their address, and
//! delivering what is in the outbox.

use crate::{keys, Card, Chat, Contact, Envelope};
use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const MAX_BODY: usize = 200_000;

/// Reads one HTTP request: (method, path, body).
async fn read_request(s: &mut tokio::net::TcpStream) -> Result<(String, String, Vec<u8>)> {
    let mut buf = Vec::new();
    let mut tmp = vec![0u8; 16 * 1024];
    let mut head: Option<(usize, usize)> = None;
    loop {
        if let Some((end, len)) = head {
            if buf.len() >= end + 4 + len {
                break;
            }
        }
        let n = tokio::time::timeout(Duration::from_secs(20), s.read(&mut tmp)).await??;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if head.is_none() {
            match buf.windows(4).position(|w| w == b"\r\n\r\n") {
                Some(end) => {
                    let text = String::from_utf8_lossy(&buf[..end]).to_string();
                    let len = text.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").and_then(|v| v.trim().parse::<usize>().ok())).unwrap_or(0);
                    if len > MAX_BODY {
                        bail!("Request too large");
                    }
                    head = Some((end, len));
                }
                None if buf.len() > 16 * 1024 => bail!("Request too large"),
                None => {}
            }
        }
    }
    let Some((end, len)) = head else { bail!("Incomplete request") };
    if buf.len() < end + 4 + len {
        bail!("Incomplete request");
    }
    let text = String::from_utf8_lossy(&buf[..end]).to_string();
    let mut parts = text.lines().next().unwrap_or("").split_whitespace();
    let (m, p) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("").to_string());
    buf.truncate(end + 4 + len);
    Ok((m, p, buf.split_off(end + 4)))
}

async fn respond(s: &mut tokio::net::TcpStream, status: u16, body: &Value) {
    let text = body.to_string();
    let reason = if status == 200 { "OK" } else { "Error" };
    let _ = s.write_all(format!("HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}", text.len()).as_bytes()).await;
}

/// What this PC says when a message arrives: 200 with a signed receipt, or 400.
fn take_in(chat: &Chat, body: &[u8]) -> (u16, Value) {
    let Ok(v) = serde_json::from_slice::<Value>(body) else { return (400, json!({ "error": "Not a chat message." })) };
    let Ok(env) = serde_json::from_value::<Envelope>(v["envelope"].clone()) else { return (400, json!({ "error": "Not a chat message." })) };
    let Ok(me) = chat.identity() else { return (500, json!({ "error": "Chat isn't set up on this PC." })) };
    // A blocked person gets the same answer as anyone else; their message just isn't kept.
    let blocked = chat.contact(&env.from.id).is_some_and(|c| c.blocked);
    if !blocked {
        match chat.receive(&env) {
            Ok(Some(_)) => {
                // Remember where they said they can be reached, as a first place to try when answering.
                if let (Some(peer), Some(addrs)) = (v["peer"].as_str(), v["addrs"].as_array()) {
                    let addrs: Vec<String> = addrs.iter().filter_map(|a| a.as_str()).filter(|a| a.len() < 200).take(12).map(str::to_string).collect();
                    if peer.len() < 80 {
                        let _ = chat.save_card(&env.from, peer, &addrs);
                    }
                }
            }
            Ok(None) => {}
            Err(e) => return (400, json!({ "error": format!("{e:#}") })),
        }
    } else if keys::open(&me, &env).is_err() {
        return (400, json!({ "error": "Not a chat message." }));
    }
    (200, json!({ "ok": true, "receipt": keys::receipt(&me, &env) }))
}

/// Shows a device that whoever asks for its card already knows the address it
/// answers for. Made for one device only, so asking the wrong one tells it
/// nothing it could use to ask another, nor whose address was meant.
fn asks_for(id: &str, peer: &str) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(format!("joycreate/chat/card/1\n{id}\n{peer}").as_bytes()))
}

/// The card, only for someone who knows this address. Every computer on the
/// public network can reach this protocol, and a card names a person.
fn card_for(chat: &Chat, peer: &str, query: &str) -> (u16, Value) {
    let Ok(me) = chat.identity() else { return (500, json!({ "error": "Chat isn't set up on this PC." })) };
    let asked = query.split('&').find_map(|q| q.strip_prefix("for=")).unwrap_or("");
    if asked != asks_for(&me.id(), peer) {
        return (404, json!({ "error": "Not found" }));
    }
    (200, json!({ "card": me.card() }))
}

/// Serves chat on a free local port; returns the port. `peer` is this
/// device's own id on the network.
pub async fn serve(chat: Arc<Chat>, peer: String) -> Result<u16> {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    tokio::spawn(async move {
        loop {
            let Ok((mut s, _)) = listener.accept().await else { continue };
            let (chat, peer) = (chat.clone(), peer.clone());
            tokio::spawn(async move {
                let Ok((method, path, body)) = read_request(&mut s).await else { return };
                let (status, out) = match (method.as_str(), path.split('?').next().unwrap_or("")) {
                    ("GET", "/card") => card_for(&chat, &peer, path.split_once('?').map_or("", |x| x.1)),
                    ("POST", "/message") => take_in(&chat, &body),
                    _ => (404, json!({ "error": "Not found" })),
                };
                respond(&mut s, status, &out).await;
            });
        }
    });
    Ok(port)
}

fn client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(30)).build()?)
}

/// How often the outbox is looked at (a local check, nothing on the network).
const LOOK: Duration = Duration::from_secs(30);
/// Waiting messages are tried again after this long, then twice as long, up to the second.
const RETRY: (Duration, Duration) = (Duration::from_secs(30), Duration::from_secs(10 * 60));

/// This PC on the chat network.
pub struct Node {
    pub p2p: Arc<joy_p2p::P2p>,
    _served: joy_p2p::Served,
    chat: Arc<Chat>,
    announced: Mutex<joy_p2p::Announced>,
    wake: tokio::sync::Notify,
}

impl Node {
    pub async fn start(chat: Arc<Chat>, opts: Option<joy_p2p::Options>) -> Result<Arc<Node>> {
        let seed = chat.identity()?.p2p_seed;
        let port = serve(chat.clone(), joy_p2p::peer_id_from_seed(&seed)?).await?;
        let p2p = match opts {
            Some(o) => joy_p2p::P2p::start_with(&seed, 1, o).await?,
            None => joy_p2p::P2p::start(&seed, 1, true).await?,
        };
        let served = p2p.serve_protocol(crate::PROTOCOL, port)?;
        let node = Arc::new(Node { p2p, _served: served, chat, announced: Default::default(), wake: tokio::sync::Notify::new() });
        node.announce();
        Ok(node)
    }

    pub fn chat(&self) -> &Arc<Chat> {
        &self.chat
    }

    /// Tells the network where this person's address can be reached. Call
    /// again after the address changes (a wallet was linked).
    pub fn announce(&self) {
        let Ok(id) = self.chat.identity().map(|i| i.id()) else { return };
        let mut was = self.announced.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(old) = was.id.as_ref().filter(|o| **o != id) {
            self.p2p.stop_providing(&crate::topic(old));
        }
        self.p2p.provide(&crate::topic(&id));
        let mut addrs = self.p2p.addresses();
        addrs.sort();
        was.said(&id, addrs);
    }

    /// Announces only when there is a reason to (see [`joy_p2p::Announced::due`]).
    fn announce_if_due(&self) {
        let Ok(id) = self.chat.identity().map(|i| i.id()) else { return };
        let mut addrs = self.p2p.addresses();
        addrs.sort();
        let due = self.announced.lock().unwrap_or_else(|p| p.into_inner()).due(&id, &addrs);
        if due {
            self.announce();
        }
    }

    /// Sends what is waiting now rather than at the next round.
    pub fn nudge(&self) {
        self.wake.notify_one();
    }

    async fn base(&self, peer: &str, addrs: &[String]) -> Result<String> {
        let port = self.p2p.port_for_protocol(peer, addrs, crate::PROTOCOL).await?;
        Ok(format!("http://127.0.0.1:{port}"))
    }

    /// The card of the person at `id`, if that's who `peer` answers for.
    async fn card_at(&self, id: &str, peer: &str, addrs: &[String]) -> Result<Card> {
        let base = self.base(peer, addrs).await?;
        let v: Value = client()?.get(format!("{base}/card?for={}", asks_for(id, peer))).send().await?.json().await?;
        let card: Card = serde_json::from_value(v["card"].clone())?;
        card.verify()?;
        Ok(card)
    }

    /// Looks for a person on the network by their address and keeps their
    /// card. Only a PC whose card proves that address counts.
    pub async fn find(&self, id: &str, wait: Duration) -> Result<Contact> {
        let id = crate::chat_address(id).ok_or_else(|| anyhow!("That isn't a chat address."))?;
        let me = self.p2p.peer_id();
        for (peer, addrs) in self.p2p.providers(&crate::topic(&id), wait).await.into_iter().filter(|(p, _)| *p != me) {
            match self.card_at(&id, &peer, &addrs).await {
                Ok(card) if card.id == id => {
                    self.chat.save_card(&card, &peer, &addrs)?;
                    return self.chat.contact(&id).ok_or_else(|| anyhow!("Couldn't keep the contact."));
                }
                _ => continue,
            }
        }
        // PineOS addition: devices on the same Wi-Fi, without the internet DHT.
        for (peer, addrs) in self.p2p.nearby().into_iter().filter(|(p, _)| *p != me) {
            if let Ok(card) = self.card_at(&id, &peer, &addrs).await {
                if card.id == id {
                    self.chat.save_card(&card, &peer, &addrs)?;
                    return self.chat.contact(&id).ok_or_else(|| anyhow!("Couldn't keep the contact."));
                }
            }
        }
        bail!("Couldn't find them online right now. Messages will wait and go out when you are both on.")
    }

    /// One delivery. `Ok(true)` delivered, `Ok(false)` turned down for good.
    async fn deliver(&self, to: &Contact, env: &Envelope) -> Result<bool> {
        let base = self.base(&to.peer, &to.addrs).await?;
        let body = json!({ "envelope": env, "peer": self.p2p.peer_id(), "addrs": self.p2p.addresses() });
        let r = client()?.post(format!("{base}/message")).json(&body).send().await?;
        let status = r.status();
        let v: Value = r.json().await.unwrap_or(Value::Null);
        if status.is_success() {
            if keys::receipt_ok(&to.card, env, v["receipt"].as_str().unwrap_or("")) {
                return Ok(true);
            }
            bail!("That PC didn't prove it is the right person.");
        }
        if status.as_u16() == 400 {
            return Ok(false);
        }
        bail!("The other PC had a problem.")
    }

    /// Tries to deliver everything in the outbox. Returns (delivered, still waiting).
    pub async fn flush(&self) -> (usize, usize) {
        let mut by_person: HashMap<String, Vec<crate::Owed>> = HashMap::new();
        for o in self.chat.outbox() {
            by_person.entry(o.to.clone()).or_default().push(o);
        }
        let (mut delivered, mut waiting) = (0, 0);
        for (to, owed) in by_person {
            // Where they were last reached first; the network if that fails.
            let mut contact = self.chat.contact(&to).filter(|c| !c.peer.is_empty());
            let mut looked = false;
            if contact.is_none() {
                contact = self.find(&to, Duration::from_secs(6)).await.ok();
                looked = true;
            }
            for (i, o) in owed.iter().enumerate() {
                let Some(c) = contact.clone() else {
                    waiting += owed.len() - i;
                    break;
                };
                let Ok(env) = self.chat.envelope_for(o, &c.card) else {
                    let _ = self.chat.settle(o, false);
                    continue;
                };
                let mut result = self.deliver(&c, &env).await;
                if result.is_err() && !looked {
                    looked = true;
                    contact = self.find(&to, Duration::from_secs(6)).await.ok();
                    if let Some(c2) = contact.clone() {
                        // Their keys may have changed with a new wallet proof: seal again.
                        result = match self.chat.envelope_for(o, &c2.card) {
                            Ok(env2) => self.deliver(&c2, &env2).await,
                            Err(e) => Err(e),
                        };
                    }
                }
                match result {
                    Ok(ok) => {
                        let _ = self.chat.settle(o, ok);
                        delivered += ok as usize;
                    }
                    Err(_) => {
                        waiting += owed.len() - i;
                        break;
                    }
                }
            }
        }
        (delivered, waiting)
    }

    /// Keeps delivering for as long as the app runs.
    pub async fn run(self: Arc<Self>) {
        let mut wait = RETRY.0;
        let mut next = Instant::now();
        let mut had = 0;
        loop {
            self.announce_if_due();
            // Each try can search the whole network for someone who is offline, so
            // tries get further apart until there is something new to send.
            let owed = self.chat.outbox().len();
            if owed > had {
                wait = RETRY.0;
                next = Instant::now();
            }
            had = owed;
            if owed > 0 && Instant::now() >= next {
                let (delivered, waiting) = self.flush().await;
                had = waiting;
                wait = if delivered > 0 { RETRY.0 } else { wait };
                next = Instant::now() + wait;
                wait = (wait * 2).min(RETRY.1);
            }
            if tokio::time::timeout(LOOK, self.wake.notified()).await.is_ok() {
                wait = RETRY.0;
                next = Instant::now();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn person(name: &str) -> (tempfile::TempDir, Arc<Node>) {
        let d = tempfile::tempdir().unwrap();
        let chat = Arc::new(Chat::open(d.path()).unwrap());
        chat.update_identity(|i| {
            i.set_name(name);
            Ok(())
        })
        .unwrap();
        let opts = joy_p2p::Options { bootstrap: false, kad_server: true };
        (d, Node::start(chat, Some(opts)).await.unwrap())
    }

    /// Two PCs in one test: Ann finds Bob by his address, writes, Bob answers
    /// without looking her up, and a message written while Bob can't be
    /// found waits in the outbox.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn two_pcs_chat_over_libp2p() {
        std::env::set_var("JOY_P2P_NO_MDNS", "1");
        let ((_da, ann), (_db, bob)) = (person("Ann").await, person("Bob").await);
        let bob_id = bob.chat.identity().unwrap().id();
        let conv = ann.chat.start_direct(&bob_id).unwrap();

        // Nobody knows where Bob is yet: the message waits.
        ann.chat.compose(&conv.id, "Are you there?").unwrap();
        assert_eq!(ann.flush().await, (0, 1));
        assert_eq!(ann.chat.messages(&conv.id)[0].state, "queued");

        let addr = bob.p2p.loopback_addresses().into_iter().find(|a| a.contains("/tcp/")).unwrap();
        ann.p2p.add_dht_peer(&bob.p2p.peer_id(), &addr).unwrap();
        bob.announce();
        let mut out = (0, 0);
        for _ in 0..15 {
            tokio::time::sleep(Duration::from_secs(1)).await;
            out = ann.flush().await;
            if out.0 == 1 {
                break;
            }
        }
        assert_eq!(out, (1, 0), "the waiting message went out once Bob was found");
        assert_eq!(ann.chat.messages(&conv.id)[0].state, "sent");
        assert_eq!(ann.chat.label(&bob_id), "Bob");
        let got = bob.chat.conversations();
        assert_eq!((got.len(), got[0].last_text.as_str(), bob.chat.title(&got[0]).as_str()), (1, "Are you there?", "Ann"));

        // Bob answers using the address Ann's PC gave with her message.
        bob.chat.compose(&conv.id, "Here!").unwrap();
        assert_eq!(bob.flush().await, (1, 0));
        let texts: Vec<String> = ann.chat.messages(&conv.id).into_iter().map(|m| m.text).collect();
        assert_eq!(texts, vec!["Are you there?", "Here!"]);

        // Bob blocks Ann: her PC still gets a receipt, his keeps nothing new.
        bob.chat.set_blocked(&ann.chat.identity().unwrap().id(), true).unwrap();
        ann.chat.compose(&conv.id, "Hello?").unwrap();
        assert_eq!(ann.flush().await, (1, 0));
        assert_eq!(bob.chat.messages(&conv.id).len(), 2);
    }

    /// A computer that only reached this one, without knowing whose it is,
    /// can't ask it for a name and address.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn a_stranger_gets_no_card() {
        std::env::set_var("JOY_P2P_NO_MDNS", "1");
        let ((_da, ann), (_db, bob)) = (person("Ann").await, person("Bob").await);
        let (bob_id, peer, addrs) = (bob.chat.identity().unwrap().id(), bob.p2p.peer_id(), bob.p2p.loopback_addresses());
        let base = ann.base(&peer, &addrs).await.unwrap();
        let someone = crate::Identity::create("Someone").id();
        let get = |query: String| { let url = format!("{base}/card{query}"); async move { client().unwrap().get(url).send().await.unwrap() } };
        for query in [String::new(), "?for=".into(), format!("?for={bob_id}"), format!("?for={}", asks_for(&someone, &peer)), format!("?for={}", asks_for(&bob_id, &ann.p2p.peer_id()))] {
            let r = get(query.clone()).await;
            assert_eq!(r.status().as_u16(), 404, "{query}");
            let said = r.text().await.unwrap();
            assert!(!said.contains("Bob") && !said.contains(&bob_id), "{said}");
        }
        // Someone who knows the address gets it.
        assert_eq!(ann.card_at(&bob_id, &peer, &addrs).await.unwrap().name, "Bob");
        assert!(ann.card_at(&someone, &peer, &addrs).await.is_err());
    }
}
