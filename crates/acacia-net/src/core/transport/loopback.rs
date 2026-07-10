//! In-memory transport for tests.
//!
//! No encoding, no actual network. Two `LoopbackEndpoint`s share an
//! `Arc<LoopbackFabric>`; each endpoint's `poll` drains messages addressed to
//! it. Per-channel ordering for `ReliableOrdered` is preserved by virtue of
//! the single VecDeque per (sender, channel) pair.

use std::collections::{HashMap, VecDeque};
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

    /// Create an endpoint wrapped in deterministic fault injection.
    ///
    /// This is a test and dogfood affordance, not a production transport.
    /// It lets integration tests exercise drop, duplicate, delay, and
    /// reordering behavior without relying on wall-clock timing or a real
    /// network.
    pub fn faulty_endpoint(
        &self,
        addr: SocketAddr,
        faults: LoopbackFaults,
    ) -> FaultyLoopbackTransport {
        FaultyLoopbackTransport::new(self.endpoint(addr), faults)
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

impl Drop for LoopbackTransport {
    fn drop(&mut self) {
        let connections: Vec<LoopbackConnId> = self.local_conn_to_peer.keys().copied().collect();
        for conn in connections {
            self.disconnect(conn);
        }
        self.fabric
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .inboxes
            .remove(&self.local_addr);
    }
}

/// Deterministic send-side faults for [`FaultyLoopbackTransport`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LoopbackFaults {
    /// Drop every Nth `send` call. `None` disables drops.
    pub drop_every_nth_send: Option<u64>,
    /// Duplicate every Nth `send` call. `None` disables duplication.
    pub duplicate_every_nth_send: Option<u64>,
    /// Hold sends for this many local `poll` calls before delivering.
    pub delay_polls: u64,
    /// Swap each adjacent pair of sends.
    pub reorder_pairs: bool,
}

impl LoopbackFaults {
    pub fn drop_every(n: u64) -> Self {
        assert!(n > 0, "drop cadence must be > 0");
        Self {
            drop_every_nth_send: Some(n),
            ..Self::default()
        }
    }

    pub fn duplicate_every(n: u64) -> Self {
        assert!(n > 0, "duplicate cadence must be > 0");
        Self {
            duplicate_every_nth_send: Some(n),
            ..Self::default()
        }
    }

    pub fn delayed(polls: u64) -> Self {
        Self {
            delay_polls: polls,
            ..Self::default()
        }
    }

    pub fn reorder_pairs() -> Self {
        Self {
            reorder_pairs: true,
            ..Self::default()
        }
    }
}

struct PendingSend {
    ready_at_poll: u64,
    conn: LoopbackConnId,
    channel: ChannelKind,
    payload: Bytes,
}

/// Loopback wrapper that injects deterministic send-side faults.
///
/// The connection model and polling surface are identical to
/// [`LoopbackTransport`], so this can be plugged into `NetPlugin` anywhere a
/// loopback endpoint would be used.
pub struct FaultyLoopbackTransport {
    inner: LoopbackTransport,
    faults: LoopbackFaults,
    send_count: u64,
    poll_count: u64,
    delayed: VecDeque<PendingSend>,
    reorder_slot: Option<(LoopbackConnId, ChannelKind, Bytes)>,
}

impl FaultyLoopbackTransport {
    pub fn new(inner: LoopbackTransport, faults: LoopbackFaults) -> Self {
        Self {
            inner,
            faults,
            send_count: 0,
            poll_count: 0,
            delayed: VecDeque::new(),
            reorder_slot: None,
        }
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.inner.local_addr()
    }

    fn deliver(
        &mut self,
        conn: LoopbackConnId,
        channel: ChannelKind,
        payload: Bytes,
    ) -> Result<(), TransportError> {
        if self.faults.delay_polls == 0 {
            return self.inner.send(conn, channel, payload);
        }
        self.delayed.push_back(PendingSend {
            ready_at_poll: self.poll_count + self.faults.delay_polls,
            conn,
            channel,
            payload,
        });
        Ok(())
    }

