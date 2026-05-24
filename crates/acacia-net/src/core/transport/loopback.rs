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
    /// `local_conn_id -> peer_conn_id` map this endpoint *owns*. Populated
    /// at `do_connect` time on both sides so the accept-side `poll` can
    /// drain authoritative pair info instead of guessing. See B8 in W4.5
    /// review.
    peer_conn_for: HashMap<LoopbackConnId, LoopbackConnId>,
}

impl EndpointInbox {
    fn new() -> Self {
        Self {
            pending: Vec::new(),
            conns: HashMap::new(),
            peer_conn_for: HashMap::new(),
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
        let mut inner = self.0.lock().unwrap_or_else(|e| e.into_inner());
        inner.inboxes.entry(addr).or_insert_with(EndpointInbox::new);
        LoopbackTransport {
            fabric: self.clone(),
            local_addr: addr,
            local_conn_to_peer: HashMap::new(),
            peer_conn_for: HashMap::new(),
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
    /// `local_conn_id -> peer_conn_id` reverse map. Established at
    /// `do_connect` (initiator side) and on the accept side at `poll` time
    /// when the connection-pair handshake is mirrored. Replaces the
    /// "any conn whose stored peer addr matches us" lookup that aliased
    /// when one local endpoint had multiple concurrent connections to the
    /// same remote (B8 in W4.5 review).
    peer_conn_for: HashMap<LoopbackConnId, LoopbackConnId>,
}

impl LoopbackTransport {
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Inherent connect kept for direct callers in tests; the trait method
    /// delegates here.
    fn do_connect(&mut self, peer: SocketAddr) -> Result<LoopbackConnId, TransportError> {
        let mut inner = self.fabric.0.lock().unwrap_or_else(|e| e.into_inner());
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

        // Register on both endpoints. Record the (local_id <-> peer_id)
        // pair on *both* endpoints' inboxes so the accept-side `poll` can
        // pick up its authoritative mapping (instead of guessing by addr,
        // which aliases when one local endpoint has multiple concurrent
        // connections to the same remote).
        let local = inner
            .inboxes
            .get_mut(&self.local_addr)
            .expect("our endpoint missing");
        local.conns.insert(local_id, peer);
        local.peer_conn_for.insert(local_id, peer_id);
        local.pending.push(TransportEvent::Connected {
            conn: local_id,
            addr: peer,
        });

        let remote = inner
            .inboxes
            .get_mut(&peer)
            .expect("peer endpoint just-checked");
        remote.conns.insert(peer_id, self.local_addr);
        remote.peer_conn_for.insert(peer_id, local_id);
        remote.pending.push(TransportEvent::Connected {
            conn: peer_id,
            addr: self.local_addr,
        });

        self.local_conn_to_peer.insert(local_id, peer);
        self.peer_conn_for.insert(local_id, peer_id);
        Ok(local_id)
    }
}

impl Transport for LoopbackTransport {
    type ConnectionId = LoopbackConnId;

    fn poll(&mut self, ctx: &mut TransportContext<Self::ConnectionId>) {
        // Drain events and refresh the (conn -> peer addr) map. Without
        // mirroring Connected events into `local_conn_to_peer`, only the
        // initiator endpoint can `send`; the accepting side fails with
        // `UnknownConnection`. This was latent through W3 because no W3
        // test exercised server -> client sends over loopback.
        //
        // Also pull the inbox's `peer_conn_for` snapshot. The initiator
        // populated *both* endpoints' inboxes at `do_connect`, so the
        // accept side has its authoritative pair mapping waiting here.
        let (events, peer_map_snapshot, peer_conn_snapshot) = {
            let mut inner = self.fabric.0.lock().unwrap_or_else(|e| e.into_inner());
            match inner.inboxes.get_mut(&self.local_addr) {
                Some(inbox) => {
                    let events: Vec<TransportEvent<LoopbackConnId>> =
                        inbox.pending.drain(..).collect();
                    let snapshot: Vec<(LoopbackConnId, SocketAddr)> =
                        inbox.conns.iter().map(|(c, a)| (*c, *a)).collect();
                    let peer_conn_snapshot: Vec<(LoopbackConnId, LoopbackConnId)> =
                        inbox.peer_conn_for.iter().map(|(l, p)| (*l, *p)).collect();
                    (events, snapshot, peer_conn_snapshot)
                }
                None => return,
            }
        };
        for (conn, peer) in peer_map_snapshot {
            self.local_conn_to_peer.entry(conn).or_insert(peer);
        }
        for (local, peer) in peer_conn_snapshot {
            self.peer_conn_for.entry(local).or_insert(peer);
        }
        for ev in events {
            ctx.push(ev);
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
        // Authoritative pair mapping. Established at do_connect on both
        // endpoints; we look up directly so that multiple concurrent
        // connections between the same address pair (or self-loop) route to
        // the correct remote conn id.
        let peer_conn = *self.peer_conn_for.get(&conn).ok_or_else(|| {
            TransportError::UnknownConnection(format!(
                "loopback peer-conn mapping missing for {conn}"
            ))
        })?;

        let mut inner = self.fabric.0.lock().unwrap_or_else(|e| e.into_inner());
        let remote = inner.inboxes.get_mut(&peer).ok_or_else(|| {
            TransportError::UnknownConnection(format!("peer endpoint {peer} gone"))
        })?;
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
        let peer_conn = self.peer_conn_for.remove(&conn);
        let mut inner = self.fabric.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(local) = inner.inboxes.get_mut(&self.local_addr) {
            local.conns.remove(&conn);
            local.peer_conn_for.remove(&conn);
            local.pending.push(TransportEvent::Disconnected {
                conn,
                reason: DisconnectReason::LocalClose,
            });
        }
        if let Some(remote) = inner.inboxes.get_mut(&peer) {
            // Notify the peer side using the authoritative pair mapping.
            if let Some(peer_conn) = peer_conn {
                remote.conns.remove(&peer_conn);
                remote.peer_conn_for.remove(&peer_conn);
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

    /// Regression test for B8 (W4.5): when one local endpoint has two
    /// concurrent connections to the same remote, `send` must route each
    /// payload to the correct *paired* remote conn id rather than picking
    /// nondeterministically by stored peer address.
    #[test]
    fn multi_connection_routes_correctly() {
        let fabric = LoopbackFabric::new();
        let mut a = fabric.endpoint(addr(20));
        let mut b = fabric.endpoint(addr(21));

        // Two concurrent connections from a -> b.
        let id1 = Transport::connect(&mut a, addr(21)).unwrap();
        let id2 = Transport::connect(&mut a, addr(21)).unwrap();
        assert_ne!(id1, id2);

        // Drain b's Connected events to observe the two distinct peer conn
        // ids (in arrival order).
        let mut events_b = Vec::new();
        let mut ctx = TransportContext::new(&mut events_b, Duration::from_millis(0));
        b.poll(&mut ctx);
        let mut peer_conns: Vec<LoopbackConnId> = events_b
            .iter()
            .filter_map(|e| match e {
                TransportEvent::Connected { conn, .. } => Some(*conn),
                _ => None,
            })
            .collect();
        peer_conns.sort();
        assert_eq!(peer_conns.len(), 2);

        // Send distinguishable payloads on each connection.
        a.send(
            id1,
            ChannelKind::ReliableOrdered,
            Bytes::from_static(b"one"),
        )
        .unwrap();
        a.send(
            id2,
            ChannelKind::ReliableOrdered,
            Bytes::from_static(b"two"),
        )
        .unwrap();

        let mut events_b = Vec::new();
        let mut ctx = TransportContext::new(&mut events_b, Duration::from_millis(0));
        b.poll(&mut ctx);

        // Each conn id received exactly its own payload.
        let received: std::collections::HashMap<LoopbackConnId, Bytes> = events_b
            .iter()
            .filter_map(|e| match e {
                TransportEvent::Received { conn, bytes, .. } => Some((*conn, bytes.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(received.len(), 2);
        // Map a-side ids to b-side ids via the documented invariant: the
        // initiator gets the "smaller" id and its peer the next one. We
        // assert that each unique b-side conn got exactly one *distinct*
        // payload (the routing was deterministic and matched), regardless
        // of which is which.
        let mut payloads: Vec<Bytes> = received.values().cloned().collect();
        payloads.sort();
        assert_eq!(
            payloads,
            vec![Bytes::from_static(b"one"), Bytes::from_static(b"two")]
        );
    }
}
