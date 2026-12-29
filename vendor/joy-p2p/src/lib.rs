//! Internet links between Rust PCs over libp2p, all in Rust: TCP and QUIC,
//! Noise encryption, Kademlia on the public IPFS network to find each other,
//! mDNS on the home network, a relay client and hole punching (DCUtR) to
//! get through home routers. Like the hyperdht links (`joy_cluster::tunnel`),
//! it carries the cluster's own signed HTTP: connections on the
//! `/joycreate/cluster/1` protocol are piped into this PC's cluster port, and
//! each remote PC gets a local 127.0.0.1 port. Requests stay signed with the
//! cluster secret, so reaching a PC's peer id alone gets nothing.
//!
//! This network doesn't reach Electron PCs; the hyperdht helper does that.
//!
//! The public Joy AI network rides the same swarm: a PC [`P2p::provide`]s a
//! topic (a Kademlia provider record), finds the others with
//! [`P2p::providers`], and serves each joined area's public HTTP on its own
//! stream protocol ([`P2p::serve_protocol`], [`P2p::port_for_protocol`]).

mod keep;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use base64::Engine as _;
use futures::StreamExt;
use libp2p::identity::Keypair;
use libp2p::kad::{self, store::MemoryStore};
use libp2p::swarm::{NetworkBehaviour, SwarmEvent};
use libp2p::{dcutr, identify, mdns, noise, ping, relay, tcp, yamux, Multiaddr, PeerId, StreamProtocol, Swarm};
use sha2::{Digest, Sha256};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_util::compat::FuturesAsyncReadCompatExt;

/// Relays to hold a reservation with (enough to stay reachable, few enough to be polite).
const MAX_RELAYS: usize = 3;

/// A connection nothing uses closes after this long. A lookup on the public
/// network talks to dozens of strangers' computers; keeping each of them
/// open for minutes adds up to hundreds, which wears a phone's battery down.
/// Relays holding a reservation and [`P2p::keep`]'s peers stay connected.
const IDLE_CLOSE: Duration = Duration::from_secs(30);
/// How many computers of the DHT to remember, to start searches from.
const ENOUGH_PEERS: usize = 60;
/// How often an open connection is checked.
const PING_EVERY: Duration = Duration::from_secs(60);
/// With no relay: the first wait before looking for one again, and the longest.
const RELAY_RETRY: (Duration, Duration) = (Duration::from_secs(5 * 60), Duration::from_secs(60 * 60));

pub const PROTOCOL: StreamProtocol = StreamProtocol::new("/joycreate/cluster/1");

/// Public IPFS bootstrap peers, used only to find other Joy Create PCs.
const BOOTSTRAP: &[&str] = &[
    "/dnsaddr/bootstrap.libp2p.io/p2p/QmNnooDu7bfjPFoTZYxMNLWUQJyrVwtbZg5gBMjTezGAJN",
    "/dnsaddr/bootstrap.libp2p.io/p2p/QmQCU2EcMqAqQPR2i9bChDtGNJchTbq5TbXJJ16u19uLTa",
    "/dnsaddr/bootstrap.libp2p.io/p2p/QmbLHAnMoJPWSCR5Zhtx6BHJX9KiKNN6tpvbUcqanj75Nb",
    "/dnsaddr/bootstrap.libp2p.io/p2p/QmcZf59bWwK5XFi76CZX8cbJ4BhTzzA3gU1ZjYZcYW3dwt",
    "/ip4/104.131.131.82/tcp/4001/p2p/QmaCpDMGvV2BGHeYERUEnRQAwe3N8SzbUtfsmvsqQLuvuJ",
];

#[derive(NetworkBehaviour)]
struct Behaviour {
    relay: relay::client::Behaviour,
    dcutr: dcutr::Behaviour,
    identify: identify::Behaviour,
    ping: ping::Behaviour,
    kad: kad::Behaviour<MemoryStore>,
    mdns: mdns::tokio::Behaviour,
    stream: libp2p_stream::Behaviour,
    keep: keep::Behaviour,
}

enum Command {
    /// Dial unless connected; answers once the dial is under way.
    Dial(PeerId, Vec<Multiaddr>, tokio::sync::oneshot::Sender<()>),
    Find(PeerId),
    Provide(kad::RecordKey),
    StopProviding(kad::RecordKey),
    Providers(kad::RecordKey, tokio::sync::oneshot::Sender<Vec<(PeerId, Vec<Multiaddr>)>>),
    AddKadPeer(PeerId, Multiaddr),
}

/// The DHT key for a 32-byte topic: a sha2-256 multihash, so IPFS DHT
/// servers keep provider records for it.
pub fn topic_key(topic: &[u8; 32]) -> kad::RecordKey {
    let mut k = vec![0x12, 0x20];
    k.extend_from_slice(topic);
    kad::RecordKey::new(&k)
}

/// Options for [`P2p::start_with`].
#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// Join the public IPFS DHT (off keeps it to the home network, for tests).
    pub bootstrap: bool,
    /// Answer DHT queries (tests run one such node; PCs stay clients).
    pub kad_server: bool,
}

/// The network forgets an address after a day or two: say it again well before.
const ANNOUNCE_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// Right after starting, the network may not be joined yet: say it again.
const ANNOUNCE_AGAIN: Duration = Duration::from_secs(60);
/// Addresses can change several times while a phone switches networks.
const ANNOUNCE_GAP: Duration = Duration::from_secs(5 * 60);

