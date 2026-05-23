//! In-memory transport for tests.
//!
//! No encoding, no actual network. Two `LoopbackEndpoint`s share an
//! `Arc<LoopbackFabric>`; each endpoint's `poll` drains messages addressed to
//! it. Per-channel ordering for `ReliableOrdered` is preserved by virtue of
//! the single VecDeque per (sender, channel) pair.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use bytes::Bytes;

use crate::core::channel::ChannelKind;
use crate::core::error::DisconnectReason;
use crate::core::transport::{Transport, TransportContext, TransportError, TransportEvent};

/// The connection identifier in the loopback world is just a u64 handed
/// out by the fabric.
pub type LoopbackConnId = u64;

#[derive(Default)]
struct Inner {
    next_id: u64,
    /// Per-endpoint inbox. Key = the endpoint's address.
    inboxes: HashMap<SocketAddr, EndpointInbox>,
}

struct EndpointInbox {
    /// Incoming events queued for the endpoint to drain on its next poll.
    pending: Vec<TransportEvent<LoopbackConnId>>,
    /// Connections this endpoint has (peer addr per conn id).
    conns: HashMap<LoopbackConnId, SocketAddr>,
}

impl EndpointInbox {
    fn new() -> Self {
        Self {
            pending: Vec::new(),
            conns: HashMap::new(),
        }
    }
}

/// Shared in-memory fabric. Endpoints register themselves on `listen` and
/// route through this object on `connect` / `send`.
#[derive(Clone)]
pub struct LoopbackFabric(Arc<Mutex<Inner>>);

impl LoopbackFabric {
    pub fn new() -> Self {
        Self(Arc::new(Mutex::new(Inner::default())))
    }

    /// Create an endpoint bound to `addr`. Returns the endpoint handle.
    pub fn endpoint(&self, addr: SocketAddr) -> LoopbackTransport {
        let mut inner = self.0.lock().expect("fabric poisoned");
        inner.inboxes.entry(addr).or_insert_with(EndpointInbox::new);
        LoopbackTransport {
            fabric: self.clone(),
            local_addr: addr,
            local_conn_to_peer: HashMap::new(),
        }
    }
}

impl Default for LoopbackFabric {
    fn default() -> Self {
        Self::new()
    }
}

/// One side of a loopback link. Multiple `LoopbackTransport`s can share a
/// `LoopbackFabric`.
pub struct LoopbackTransport {
    fabric: LoopbackFabric,
    local_addr: SocketAddr,
    /// Connection id -> peer addr (from this endpoint's POV).
    local_conn_to_peer: HashMap<LoopbackConnId, SocketAddr>,
}

impl LoopbackTransport {
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Inherent connect kept for direct callers in tests; the trait method
    /// delegates here.
    fn do_connect(&mut self, peer: SocketAddr) -> Result<LoopbackConnId, TransportError> {
        let mut inner = self.fabric.0.lock().expect("fabric poisoned");
        if !inner.inboxes.contains_key(&peer) {
            return Err(TransportError::Other(format!(
                "no loopback endpoint at {peer}"
            )));
        }

        let local_id = {
            inner.next_id += 1;
            inner.next_id
        };
        let peer_id = {
            inner.next_id += 1;
            inner.next_id
        };

        // Register on both endpoints.
        let local = inner
            .inboxes
            .get_mut(&self.local_addr)
            .expect("our endpoint missing");
        local.conns.insert(local_id, peer);
        local.pending.push(TransportEvent::Connected {
            conn: local_id,
            addr: peer,
        });

        let remote = inner
            .inboxes
            .get_mut(&peer)
            .expect("peer endpoint just-checked");
        remote.conns.insert(peer_id, self.local_addr);
        remote.pending.push(TransportEvent::Connected {
            conn: peer_id,
            addr: self.local_addr,
        });

        self.local_conn_to_peer.insert(local_id, peer);
        Ok(local_id)
    }
}

impl Transport for LoopbackTransport {
    type ConnectionId = LoopbackConnId;

    fn poll(&mut self, ctx: &mut TransportContext<Self::ConnectionId>) {
        let mut inner = self.fabric.0.lock().expect("fabric poisoned");
        if let Some(inbox) = inner.inboxes.get_mut(&self.local_addr) {
            for ev in inbox.pending.drain(..) {
                ctx.push(ev);
            }
        }
    }