    fn flush_delayed(&mut self) {
        loop {
            let ready = self
                .delayed
                .front()
                .map(|pending| pending.ready_at_poll <= self.poll_count)
                .unwrap_or(false);
            if !ready {
                break;
            }
            let pending = self
                .delayed
                .pop_front()
                .expect("front was checked as ready");
            if let Err(e) = self
                .inner
                .send(pending.conn, pending.channel, pending.payload)
            {
                tracing::warn!(
                    target: "acacia_net::loopback",
                    "dropping delayed loopback send after transport error: {e}"
                );
            }
        }
    }
}

impl Transport for FaultyLoopbackTransport {
    type ConnectionId = LoopbackConnId;

    fn poll(&mut self, ctx: &mut TransportContext<Self::ConnectionId>) {
        self.poll_count = self.poll_count.saturating_add(1);
        if let Some((conn, channel, payload)) = self.reorder_slot.take() {
            if let Err(e) = self.deliver(conn, channel, payload) {
                tracing::warn!(
                    target: "acacia_net::loopback",
                    "dropping unpaired reordered loopback send after transport error: {e}"
                );
            }
        }
        self.flush_delayed();
        self.inner.poll(ctx);
    }

    fn send(
        &mut self,
        conn: Self::ConnectionId,
        channel: ChannelKind,
        payload: Bytes,
    ) -> Result<(), TransportError> {
        self.send_count = self.send_count.saturating_add(1);
        if self
            .faults
            .drop_every_nth_send
            .map(|n| self.send_count.is_multiple_of(n))
            .unwrap_or(false)
        {
            return Ok(());
        }

        let deliveries = if self
            .faults
            .duplicate_every_nth_send
            .map(|n| self.send_count.is_multiple_of(n))
            .unwrap_or(false)
        {
            2
        } else {
            1
        };

        for _ in 0..deliveries {
            if self.faults.reorder_pairs {
                if let Some((prev_conn, prev_channel, prev_payload)) = self.reorder_slot.take() {
                    self.deliver(conn, channel, payload.clone())?;
                    self.deliver(prev_conn, prev_channel, prev_payload)?;
                } else {
                    self.reorder_slot = Some((conn, channel, payload.clone()));
                }
            } else {
                self.deliver(conn, channel, payload.clone())?;
            }
        }
        Ok(())
    }

    fn connect(&mut self, peer: SocketAddr) -> Result<Self::ConnectionId, TransportError> {
        self.inner.connect(peer)
    }