/// What was last told to the network, and when.
#[derive(Default)]
pub struct Announced {
    pub id: Option<String>,
    addrs: Vec<String>,
    at: Option<Instant>,
    times: u32,
}

impl Announced {
    /// Announcing asks dozens of computers to remember this address, so it is
    /// done when something changed, and now and then so it isn't forgotten.
    pub fn due(&self, id: &str, addrs: &[String]) -> bool {
        self.due_at(id, addrs, Instant::now())
    }

    /// It was announced just now.
    pub fn said(&mut self, id: &str, addrs: Vec<String>) {
        *self = Announced { id: Some(id.to_string()), addrs, at: Some(Instant::now()), times: self.times + 1 };
    }

    fn due_at(&self, id: &str, addrs: &[String], now: Instant) -> bool {
        let Some(at) = self.at else { return true };
        let since = now.saturating_duration_since(at);
        self.id.as_deref() != Some(id)
            || since >= ANNOUNCE_EVERY
            || (self.times < 2 && since >= ANNOUNCE_AGAIN)
            || (since >= ANNOUNCE_GAP && self.addrs != addrs)
    }
}

/// When to search the public network for people already known: at first, when
/// they can't be reached where they were (less and less often while that
/// lasts), and now and then for anyone new.
#[derive(Debug)]
pub struct Search {
    next: Option<Instant>,
    wait: Duration,
    reached: bool,
}

impl Search {
    const FIRST: Duration = Duration::from_secs(60);
    const LONGEST: Duration = Duration::from_secs(30 * 60);
    /// Someone new searches for the others when they start, so this is only a backstop.
    const ANYONE_NEW: Duration = Duration::from_secs(6 * 60 * 60);

    /// Search now? `reached`: someone was reached without searching.
    pub fn due(&mut self, reached: bool) -> bool {
        self.due_at(reached, Instant::now())
    }

    fn due_at(&mut self, reached: bool, now: Instant) -> bool {
        // They came back by themselves: no need to look for them any more.
        if reached && !self.reached && self.next.is_some() {
            self.done_at(true, now);
        }
        // They were there last time and aren't now: look at once.
        (self.reached && !reached) || self.next.is_none_or(|n| now >= n)
    }

    /// A search was made. `reached`: someone could be reached, with or without it.
    pub fn done(&mut self, reached: bool) {
        self.done_at(reached, Instant::now())
    }

    fn done_at(&mut self, reached: bool, now: Instant) {
        self.reached = reached;
        if reached {
            self.wait = Self::FIRST;
            self.next = Some(now + Self::ANYONE_NEW);
        } else {
            self.next = Some(now + self.wait);
            self.wait = (self.wait * 2).min(Self::LONGEST);
        }
    }
}

impl Default for Search {
    fn default() -> Self {
        Search { next: None, wait: Self::FIRST, reached: false }
    }
}

pub struct P2p {
    peer_id: PeerId,
    control: libp2p_stream::Control,
    commands: mpsc::UnboundedSender<Command>,
    addrs: Arc<Mutex<Vec<Multiaddr>>>,
    ports: Mutex<HashMap<(PeerId, String), u16>>,
    connected: Arc<std::sync::atomic::AtomicUsize>,
    /// PineOS addition: peers mDNS found on the same network.
    nearby: Arc<Mutex<HashMap<PeerId, Vec<Multiaddr>>>>,
    /// The newest addresses given for each peer.
    hints: Arc<Mutex<HashMap<PeerId, Vec<Multiaddr>>>>,
    /// Peers whose connection stays open while idle.
    kept: keep::Kept,
    /// Everyone connected now.
    open: Arc<Mutex<std::collections::HashSet<PeerId>>>,
    /// Where the peers this side called answered, while connected.
    called: Arc<Mutex<HashMap<PeerId, Multiaddr>>>,
    /// DHT searches and announcements made so far.
    searches: std::sync::atomic::AtomicUsize,
    _task: tokio::task::JoinHandle<()>,
}

/// The libp2p key pair for a PC's internet seed (a different key from the
/// hyperdht one: separate domain).
pub fn keypair_from_seed(seed_hex: &str) -> Result<Keypair> {
    let seed = hex::decode(seed_hex).context("seed must be hex")?;
    if seed.len() != 32 {
        bail!("seed must be 32 bytes");
    }
    let mut h = Sha256::new();
    h.update(b"joycreate/p2p/v1");
    h.update(&seed);
    let bytes: [u8; 32] = h.finalize().into();
    Ok(Keypair::ed25519_from_bytes(bytes)?)
}

/// Signs `message` with the PC's p2p key (the key behind its peer id).
/// Returns the signature as hex. Used for things a PC vouches for, like
/// hire receipts: anyone who knows the peer id can check it.
pub fn sign_with_seed(seed_hex: &str, message: &[u8]) -> Result<String> {
    Ok(hex::encode(keypair_from_seed(seed_hex)?.sign(message)?))
}

/// The peer id the seed's key has.
pub fn peer_id_from_seed(seed_hex: &str) -> Result<String> {
    Ok(keypair_from_seed(seed_hex)?.public().to_peer_id().to_string())
}

