//! Keeps the connection to chosen peers (this person's other devices) open
//! while nothing is being sent, so a message reaches them at once. Every
//! other connection closes after a short quiet time.

use std::collections::HashSet;
use std::convert::Infallible;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use libp2p::core::{transport::PortUse, upgrade::DeniedUpgrade, Endpoint};
use libp2p::swarm::handler::ConnectionEvent;
use libp2p::swarm::{
    ConnectionDenied, ConnectionHandler, ConnectionHandlerEvent, ConnectionId, FromSwarm, NetworkBehaviour, SubstreamProtocol, THandler, THandlerInEvent, THandlerOutEvent, ToSwarm,
};
use libp2p::{Multiaddr, PeerId};

/// How often a connection that isn't kept looks whether it has gone quiet. A
/// QUIC connection doesn't notice by itself that its last stream ended: it
/// would stay open until the next ping. This is only a timer here, nothing is sent.
const LOOK: Duration = Duration::from_secs(5);

pub type Kept = Arc<Mutex<HashSet<PeerId>>>;

pub struct Behaviour(pub Kept);

pub struct Handler {
    peer: PeerId,
    kept: Kept,
    look: Option<Pin<Box<tokio::time::Sleep>>>,
}

impl NetworkBehaviour for Behaviour {
    type ConnectionHandler = Handler;
    type ToSwarm = ();

    fn handle_established_inbound_connection(&mut self, _: ConnectionId, peer: PeerId, _: &Multiaddr, _: &Multiaddr) -> Result<THandler<Self>, ConnectionDenied> {
        Ok(Handler { peer, kept: self.0.clone(), look: None })
    }

    fn handle_established_outbound_connection(&mut self, _: ConnectionId, peer: PeerId, _: &Multiaddr, _: Endpoint, _: PortUse) -> Result<THandler<Self>, ConnectionDenied> {
        Ok(Handler { peer, kept: self.0.clone(), look: None })
    }

    fn on_swarm_event(&mut self, _: FromSwarm) {}

    fn on_connection_handler_event(&mut self, _: PeerId, _: ConnectionId, event: THandlerOutEvent<Self>) {
        let _ = event;
    }

    fn poll(&mut self, _: &mut Context<'_>) -> Poll<ToSwarm<Self::ToSwarm, THandlerInEvent<Self>>> {
        Poll::Pending
    }
}

impl ConnectionHandler for Handler {
    type FromBehaviour = Infallible;
    type ToBehaviour = ();
    type InboundProtocol = DeniedUpgrade;
    type OutboundProtocol = DeniedUpgrade;
    type InboundOpenInfo = ();
    type OutboundOpenInfo = ();

    fn listen_protocol(&self) -> SubstreamProtocol<Self::InboundProtocol> {
        SubstreamProtocol::new(DeniedUpgrade, ())
    }

    fn connection_keep_alive(&self) -> bool {
        self.kept.lock().unwrap().contains(&self.peer)
    }

    fn on_behaviour_event(&mut self, event: Self::FromBehaviour) {
        let _ = event;
    }

    fn poll(&mut self, cx: &mut Context<'_>) -> Poll<ConnectionHandlerEvent<Self::OutboundProtocol, (), Self::ToBehaviour>> {
        if self.connection_keep_alive() {
            self.look = None;
            return Poll::Pending;
        }
        // Being polled is enough: the connection then checks its streams again.
        let look = self.look.get_or_insert_with(|| Box::pin(tokio::time::sleep(LOOK)));
        while look.as_mut().poll(cx).is_ready() {
            look.set(tokio::time::sleep(LOOK));
        }
        Poll::Pending
    }

    fn on_connection_event(&mut self, _: ConnectionEvent<Self::InboundProtocol, Self::OutboundProtocol>) {}
}