    fn send(
        &mut self,
        conn: Self::ConnectionId,
        channel: ChannelKind,
        payload: Bytes,
    ) -> Result<(), TransportError> {
        let peer = *self.local_conn_to_peer.get(&conn).ok_or_else(|| {
            TransportError::UnknownConnection(format!("loopback conn {conn} not found"))
        })?;

        let mut inner = self.fabric.0.lock().expect("fabric poisoned");
        let remote = inner.inboxes.get_mut(&peer).ok_or_else(|| {
            TransportError::UnknownConnection(format!("peer endpoint {peer} gone"))
        })?;
        // Find the peer's conn id for the link from us (the connection id
        // they were given when we connected).
        let peer_conn = *remote
            .conns
            .iter()
            .find(|(_, addr)| **addr == self.local_addr)
            .ok_or_else(|| TransportError::UnknownConnection("link half missing".into()))?
            .0;
        remote.pending.push(TransportEvent::Received {
            conn: peer_conn,
            channel,
            bytes: payload,
        });
        Ok(())
    }

    fn connect(&mut self, peer: SocketAddr) -> Result<Self::ConnectionId, TransportError> {
        self.do_connect(peer)
    }

    fn disconnect(&mut self, conn: Self::ConnectionId) {
        let peer = match self.local_conn_to_peer.remove(&conn) {
            Some(p) => p,
            None => return,
        };
        let mut inner = self.fabric.0.lock().expect("fabric poisoned");
        if let Some(local) = inner.inboxes.get_mut(&self.local_addr) {
            local.conns.remove(&conn);
            local.pending.push(TransportEvent::Disconnected {
                conn,
                reason: DisconnectReason::LocalClose,
            });
        }
        if let Some(remote) = inner.inboxes.get_mut(&peer) {
            // Notify the peer side by finding the peer conn id matching us.
            if let Some((peer_conn, _)) = remote
                .conns
                .iter()
                .find(|(_, addr)| **addr == self.local_addr)
                .map(|(c, a)| (*c, *a))
            {
                remote.conns.remove(&peer_conn);
                remote.pending.push(TransportEvent::Disconnected {
                    conn: peer_conn,
                    reason: DisconnectReason::RemoteClose,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn addr(p: u16) -> SocketAddr {
        format!("127.0.0.1:{p}").parse().unwrap()
    }

    #[test]
    fn connect_handshake_drains() {
        let fabric = LoopbackFabric::new();
        let mut a = fabric.endpoint(addr(1));
        let mut b = fabric.endpoint(addr(2));
        let _id = Transport::connect(&mut a, addr(2)).unwrap();

        let mut events_a = Vec::new();
        let mut ctx = TransportContext::new(&mut events_a, Duration::from_millis(0));
        a.poll(&mut ctx);
        assert!(matches!(events_a[0], TransportEvent::Connected { .. }));

        let mut events_b = Vec::new();
        let mut ctx = TransportContext::new(&mut events_b, Duration::from_millis(0));
        b.poll(&mut ctx);
        assert!(matches!(events_b[0], TransportEvent::Connected { .. }));
    }

    #[test]
    fn send_round_trip() {
        let fabric = LoopbackFabric::new();
        let mut a = fabric.endpoint(addr(10));
        let mut b = fabric.endpoint(addr(11));
        let id = Transport::connect(&mut a, addr(11)).unwrap();
        // Drain b's connected event so we know the conn id.
        let mut events_b = Vec::new();
        let mut ctx = TransportContext::new(&mut events_b, Duration::from_millis(0));
        b.poll(&mut ctx);
        let _b_conn = match &events_b[0] {
            TransportEvent::Connected { conn, .. } => *conn,
            _ => panic!("expected Connected"),
        };

        a.send(id, ChannelKind::ReliableOrdered, Bytes::from_static(b"hi"))
            .unwrap();
        let mut events_b = Vec::new();
        let mut ctx = TransportContext::new(&mut events_b, Duration::from_millis(0));
        b.poll(&mut ctx);
        let received = events_b.iter().find_map(|e| match e {
            TransportEvent::Received { bytes, .. } => Some(bytes.clone()),
            _ => None,
        });
        assert_eq!(received.unwrap(), Bytes::from_static(b"hi"));
    }
}