/// Checks a [`sign_with_seed`] signature against a peer id alone: Ed25519
/// peer ids carry their public key inside, so nothing else is needed.
pub fn verify_peer_signature(peer_id: &str, message: &[u8], signature_hex: &str) -> Result<()> {
    let peer: PeerId = peer_id.parse().map_err(|e| anyhow!("Not a peer id: {e}"))?;
    let mh = peer.as_ref();
    if mh.code() != 0x00 {
        bail!("This peer id doesn't carry its key (only Ed25519 ids can be checked offline)");
    }
    let key = libp2p::identity::PublicKey::try_decode_protobuf(mh.digest()).map_err(|e| anyhow!("Bad key in peer id: {e}"))?;
    let sig = hex::decode(signature_hex.trim_start_matches("0x")).context("signature must be hex")?;
    if !key.verify(message, &sig) {
        bail!("The signature doesn't match");
    }
    Ok(())
}

impl P2p {
    /// Start: listen on TCP and QUIC, join the DHT, and pipe incoming
    /// cluster streams to `local_port`. `bootstrap: false` keeps it on the
    /// home network (tests).
    pub async fn start(seed_hex: &str, local_port: u16, bootstrap: bool) -> Result<Arc<P2p>> {
        Self::start_with(seed_hex, local_port, Options { bootstrap, kad_server: false }).await
    }