    fn disconnect(&mut self, conn: Self::ConnectionId) {
        self.inner.disconnect(conn);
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

    #[test]
    fn faulty_loopback_drops_every_nth_send() {
        let fabric = LoopbackFabric::new();
        let mut a = fabric.faulty_endpoint(addr(12), LoopbackFaults::drop_every(2));
        let mut b = fabric.endpoint(addr(13));
        let id = Transport::connect(&mut a, addr(13)).unwrap();
        let mut connected = Vec::new();
        let mut ctx = TransportContext::new(&mut connected, Duration::from_millis(0));
        a.poll(&mut ctx);
        let mut connected = Vec::new();
        let mut ctx = TransportContext::new(&mut connected, Duration::from_millis(0));
        b.poll(&mut ctx);

        a.send(id, ChannelKind::ReliableOrdered, Bytes::from_static(b"one"))
            .unwrap();
        a.send(id, ChannelKind::ReliableOrdered, Bytes::from_static(b"two"))
            .unwrap();
        a.send(
            id,
            ChannelKind::ReliableOrdered,
            Bytes::from_static(b"three"),
        )
        .unwrap();

        let mut events = Vec::new();
        let mut ctx = TransportContext::new(&mut events, Duration::from_millis(0));
        b.poll(&mut ctx);
        let payloads: Vec<Bytes> = events
            .iter()
            .filter_map(|ev| match ev {
                TransportEvent::Received { bytes, .. } => Some(bytes.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            payloads,
            vec![Bytes::from_static(b"one"), Bytes::from_static(b"three")]
        );
    }

    #[test]
    fn faulty_loopback_reorders_adjacent_pairs() {
        let fabric = LoopbackFabric::new();
        let mut a = fabric.faulty_endpoint(addr(14), LoopbackFaults::reorder_pairs());
        let mut b = fabric.endpoint(addr(15));
        let id = Transport::connect(&mut a, addr(15)).unwrap();
        let mut connected = Vec::new();
        let mut ctx = TransportContext::new(&mut connected, Duration::from_millis(0));
        a.poll(&mut ctx);
        let mut connected = Vec::new();
        let mut ctx = TransportContext::new(&mut connected, Duration::from_millis(0));
        b.poll(&mut ctx);

        a.send(id, ChannelKind::ReliableOrdered, Bytes::from_static(b"one"))
            .unwrap();
        a.send(id, ChannelKind::ReliableOrdered, Bytes::from_static(b"two"))
            .unwrap();

        let mut events = Vec::new();
        let mut ctx = TransportContext::new(&mut events, Duration::from_millis(0));
        b.poll(&mut ctx);
        let payloads: Vec<Bytes> = events
            .iter()
            .filter_map(|ev| match ev {
                TransportEvent::Received { bytes, .. } => Some(bytes.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            payloads,
            vec![Bytes::from_static(b"two"), Bytes::from_static(b"one")]
        );
    }

    #[test]
    fn faulty_loopback_duplicates_every_nth_send() {
        let fabric = LoopbackFabric::new();
        let mut a = fabric.faulty_endpoint(addr(18), LoopbackFaults::duplicate_every(2));
        let mut b = fabric.endpoint(addr(19));
        let id = Transport::connect(&mut a, addr(19)).unwrap();
        let mut connected = Vec::new();
        let mut ctx = TransportContext::new(&mut connected, Duration::from_millis(0));
        a.poll(&mut ctx);
        let mut connected = Vec::new();
        let mut ctx = TransportContext::new(&mut connected, Duration::from_millis(0));
        b.poll(&mut ctx);

        a.send(id, ChannelKind::ReliableOrdered, Bytes::from_static(b"one"))
            .unwrap();
        a.send(id, ChannelKind::ReliableOrdered, Bytes::from_static(b"two"))
            .unwrap();

        let mut events = Vec::new();
        let mut ctx = TransportContext::new(&mut events, Duration::from_millis(0));
        b.poll(&mut ctx);
        let payloads: Vec<Bytes> = events
            .iter()
            .filter_map(|ev| match ev {
                TransportEvent::Received { bytes, .. } => Some(bytes.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            payloads,
            vec![
                Bytes::from_static(b"one"),
                Bytes::from_static(b"two"),
                Bytes::from_static(b"two")
            ]
        );
    }

    #[test]
    fn faulty_loopback_delays_by_local_polls() {
        let fabric = LoopbackFabric::new();
        let mut a = fabric.faulty_endpoint(addr(16), LoopbackFaults::delayed(2));
        let mut b = fabric.endpoint(addr(17));
        let id = Transport::connect(&mut a, addr(17)).unwrap();
        let mut connected = Vec::new();
        let mut ctx = TransportContext::new(&mut connected, Duration::from_millis(0));
        a.poll(&mut ctx);
        let mut connected = Vec::new();
        let mut ctx = TransportContext::new(&mut connected, Duration::from_millis(0));
        b.poll(&mut ctx);

        a.send(
            id,
            ChannelKind::ReliableOrdered,
            Bytes::from_static(b"late"),
        )
        .unwrap();

        let mut events = Vec::new();
        let mut ctx = TransportContext::new(&mut events, Duration::from_millis(0));
        b.poll(&mut ctx);
        assert!(events
            .iter()
            .all(|ev| !matches!(ev, TransportEvent::Received { .. })));

        let mut ignored = Vec::new();
        let mut ctx = TransportContext::new(&mut ignored, Duration::from_millis(0));
        a.poll(&mut ctx);
        let mut ignored = Vec::new();
        let mut ctx = TransportContext::new(&mut ignored, Duration::from_millis(0));
        a.poll(&mut ctx);

        let mut events = Vec::new();
        let mut ctx = TransportContext::new(&mut events, Duration::from_millis(0));
        b.poll(&mut ctx);
        let received = events.iter().find_map(|ev| match ev {
            TransportEvent::Received { bytes, .. } => Some(bytes.clone()),
            _ => None,
        });
        assert_eq!(received, Some(Bytes::from_static(b"late")));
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