    pub async fn start_with(seed_hex: &str, local_port: u16, opts: Options) -> Result<Arc<P2p>> {
        let bootstrap = opts.bootstrap;
        let key = keypair_from_seed(seed_hex)?;
        let peer_id = key.public().to_peer_id();
        let kept = keep::Kept::default();
        let keeping = kept.clone();
        let swarm = libp2p::SwarmBuilder::with_existing_identity(key)
            .with_tokio()
            .with_tcp(tcp::Config::default(), noise::Config::new, yamux::Config::default)?
            .with_quic();
        // PineOS addition: Android and iOS have no /etc/resolv.conf, so `with_dns()`
        // (which reads the system's DNS settings) fails there. Use public DNS.
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let swarm = swarm.with_dns_config(libp2p::dns::ResolverConfig::udp_and_tcp(&hickory_resolver::config::CLOUDFLARE), libp2p::dns::ResolverOpts::default());
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        let swarm = swarm.with_dns()?;
        let mut swarm: Swarm<Behaviour> = swarm
            .with_relay_client(noise::Config::new, yamux::Config::default)?
            .with_behaviour(|key, relay| {
                let id = key.public().to_peer_id();
                let mut table = kad::Config::new(kad::PROTOCOL_NAME);
                // Refreshing the table meets hundreds of computers over several minutes.
                // It is only there for searches, and those start from the bootstrap peers
                // too, so an idle phone leaves it be.
                table.set_periodic_bootstrap_interval(None);
                // By default everyone met goes in the table, and for each one the
                // computer it would replace is called too. A client needs only enough
                // to start a search from (see ENOUGH_PEERS).
                if !opts.kad_server { table.set_kbucket_inserts(kad::BucketInserts::Manual); }
                let mut kad = kad::Behaviour::with_config(id, MemoryStore::new(id), table);
                kad.set_mode(Some(if opts.kad_server { kad::Mode::Server } else { kad::Mode::Client }));
                Ok(Behaviour {
                    relay,
                    dcutr: dcutr::Behaviour::new(id),
                    identify: identify::Behaviour::new(identify::Config::new("/joycreate/1.0.0".into(), key.public())),
                    ping: ping::Behaviour::new(ping::Config::new().with_interval(PING_EVERY)),
                    kad,
                    mdns: mdns::tokio::Behaviour::new(mdns::Config::default(), id)?,
                    stream: libp2p_stream::Behaviour::new(),
                    keep: keep::Behaviour(keeping),
                })
            })
            .map_err(|e| anyhow!("{e}"))?
            .with_swarm_config(|c| c.with_idle_connection_timeout(IDLE_CLOSE))
            .build();
        swarm.listen_on("/ip4/0.0.0.0/tcp/0".parse()?)?;
        swarm.listen_on("/ip4/0.0.0.0/udp/0/quic-v1".parse()?)?;
        if bootstrap {
            for a in BOOTSTRAP {
                let addr: Multiaddr = a.parse()?;
                if let Some(libp2p::multiaddr::Protocol::P2p(p)) = addr.iter().last() {
                    swarm.behaviour_mut().kad.add_address(&p, addr.clone());
                }
                let _ = swarm.dial(addr);
            }
            let _ = swarm.behaviour_mut().kad.bootstrap();
        }

        // Incoming cluster streams go to this PC's own cluster port.
        let mut control = swarm.behaviour().stream.new_control();
        let mut incoming = control.accept(PROTOCOL).map_err(|_| anyhow!("protocol already registered"))?;
        tokio::spawn(async move {
            while let Some((_, stream)) = incoming.next().await {
                tokio::spawn(async move {
                    if let Ok(mut local) = TcpStream::connect(("127.0.0.1", local_port)).await {
                        let mut remote = stream.compat();
                        let _ = tokio::io::copy_bidirectional(&mut remote, &mut local).await;
                    }
                });
            }
        });

        let addrs: Arc<Mutex<Vec<Multiaddr>>> = Arc::new(Mutex::new(Vec::new()));
        let (tx, mut rx) = mpsc::unbounded_channel::<Command>();
        let known = addrs.clone();
        let connected = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let conn = connected.clone();
        let reserved = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let held = reserved.clone();
        let relays_tried = Arc::new(Mutex::new(std::collections::HashSet::<PeerId>::new()));
        type Found = (Vec<(PeerId, Vec<Multiaddr>)>, tokio::sync::oneshot::Sender<Vec<(PeerId, Vec<Multiaddr>)>>);
        let mut provider_queries: HashMap<kad::QueryId, Found> = HashMap::new();
        let mut known_addrs: HashMap<PeerId, Vec<Multiaddr>> = HashMap::new();
        let nearby: Arc<Mutex<HashMap<PeerId, Vec<Multiaddr>>>> = Arc::new(Mutex::new(HashMap::new()));
        let near = nearby.clone();
        let called: Arc<Mutex<HashMap<PeerId, Multiaddr>>> = Default::default();
        let calls = called.clone();
        let open: Arc<Mutex<std::collections::HashSet<PeerId>>> = Default::default();
        let opened = open.clone();
        let task = tokio::spawn(async move {
            let mut last_dialed: HashMap<PeerId, Vec<Multiaddr>> = HashMap::new();
            // Relay reservations asked for: listener -> (relay, accepted).
            let mut asked: HashMap<libp2p::core::transport::ListenerId, (PeerId, bool)> = HashMap::new();
            let mut relay_wait = RELAY_RETRY.0;
            let mut relay_next = Instant::now() + relay_wait;
            let mut tick = tokio::time::interval(Duration::from_secs(60));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                tokio::select! {
                    // No relay (none had room, or the phone changed networks): meet
                    // the network again now and then, so friends can still reach us.
                    _ = tick.tick(), if bootstrap => {
                        if reserved.load(std::sync::atomic::Ordering::Relaxed) == 0 && Instant::now() >= relay_next {
                            relays_tried.lock().unwrap().clear();
                            // One search somewhere new meets enough computers to find a relay.
                            know_bootstrap(&mut swarm);
                            swarm.behaviour_mut().kad.get_closest_peers(PeerId::random());
                            relay_next = Instant::now() + relay_wait;
                            relay_wait = (relay_wait * 2).min(RELAY_RETRY.1);
                        }
                    }
                    cmd = rx.recv() => match cmd {
                        Some(Command::Dial(peer, list, started)) => {
                            // The addresses we were given, and any the network told us.
                            // New addresses for a PC are tried at once, even while its old
                            // ones are still being tried (a dead address can take a while to
                            // give up, and would hold the new ones back each time).
                            let newer = !list.is_empty() && last_dialed.insert(peer, list.clone()).is_some_and(|before| before != list);
                            let when = if newer { libp2p::swarm::dial_opts::PeerCondition::Disconnected } else { libp2p::swarm::dial_opts::PeerCondition::DisconnectedAndNotDialing };
                            let opts = libp2p::swarm::dial_opts::DialOpts::peer_id(peer).condition(when).addresses(list).extend_addresses_through_behaviour().build();
                            let _ = swarm.dial(opts);
                            let _ = started.send(());
                        }
                        Some(Command::Find(peer)) => {
                            if bootstrap { know_bootstrap(&mut swarm) }
                            swarm.behaviour_mut().kad.get_closest_peers(peer);
                        }
                        Some(Command::Provide(key)) => {
                            if bootstrap { know_bootstrap(&mut swarm) }
                            let _ = swarm.behaviour_mut().kad.start_providing(key);
                        }
                        Some(Command::StopProviding(key)) => {
                            swarm.behaviour_mut().kad.stop_providing(&key);
                        }
                        Some(Command::Providers(key, tx)) => {
                            if bootstrap { know_bootstrap(&mut swarm) }
                            let q = swarm.behaviour_mut().kad.get_providers(key);
                            provider_queries.insert(q, (Vec::new(), tx));
                        }
                        Some(Command::AddKadPeer(peer, addr)) => {
                            swarm.behaviour_mut().kad.add_address(&peer, addr.clone());
                            let _ = swarm.dial(addr);
                        }
                        None => break,
                    },
                    ev = swarm.select_next_some() => match ev {
                        SwarmEvent::NewListenAddr { address, .. } => push(&known, address),
                        SwarmEvent::Behaviour(BehaviourEvent::Relay(relay::client::Event::ReservationReqAccepted { renewal: false, relay_peer_id, .. })) => {
                            if let Some(r) = asked.values_mut().find(|r| r.0 == relay_peer_id) { r.1 = true }
                            relay_wait = RELAY_RETRY.0;
                            held.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        }
                        SwarmEvent::OutgoingConnectionError { error, .. } if std::env::var_os("JOY_P2P_DEBUG").is_some() => {
                            eprintln!("joy-p2p: dial failed: {error:?}");
                        }
                        SwarmEvent::ConnectionEstablished { peer_id, endpoint, .. } => {
                            if std::env::var_os("JOY_P2P_DEBUG").is_some() {
                                eprintln!("joy-p2p: connected to {peer_id} via {}", endpoint.get_remote_address());
                            }
                            opened.lock().unwrap().insert(peer_id);
                            if endpoint.is_dialer() {
                                calls.lock().unwrap().insert(peer_id, endpoint.get_remote_address().clone());
                            }
                            conn.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        }
                        SwarmEvent::ConnectionClosed { peer_id, num_established, .. } => {
                            if num_established == 0 {
                                opened.lock().unwrap().remove(&peer_id);
                                calls.lock().unwrap().remove(&peer_id);
                            }
                            let _ = conn.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                        }
                        SwarmEvent::ExpiredListenAddr { address, .. } => known.lock().unwrap().retain(|a| *a != address),
                        SwarmEvent::ListenerClosed { listener_id, addresses, .. } => {
                            known.lock().unwrap().retain(|a| !addresses.contains(a));
                            if let Some((_, true)) = asked.remove(&listener_id) {
                                // Lost a relay: look for another soon when it was the last.
                                held.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                                relay_next = Instant::now() + Duration::from_secs(30);
                            }
                        }
                        // A connection that stopped answering (the phone changed networks)
                        // would otherwise look open for many minutes.
                        SwarmEvent::Behaviour(BehaviourEvent::Ping(ping::Event { connection, result: Err(ping::Failure::Timeout), .. })) => {
                            let _ = swarm.close_connection(connection);
                        }
                        SwarmEvent::ExternalAddrConfirmed { address } => push(&known, address),
                        SwarmEvent::Behaviour(BehaviourEvent::Kad(kad::Event::OutboundQueryProgressed { id, result: kad::QueryResult::GetProviders(r), step, .. })) => {
                            let done = match r {
                                Ok(kad::GetProvidersOk::FoundProviders { providers, .. }) => {
                                    if let Some((list, _)) = provider_queries.get_mut(&id) {
                                        for p in providers {
                                            if p != *swarm.local_peer_id() && !list.iter().any(|(x, _)| *x == p) {
                                                list.push((p, known_addrs.get(&p).cloned().unwrap_or_default()));
                                            }
                                        }
                                    }
                                    step.last
                                }
                                _ => true,
                            };
                            if done {
                                if let Some((list, tx)) = provider_queries.remove(&id) {
                                    let _ = tx.send(list);
                                }
                            }
                        }
                        SwarmEvent::Behaviour(BehaviourEvent::Kad(kad::Event::RoutablePeer { peer, address })) => {
                            let kad = &mut swarm.behaviour_mut().kad;
                            if !opts.kad_server && kad.kbuckets().map(|b| b.num_entries()).sum::<usize>() < ENOUGH_PEERS {
                                kad.add_address(&peer, address);
                            }
                        }
                        SwarmEvent::Behaviour(BehaviourEvent::Kad(kad::Event::RoutingUpdated { peer, addresses, .. })) => {
                            known_addrs.insert(peer, addresses.into_vec());
                        }
                        SwarmEvent::Behaviour(BehaviourEvent::Mdns(mdns::Event::Discovered(list))) if std::env::var_os("JOY_P2P_NO_MDNS").is_none() => {
                            for (p, a) in list {
                                {
                                    let mut n = near.lock().unwrap();
                                    let e = n.entry(p).or_default();
                                    if !e.contains(&a) && e.len() < 12 { e.push(a.clone()) }
                                }
                                swarm.add_peer_address(p, a.clone());
                                swarm.behaviour_mut().kad.add_address(&p, a);
                            }
                        }
                        SwarmEvent::Behaviour(BehaviourEvent::Identify(identify::Event::Received { peer_id, info, .. })) => {
                            // Our address as the other side sees it helps the other PC reach us.
                            swarm.add_external_address(info.observed_addr.clone());
                            // A peer that relays: ask it for a reservation so PCs behind routers can reach us.
                            let mut tried = relays_tried.lock().unwrap();
                            let held = reserved.load(std::sync::atomic::Ordering::Relaxed);
                            if held < MAX_RELAYS && tried.len() < 30 && info.protocols.iter().any(|p| p.as_ref() == "/libp2p/circuit/relay/0.2.0/hop") && tried.insert(peer_id) {
                                for a in info.listen_addrs.iter().filter(|a| !is_private(a)).take(1) {
                                    let circuit = a.clone().with(libp2p::multiaddr::Protocol::P2p(peer_id)).with(libp2p::multiaddr::Protocol::P2pCircuit);
                                    if let Ok(id) = swarm.listen_on(circuit) { asked.insert(id, (peer_id, false)); }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        });
        // Give the listeners a moment to report their addresses.
        for _ in 0..50 {
            if !addrs.lock().unwrap().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Ok(Arc::new(P2p { peer_id, control, commands: tx, addrs, ports: Mutex::new(HashMap::new()), connected, nearby, hints: Default::default(), kept, open, called, searches: Default::default(), _task: task }))
    }

    /// Peers on the same network (found by mDNS), with their addresses.
    /// PineOS addition: lets two devices at home find each other without
    /// the internet DHT.
    pub fn nearby(&self) -> Vec<(String, Vec<String>)> {
        self.nearby.lock().unwrap().iter().map(|(p, a)| (p.to_string(), a.iter().map(|x| x.to_string()).collect())).collect()
    }

    /// Open connections to other libp2p nodes (DHT peers, PCs, relays).
    pub fn connections(&self) -> usize {
        self.connected.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// Keeps the connection to these peers open while nothing is sent, in
    /// place of the ones named before.
    pub fn keep(&self, peers: &[String]) {
        *self.kept.lock().unwrap() = peers.iter().filter_map(|p| p.parse().ok()).collect();
    }

    /// Keeps the connection to this peer open too.
    pub fn keep_too(&self, peer: &str) {
        if let Ok(p) = peer.parse() {
            self.kept.lock().unwrap().insert(p);
        }
    }

    /// Is one of the kept peers no longer connected?
    pub fn lost_one(&self) -> bool {
        let open = self.open.lock().unwrap();
        self.kept.lock().unwrap().iter().any(|p| !open.contains(p))
    }

    /// Where a peer this side called answered, while it is connected.
    pub fn reached_at(&self, peer: &str) -> Option<String> {
        self.called.lock().unwrap().get(&peer.parse().ok()?).map(|a| a.to_string())
    }

    /// DHT searches and announcements made so far. Each one talks to dozens
    /// of computers, so an idle phone should hardly make any.
    pub fn searches(&self) -> usize {
        self.searches.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn searched(&self) {
        self.searches.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn peer_id(&self) -> String {
        self.peer_id.to_string()
    }

    /// Addresses other PCs can try for this one: relayed ones first (they
    /// work through home routers), then direct TCP/QUIC ones. Only this PC's
    /// own addresses, and only kinds this transport can dial.
    pub fn addresses(&self) -> Vec<String> {
        let me = self.peer_id.to_string();
        let mut relayed = Vec::new();
        let mut direct = Vec::new();
        for a in self.addrs.lock().unwrap().iter() {
            let s = a.to_string();
            if s.contains("/0.0.0.0/") || s.contains("webrtc") || s.contains("webtransport") || s.contains("/wss") || s.contains("/ws/") {
                continue;
            }
            if s.contains("/p2p-circuit") {
                if s.ends_with(&format!("/p2p/{me}")) || !s.contains(&me) {
                    relayed.push(s);
                }
            } else if !s.contains("/p2p/") {
                direct.push(s);
            }
        }
        // Enough to be reachable; short enough to paste.
        relayed.truncate(3);
        direct.truncate(3);
        relayed.into_iter().chain(direct).collect()
    }

    /// This PC's loopback addresses (for PCs on the same machine, and tests).
    pub fn loopback_addresses(&self) -> Vec<String> {
        self.addrs.lock().unwrap().iter().map(|a| a.to_string()).filter(|a| a.contains("/127.0.0.1/")).collect()
    }

    /// A 127.0.0.1 port that reaches `peer` over libp2p, trying `addrs` first.
    pub async fn port_for(&self, peer: &str, addrs: &[String]) -> Result<u16> {
        self.port_for_protocol(peer, addrs, PROTOCOL.as_ref()).await
    }

    /// Like [`P2p::port_for`], for another stream protocol (a public area's).
    pub async fn port_for_protocol(&self, peer: &str, addrs: &[String], protocol: &str) -> Result<u16> {
        let peer: PeerId = peer.parse().context("not a peer id")?;
        let proto = StreamProtocol::try_from_owned(protocol.to_string()).map_err(|e| anyhow!("bad protocol: {e}"))?;
        let id = (peer, protocol.to_string());
        // Idle connections close, so make sure of one each time, before a stream
        // is opened (which only knows addresses the DHT has).
        let list: Vec<Multiaddr> = addrs.iter().filter_map(|a| a.parse().ok()).collect();
        if !list.is_empty() {
            self.hints.lock().unwrap().insert(peer, list.clone());
        }
        let (tx, started) = tokio::sync::oneshot::channel();
        let _ = self.commands.send(Command::Dial(peer, list, tx));
        let _ = started.await;
        if let Some(p) = self.ports.lock().unwrap().get(&id) {
            return Ok(*p);
        }
        if addrs.is_empty() {
            self.searched();
            let _ = self.commands.send(Command::Find(peer));
        }
        let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
        let port = listener.local_addr()?.port();
        let control = self.control.clone();
        let commands = self.commands.clone();
        let hints = self.hints.clone();
        tokio::spawn(async move {
            while let Ok((mut local, _)) = listener.accept().await {
                let mut control = control.clone();
                let proto = proto.clone();
                let commands = commands.clone();
                let list = hints.lock().unwrap().get(&peer).cloned().unwrap_or_default();
                tokio::spawn(async move {
                    // Someone may keep using this port long after asking for it, and
                    // the connection closed meanwhile if it was quiet: open it again.
                    let (tx, started) = tokio::sync::oneshot::channel();
                    let _ = commands.send(Command::Dial(peer, list, tx));
                    let _ = started.await;
                    if let Ok(stream) = control.open_stream(peer, proto).await {
                        let mut remote = stream.compat();
                        let _ = tokio::io::copy_bidirectional(&mut local, &mut remote).await;
                    }
                });
            }
        });
        self.ports.lock().unwrap().insert(id, port);
        Ok(port)
    }

    /// Pipe incoming streams on `protocol` into 127.0.0.1:`port` until the
    /// returned handle is dropped.
    pub fn serve_protocol(&self, protocol: &str, port: u16) -> Result<Served> {
        let proto = StreamProtocol::try_from_owned(protocol.to_string()).map_err(|e| anyhow!("bad protocol: {e}"))?;
        let mut control = self.control.clone();
        let mut incoming = control.accept(proto).map_err(|_| anyhow!("{protocol} is already served"))?;
        let task = tokio::spawn(async move {
            while let Some((_, stream)) = incoming.next().await {
                tokio::spawn(async move {
                    if let Ok(mut local) = TcpStream::connect(("127.0.0.1", port)).await {
                        let mut remote = stream.compat();
                        let _ = tokio::io::copy_bidirectional(&mut remote, &mut local).await;
                    }
                });
            }
        });
        Ok(Served(task))
    }

    /// Say on the DHT that this PC is on `topic` (Kademlia republishes it).
    pub fn provide(&self, topic: &[u8; 32]) {
        self.searched();
        let _ = self.commands.send(Command::Provide(topic_key(topic)));
    }

    pub fn stop_providing(&self, topic: &[u8; 32]) {
        let _ = self.commands.send(Command::StopProviding(topic_key(topic)));
    }

    /// Other PCs on `topic`, with the addresses this PC knows for them.
    pub async fn providers(&self, topic: &[u8; 32], timeout: Duration) -> Vec<(String, Vec<String>)> {
        self.searched();
        let (tx, rx) = tokio::sync::oneshot::channel();
        let _ = self.commands.send(Command::Providers(topic_key(topic), tx));
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(list)) => list.into_iter().map(|(p, a)| (p.to_string(), a.iter().map(|x| x.to_string()).collect())).collect(),
            _ => Vec::new(),
        }
    }

    /// Add a known DHT node (tests and a PC's own other nodes).
    pub fn add_dht_peer(&self, peer: &str, addr: &str) -> Result<()> {
        let _ = self.commands.send(Command::AddKadPeer(peer.parse().context("not a peer id")?, addr.parse()?));
        Ok(())
    }
}

/// A protocol being served; dropping it stops answering (and frees the protocol).
pub struct Served(tokio::task::JoinHandle<()>);

impl Drop for Served {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Makes sure searches have somewhere to start, however long ago the table was
/// filled (computers that stopped answering drop out of it).
fn know_bootstrap(swarm: &mut Swarm<Behaviour>) {
    for a in BOOTSTRAP.iter().filter_map(|a| a.parse::<Multiaddr>().ok()) {
        if let Some(libp2p::multiaddr::Protocol::P2p(p)) = a.iter().last() {
            swarm.behaviour_mut().kad.add_address(&p, a.clone());
        }
    }
}

fn push(list: &Mutex<Vec<Multiaddr>>, a: Multiaddr) {
    let mut l = list.lock().unwrap();
    if !l.contains(&a) {
        l.push(a);
    }
}

fn is_private(a: &Multiaddr) -> bool {
    a.iter().any(|p| match p {
        libp2p::multiaddr::Protocol::Ip4(ip) => ip.is_private() || ip.is_loopback() || ip.is_link_local(),
        libp2p::multiaddr::Protocol::Ip6(ip) => ip.is_loopback(),
        _ => false,
    })
}

/// "joyp-" + base64url(JSON {peer, addrs, code}): a Rust-to-Rust invite.
pub fn make_invite(peer: &str, addrs: &[String], code: &str) -> String {
    let body = serde_json::json!({ "p": peer, "a": addrs, "c": code }).to_string();
    format!("joyp-{}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(body))
}

pub fn parse_invite(text: &str) -> Option<(String, Vec<String>, String)> {
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(text.trim().strip_prefix("joyp-")?).ok()?;
    let v: serde_json::Value = serde_json::from_slice(&raw).ok()?;
    let code = v["c"].as_str()?.to_string();
    if code.len() != 6 || !code.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let addrs = v["a"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    Some((v["p"].as_str()?.to_string(), addrs, code))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn announces_when_something_changed_not_all_the_time() {
        let t = Instant::now();
        let home = vec!["/ip4/192.168.1.5/tcp/1".to_string()];
        let away = vec!["/ip4/10.0.0.9/tcp/1".to_string()];
        assert!(Announced::default().due_at("me", &home, t));
        let said = |times| Announced { id: Some("me".into()), addrs: home.clone(), at: Some(t), times };
        assert!(!said(1).due_at("me", &home, t + Duration::from_secs(30)));
        assert!(said(1).due_at("me", &home, t + ANNOUNCE_AGAIN), "once more after starting");
        assert!(!said(2).due_at("me", &home, t + Duration::from_secs(3 * 60 * 60)));
        assert!(said(2).due_at("me", &home, t + ANNOUNCE_EVERY));
        assert!(said(2).due_at("new me", &home, t + Duration::from_secs(30)), "a linked address at once");
        assert!(!said(2).due_at("me", &away, t + Duration::from_secs(30)));
        assert!(said(2).due_at("me", &away, t + ANNOUNCE_GAP), "a new network soon");
    }

    #[test]
    fn searches_less_and_less_while_nobody_answers() {
        let t = Instant::now();
        let min = |n: u64| t + Duration::from_secs(n * 60);
        let mut s = Search::default();
        assert!(s.due_at(true, t), "once at the start");
        s.done_at(true, t);
        assert!(!s.due_at(true, min(359)), "not while they answer");
        assert!(s.due_at(true, min(360)), "now and then for a new device");
        assert!(s.due_at(false, min(5)), "at once when they stop answering");
        s.done_at(false, min(5));
        assert!(!s.due_at(false, t + Duration::from_secs(359)) && s.due_at(false, min(6)));
        for _ in 0..9 { s.done_at(false, min(6)); }
        assert!(!s.due_at(false, min(35)) && s.due_at(false, min(36)), "at most every half hour");
        assert!(!s.due_at(true, min(37)) && !s.due_at(true, min(396)) && s.due_at(true, min(397)), "they came back by themselves");
    }

    #[test]
    fn invites_and_keys() {
        let inv = make_invite("12D3KooWabc", &["/ip4/1.2.3.4/tcp/5".into()], "012345");
        assert_eq!(parse_invite(&inv), Some(("12D3KooWabc".into(), vec!["/ip4/1.2.3.4/tcp/5".into()], "012345".into())));
        let seed = "11".repeat(32);
        assert_eq!(keypair_from_seed(&seed).unwrap().public().to_peer_id(), keypair_from_seed(&seed).unwrap().public().to_peer_id());
        let peer = peer_id_from_seed(&seed).unwrap();
        let sig = sign_with_seed(&seed, b"hello").unwrap();
        verify_peer_signature(&peer, b"hello", &sig).unwrap();
        assert!(verify_peer_signature(&peer, b"hellp", &sig).is_err(), "other bytes fail");
        assert!(verify_peer_signature(&peer_id_from_seed(&"22".repeat(32)).unwrap(), b"hello", &sig).is_err(), "other peer fails");
    }

    /// Two PCs on one machine: B reaches A's local "cluster" over libp2p.
    #[tokio::test]
    async fn pipes_streams_to_the_local_port() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let echo = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
        let echo_port = echo.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = echo.accept().await {
                tokio::spawn(async move {
                    let mut buf = [0u8; 5];
                    if s.read_exact(&mut buf).await.is_ok() {
                        let _ = s.write_all(b"pong:").await;
                        let _ = s.write_all(&buf).await;
                    }
                });
            }
        });
        let a = P2p::start(&"aa".repeat(32), echo_port, false).await.unwrap();
        let b = P2p::start(&"bb".repeat(32), 1, false).await.unwrap();
        let addrs = a.loopback_addresses();
        assert!(!addrs.is_empty(), "{:?}", a.addresses());
        let port = b.port_for(&a.peer_id(), &addrs).await.unwrap();
        let mut c = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        c.write_all(b"hello").await.unwrap();
        let mut out = [0u8; 10];
        tokio::time::timeout(Duration::from_secs(20), c.read_exact(&mut out)).await.unwrap().unwrap();
        assert_eq!(&out, b"pong:hello");
    }

    /// A quiet connection closes by itself, a kept one doesn't, and the next
    /// message opens a closed one again.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn quiet_connections_close_and_come_back() {
        std::env::set_var("JOY_P2P_NO_MDNS", "1");
        async fn echo(p: &P2p) -> Served {
            let l = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
            let port = l.local_addr().unwrap().port();
            tokio::spawn(async move {
                while let Ok((mut s, _)) = l.accept().await {
                    tokio::spawn(async move {
                        let (mut r, mut w) = s.split();
                        let _ = tokio::io::copy(&mut r, &mut w).await;
                    });
                }
            });
            p.serve_protocol("/test/echo/1", port).unwrap()
        }
        async fn say(from: &P2p, to: &P2p, over: &str) -> u16 {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let addrs: Vec<String> = to.loopback_addresses().into_iter().filter(|a| a.contains(over)).collect();
            let port = from.port_for_protocol(&to.peer_id(), &addrs, "/test/echo/1").await.unwrap();
            let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
            s.write_all(b"hi").await.unwrap();
            let mut b = [0; 2];
            tokio::time::timeout(Duration::from_secs(10), s.read_exact(&mut b)).await.expect("answered in time").unwrap();
            assert_eq!(&b, b"hi");
            port
        }
        let opts = || Options { bootstrap: false, kad_server: false };
        let me = P2p::start_with(&"a1".repeat(32), 1, opts()).await.unwrap();
        let friend = P2p::start_with(&"b2".repeat(32), 1, opts()).await.unwrap();
        let mine = P2p::start_with(&"c3".repeat(32), 1, opts()).await.unwrap();
        // QUIC connections don't notice by themselves that they went quiet (see keep.rs).
        let other = P2p::start_with(&"d4".repeat(32), 1, opts()).await.unwrap();
        let (_a, _b, _c) = (echo(&friend).await, echo(&mine).await, echo(&other).await);
        let port = say(&me, &friend, "/tcp/").await;
        say(&me, &other, "/quic").await;
        say(&me, &mine, "/tcp/").await;
        // Either side may close a quiet connection, so both keep it.
        me.keep(&[mine.peer_id()]);
        mine.keep(&[me.peer_id()]);
        assert!(!me.lost_one(), "connected to the one it keeps");
        tokio::time::sleep(IDLE_CLOSE + Duration::from_secs(15)).await;
        assert!(me.reached_at(&friend.peer_id()).is_none(), "the quiet one closed");
        assert!(me.reached_at(&other.peer_id()).is_none(), "the quiet one over QUIC closed too");
        assert!(me.reached_at(&mine.peer_id()).is_some(), "the kept one is still open");
        // A port kept from before reaches the friend again without asking anew.
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        s.write_all(b"yo").await.unwrap();
        let mut b = [0; 2];
        tokio::time::timeout(Duration::from_secs(10), s.read_exact(&mut b)).await.expect("reached again").unwrap();
        say(&me, &friend, "/tcp/").await;
        say(&me, &mine, "/tcp/").await;
        drop(mine);
        for _ in 0..50 {
            if me.lost_one() { return }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("noticed that the kept one went away");
    }
}
