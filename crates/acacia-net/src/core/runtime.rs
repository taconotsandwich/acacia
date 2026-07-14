//! Network thread runtime.
//!
//! Owns the dynamic transport lifecycle. The engine thread drives I/O through
//! `NetRuntimeHandle` (typed commands + a bounded flume queue); the network
//! thread drains the command queue and pushes back decoded frames + life-
//! cycle events for the `NetDrainer` to consume in `EarlyUpdate`.
//!
//! The driver is inert until `Start` constructs an endpoint. For test
//! simplicity, it can run on the engine thread. Production `QuicTransport` owns a
//! dedicated tokio runtime; the synchronous `poll` here just drains its
//! flume channels. That keeps this module transport-agnostic.

#[cfg(feature = "ffi")]
use std::collections::HashSet;
use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use bytes::Bytes;
use flume::{Receiver, Sender as FlumeSender};

use crate::core::auth::ClientData;
use crate::core::channel::ChannelKind;
use crate::core::codec::{self, FrameHeader};
use crate::core::error::{DisconnectReason, NetError};
use crate::core::message::{MessageTypeId, NetIncoming, NetMessage};
use crate::core::net::{
    ConnectionId, NetEvent, NetStats, SessionGeneration, SessionRole, SessionState, SessionStatus,
};
use crate::core::transport::{
    ActiveTransport, EndpointFactory, EndpointMode, TransportChoice, TransportContext,
    TransportError, TransportEvent,
};

#[cfg(feature = "tap")]
use crate::core::tap::RawInbound;

/// One-shot commands the engine thread issues to the network thread.
pub(crate) enum NetCommand {
    Start {
        generation: SessionGeneration,
        role: SessionRole,
        addr: SocketAddr,
        client_conn: Option<ConnectionId>,
        transport: Option<Box<TransportChoice>>,
        /// Authority callers may request acknowledgement after the local
        /// endpoint has either bound successfully or failed. Client starts
        /// never wait for this channel because dialing remains asynchronous.
        acknowledgement: Option<FlumeSender<Result<(), String>>>,
    },
    Stop(SessionGeneration),
    /// Connect to `addr`. The engine pre-allocated `eng_id`; the driver
    /// maps it to the transport-side connection id when the underlying
    /// `Transport::connect` completes.
    Connect {
        eng_id: ConnectionId,
        addr: SocketAddr,
    },
    /// W8.5 fix A5: cancel a previously-issued `Connect` that has not yet
    /// produced a transport-level connection. If the connection has
    /// already established, this is a no-op (use `Disconnect` instead).
    CancelConnect(ConnectionId),
    Disconnect(ConnectionId),
    Send {
        conn: ConnectionId,
        channel: ChannelKind,
        bytes: Bytes,
    },
    Broadcast {
        channel: ChannelKind,
        bytes: Bytes,
    },
}

impl NetCommand {
    fn queued_bytes(&self) -> usize {
        match self {
            Self::Send { bytes, .. } | Self::Broadcast { bytes, .. } => bytes.len(),
            Self::Start { .. }
            | Self::Stop(_)
            | Self::Connect { .. }
            | Self::CancelConnect(_)
            | Self::Disconnect(_) => 0,
        }
    }
}

fn try_reserve_bytes(counter: &AtomicUsize, bytes: usize, capacity: usize) -> bool {
    if bytes == 0 {
        return true;
    }
    let mut current = counter.load(Ordering::Relaxed);
    loop {
        let Some(next) = current.checked_add(bytes) else {
            return false;
        };
        if next > capacity {
            return false;
        }
        match counter.compare_exchange_weak(current, next, Ordering::AcqRel, Ordering::Relaxed) {
            Ok(_) => return true,
            Err(observed) => current = observed,
        }
    }
}

fn release_bytes(counter: &AtomicUsize, bytes: usize) {
    if bytes == 0 {
        return;
    }
    let previous = counter.fetch_sub(bytes, Ordering::AcqRel);
    debug_assert!(previous >= bytes, "network byte budget underflow");
}

fn reconcile_typed_wire_budget(
    queue_len: usize,
    budget: &mut TypedWireBudget,
    global_bytes: &AtomicUsize,
) {
    while budget.sizes.len() > queue_len {
        let released = budget
            .sizes
            .pop_front()
            .expect("typed budget length was checked");
        budget.bytes -= released;
        release_bytes(global_bytes, released);
    }
    debug_assert_eq!(
        budget.sizes.len(),
        queue_len,
        "typed inbox grew without a matching wire-byte reservation"
    );
}

fn sync_all_typed_inbox_budgets(shared: &RuntimeShared) {
    let syncers: Vec<_> = shared
        .inboxes
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .map(|inbox| inbox.sync_budget.clone())
        .collect();
    for sync in syncers {
        sync();
    }
}

fn record_typed_inbox_drops(shared: &RuntimeShared, messages: u64, bytes: u64) {
    if messages == 0 {
        return;
    }
    let mut stats = shared.stats.lock().unwrap_or_else(|e| e.into_inner());
    stats.typed_inbox_messages_dropped += messages;
    stats.typed_inbox_bytes_dropped += bytes;
}

/// Type-erased decoder: pops a `NetIncoming<T>` into the appropriate
/// `NetInbox<T>` shared queue. Registered per-`T` when the engine calls
/// `Net::open_recv` (or via the plugin builder).
type DecoderFn = Arc<
    dyn Fn(ConnectionId, ChannelKind, &FrameHeader, &[u8]) -> DecodeOutcome + Send + Sync + 'static,
>;

pub(crate) enum DecodeOutcome {
    Routed,
    DecodeError,
    Dropped,
}

#[derive(Default)]
struct TypedWireBudget {
    sizes: VecDeque<usize>,
    bytes: usize,
}

/// Per-message receive queues are bounded by record count. The wire codec's
/// frame-size limit independently bounds each record's byte size.
const INBOX_QUEUE_CAPACITY: usize = 1_024;

/// Aggregate encoded payload bytes allowed in queued outbound Send/Broadcast
/// commands. Count-bounded control commands consume zero byte budget.
const COMMAND_QUEUE_BYTE_CAPACITY: usize = 64 * 1024 * 1024;

/// A typed inbox may retain one protocol-maximum frame; all typed inboxes in a
/// session share a 64 MiB encoded-wire budget.
const TYPED_INBOX_BYTE_CAPACITY: usize = crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES;
const TYPED_INBOX_GLOBAL_BYTE_CAPACITY: usize = 64 * 1024 * 1024;

/// Raw FFI inboxes use the same per-type/global wire-byte policy.
#[cfg(feature = "ffi")]
const RAW_INBOX_BYTE_CAPACITY: usize = crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES;
#[cfg(feature = "ffi")]
const RAW_INBOX_GLOBAL_BYTE_CAPACITY: usize = 64 * 1024 * 1024;
#[cfg(feature = "ffi")]
const RAW_INBOX_QUEUE_CAPACITY_PER_PEER: usize = 64;
#[cfg(feature = "ffi")]
const RAW_INBOX_BYTE_CAPACITY_PER_PEER: usize = RAW_INBOX_BYTE_CAPACITY;

#[cfg(feature = "tap")]
const TAP_QUEUE_CAPACITY: usize = 1_024;

#[cfg(feature = "tap")]
const TAP_QUEUE_BYTE_CAPACITY: usize = crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES;

/// Raw-bytes inbox shared queue. Used by the C ABI to surface inbound frames
/// without monomorphising over the managed message type. Both record count and
/// encoded bytes are bounded; a shared atomic budget prevents multiplying the
/// per-type byte cap by an arbitrary number of registrations.
#[cfg(feature = "ffi")]
pub(crate) type RawInboxQueue = Arc<Mutex<RawInboxBuffer>>;

#[cfg(feature = "ffi")]
pub(crate) type RawInboxEntry = (ConnectionId, ChannelKind, Vec<u8>);

#[cfg(feature = "ffi")]
#[derive(Default)]
struct RawPeerInbox {
    queue: VecDeque<(ChannelKind, Vec<u8>)>,
    bytes: usize,
}

#[cfg(feature = "ffi")]
#[derive(Default)]
struct RawInboxBudget {
    total_bytes: AtomicUsize,
    peer_bytes: Mutex<HashMap<ConnectionId, usize>>,
}

#[cfg(feature = "ffi")]
impl RawInboxBudget {
    fn try_reserve(&self, peer: ConnectionId, bytes: usize) -> bool {
        if bytes == 0 {
            return true;
        }
        let mut peer_bytes = self.peer_bytes.lock().unwrap_or_else(|e| e.into_inner());
        let retained = peer_bytes.get(&peer).copied().unwrap_or(0);
        if retained.saturating_add(bytes) > RAW_INBOX_BYTE_CAPACITY_PER_PEER {
            return false;
        }
        if !try_reserve_bytes(&self.total_bytes, bytes, RAW_INBOX_GLOBAL_BYTE_CAPACITY) {
            return false;
        }
        peer_bytes.insert(peer, retained + bytes);
        true
    }

    fn release(&self, peer: ConnectionId, bytes: usize) {
        if bytes == 0 {
            return;
        }
        let mut peer_bytes = self.peer_bytes.lock().unwrap_or_else(|e| e.into_inner());
        let retained = peer_bytes
            .get_mut(&peer)
            .expect("raw-inbox peer byte budget disappeared");
        assert!(*retained >= bytes, "raw-inbox peer byte budget underflow");
        *retained -= bytes;
        if *retained == 0 {
            peer_bytes.remove(&peer);
        }
        release_bytes(&self.total_bytes, bytes);
    }

    #[cfg(test)]
    fn total_bytes(&self) -> usize {
        self.total_bytes.load(Ordering::Relaxed)
    }
}

#[cfg(feature = "ffi")]
pub(crate) struct RawInboxBuffer {
    peers: HashMap<ConnectionId, RawPeerInbox>,
    ready: VecDeque<ConnectionId>,
    ready_set: HashSet<ConnectionId>,
    len: usize,
    bytes: usize,
    budget: Arc<RawInboxBudget>,
}

#[cfg(feature = "ffi")]
#[derive(Default)]
pub(crate) struct RawInboxPush {
    pub(crate) stored: bool,
    pub(crate) messages_dropped: u64,
    pub(crate) bytes_dropped: u64,
}

#[cfg(feature = "ffi")]
impl RawInboxBuffer {
    fn new(budget: Arc<RawInboxBudget>) -> Self {
        Self {
            peers: HashMap::new(),
            ready: VecDeque::new(),
            ready_set: HashSet::new(),
            len: 0,
            bytes: 0,
            budget,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.len
    }

    pub(crate) fn front_payload_len(&self) -> Option<usize> {
        let peer = self.ready.front()?;
        self.peers
            .get(peer)
            .and_then(|queue| queue.queue.front())
            .map(|entry| entry.1.len())
    }

    pub(crate) fn pop_front(&mut self) -> Option<RawInboxEntry> {
        let peer = self.ready.pop_front()?;
        assert!(self.ready_set.remove(&peer));
        let ((channel, payload), empty) = {
            let queue = self
                .peers
                .get_mut(&peer)
                .expect("ready raw-inbox peer disappeared");
            let entry = queue
                .queue
                .pop_front()
                .expect("ready raw-inbox peer has no queued record");
            queue.bytes -= entry.1.len();
            let empty = queue.queue.is_empty();
            (entry, empty)
        };
        self.len -= 1;
        self.bytes -= payload.len();
        self.budget.release(peer, payload.len());
        if empty {
            let removed = self
                .peers
                .remove(&peer)
                .expect("empty raw-inbox peer disappeared");
            debug_assert_eq!(removed.bytes, 0);
        } else {
            self.mark_ready(peer);
        }
        Some((peer, channel, payload))
    }

    fn push(&mut self, from: ConnectionId, channel: ChannelKind, payload: &[u8]) -> RawInboxPush {
        let mut outcome = RawInboxPush::default();
        if payload.len() > RAW_INBOX_BYTE_CAPACITY {
            outcome.messages_dropped = 1;
            outcome.bytes_dropped = payload.len() as u64;
            return outcome;
        }

        while self.len >= INBOX_QUEUE_CAPACITY
            || self.bytes.saturating_add(payload.len()) > RAW_INBOX_BYTE_CAPACITY
            || self.peer_len(from) >= RAW_INBOX_QUEUE_CAPACITY_PER_PEER
            || self.peer_bytes(from).saturating_add(payload.len())
                > RAW_INBOX_BYTE_CAPACITY_PER_PEER
        {
            let Some(dropped_bytes) = self.drop_oldest_from_peer(from) else {
                outcome.messages_dropped += 1;
                outcome.bytes_dropped += payload.len() as u64;
                return outcome;
            };
            outcome.messages_dropped += 1;
            outcome.bytes_dropped += dropped_bytes as u64;
        }

        while !self.budget.try_reserve(from, payload.len()) {
            let Some(dropped_bytes) = self.drop_oldest_from_peer(from) else {
                outcome.messages_dropped += 1;
                outcome.bytes_dropped += payload.len() as u64;
                return outcome;
            };
            outcome.messages_dropped += 1;
            outcome.bytes_dropped += dropped_bytes as u64;
        }

        self.bytes += payload.len();
        self.len += 1;
        let queue = self.peers.entry(from).or_default();
        queue.bytes += payload.len();
        queue.queue.push_back((channel, payload.to_vec()));
        self.mark_ready(from);
        outcome.stored = true;
        outcome
    }

    fn peer_len(&self, peer: ConnectionId) -> usize {
        self.peers.get(&peer).map_or(0, |queue| queue.queue.len())
    }

    fn peer_bytes(&self, peer: ConnectionId) -> usize {
        self.peers.get(&peer).map_or(0, |queue| queue.bytes)
    }

    fn mark_ready(&mut self, peer: ConnectionId) {
        if self.ready_set.insert(peer) {
            self.ready.push_back(peer);
        }
    }

    fn drop_oldest_from_peer(&mut self, peer: ConnectionId) -> Option<usize> {
        let (payload_bytes, empty) = {
            let queue = self.peers.get_mut(&peer)?;
            let (_, payload) = queue.queue.pop_front()?;
            queue.bytes -= payload.len();
            (payload.len(), queue.queue.is_empty())
        };
        self.len -= 1;
        self.bytes -= payload_bytes;
        self.budget.release(peer, payload_bytes);
        if empty {
            let removed = self
                .peers
                .remove(&peer)
                .expect("empty raw-inbox peer disappeared");
            debug_assert_eq!(removed.bytes, 0);
            self.ready_set.remove(&peer);
            self.ready.retain(|ready| *ready != peer);
        }
        Some(payload_bytes)
    }
}

#[cfg(feature = "ffi")]
impl Drop for RawInboxBuffer {
    fn drop(&mut self) {
        for (peer, queue) in &self.peers {
            self.budget.release(*peer, queue.bytes);
        }
    }
}

/// Handle the engine thread holds. Cheap to clone.
#[derive(Clone)]
pub(crate) struct NetRuntimeHandle {
    inner: Arc<RuntimeShared>,
}

pub(crate) struct RuntimeShared {
    cmd_tx: FlumeSender<NetCommand>,
    shutdown_requested: AtomicBool,
    pub(crate) decoders: Mutex<HashMap<MessageTypeId, DecoderFn>>,
    inboxes: Mutex<HashMap<MessageTypeId, ErasedInboxHandle>>,
    /// Parallel per-`MessageTypeId` raw-bytes inboxes. Populated by the C
    /// ABI when a C# message type is registered. The driver pushes the
    /// frame payload into the matching raw queue *in addition* to (or
    /// instead of, depending on which is registered) the typed decoder.
    /// Decoupling avoids forcing Rust-side monomorphisation for C# types.
    #[cfg(feature = "ffi")]
    pub(crate) raw_inboxes: Mutex<HashMap<MessageTypeId, RawInboxQueue>>,
    command_bytes: AtomicUsize,
    typed_inbox_bytes: Arc<AtomicUsize>,
    #[cfg(feature = "ffi")]
    raw_inbox_budget: Arc<RawInboxBudget>,
    /// Engine-facing lifecycle queue drained into ECS events in EarlyUpdate.
    pub(crate) event_buffer: Mutex<VecDeque<NetEvent>>,
    /// Independent destructive queue for the C ABI. It must not read the ECS
    /// front buffer because that would repeat events on partial drains.
    #[cfg(feature = "ffi")]
    pub(crate) ffi_event_buffer: Mutex<VecDeque<NetEvent>>,
    /// Generation-scoped overflow counters. They reset when a new session
    /// start command is applied and remain observable after stop.
    pub(crate) engine_events_dropped: std::sync::atomic::AtomicU64,
    #[cfg(feature = "ffi")]
    pub(crate) ffi_events_dropped: std::sync::atomic::AtomicU64,
    pub(crate) stats: Mutex<NetStats>,
    pub(crate) session: Mutex<SessionStatus>,
    /// Server-issued identity for this client, expressed in the authority's
    /// connection-id namespace. Zero means the assignment handshake has not
    /// completed or this endpoint is not a client.
    pub(crate) authoritative_client_id: AtomicU64,
    /// Server-side authenticated principal metadata keyed by the public
    /// engine connection id. Entries are installed before Connected is
    /// published and removed before Disconnected is published.
    pub(crate) authenticated_clients: Mutex<HashMap<ConnectionId, ClientData>>,
    /// Atomic engine-side connection-id allocator. Shared with the driver
    /// so `Net::connect` can return a `ConnectionId` synchronously.
    pub(crate) next_engine_id: std::sync::atomic::AtomicU64,
    #[cfg(feature = "tap")]
    pub(crate) tap: Mutex<Option<Arc<Mutex<std::collections::VecDeque<RawInbound>>>>>,
    #[cfg(feature = "tap")]
    tap_budget: Mutex<TypedWireBudget>,
}

/// Type-erased handle to a `NetInbox<T>` (we hand decoders an erased
/// closure that already knows the concrete `T`).
struct ErasedInboxHandle {
    sync_budget: Arc<dyn Fn() + Send + Sync + 'static>,
}

impl NetRuntimeHandle {
    pub(crate) fn send(&self, cmd: NetCommand) -> Result<(), NetError> {
        if self.inner.shutdown_requested.load(Ordering::Acquire) {
            self.record_stats(|stats| stats.command_disconnected += 1);
            return Err(NetError::Transport("network thread is gone".into()));
        }
        let queued_bytes = cmd.queued_bytes();
        if !try_reserve_bytes(
            &self.inner.command_bytes,
            queued_bytes,
            COMMAND_QUEUE_BYTE_CAPACITY,
        ) {
            self.record_stats(|stats| {
                stats.command_backpressure += 1;
                stats.command_byte_backpressure += 1;
            });
            return Err(NetError::Backpressure);
        }
        if self.inner.shutdown_requested.load(Ordering::Acquire) {
            release_bytes(&self.inner.command_bytes, queued_bytes);
            self.record_stats(|stats| stats.command_disconnected += 1);
            return Err(NetError::Transport("network thread is gone".into()));
        }
        match self.inner.cmd_tx.try_send(cmd) {
            Ok(()) => {
                if self.inner.shutdown_requested.load(Ordering::Acquire) {
                    self.record_stats(|stats| stats.command_disconnected += 1);
                    Err(NetError::Transport("network thread is gone".into()))
                } else {
                    Ok(())
                }
            }
            Err(flume::TrySendError::Full(_)) => {
                release_bytes(&self.inner.command_bytes, queued_bytes);
                self.record_stats(|stats| stats.command_backpressure += 1);
                Err(NetError::Backpressure)
            }
            Err(flume::TrySendError::Disconnected(_)) => {
                release_bytes(&self.inner.command_bytes, queued_bytes);
                self.record_stats(|stats| stats.command_disconnected += 1);
                Err(NetError::Transport("network thread is gone".into()))
            }
        }
    }

    pub(crate) fn connect(&self, addr: SocketAddr) -> Result<ConnectionId, NetError> {
        // Allocate engine-side id synchronously so the caller has a
        // handle right away. The handshake completes on the network
        // thread; the connection becomes "real" when the corresponding
        // `NetEvent::Connected` fires (or `NetEvent::Disconnected` on
        // failure).
        let raw = self
            .inner
            .next_engine_id
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let eng_id = ConnectionId(raw);
        self.send(NetCommand::Connect { eng_id, addr })?;
        Ok(eng_id)
    }

    pub(crate) fn start_with_transport(
        &self,
        role: SessionRole,
        addr: SocketAddr,
        transport: Option<TransportChoice>,
    ) -> Result<Option<ConnectionId>, NetError> {
        self.start_with_transport_inner(role, addr, transport, None)
    }

    /// Schedule a start and return a one-shot receipt used by authority FFI
    /// calls to confirm the local endpoint bind. The receipt is deliberately
    /// unavailable to client dialing, whose handshake remains asynchronous.
    pub(crate) fn start_with_transport_ack(
        &self,
        role: SessionRole,
        addr: SocketAddr,
        transport: Option<TransportChoice>,
    ) -> Result<flume::Receiver<Result<(), String>>, NetError> {
        let (acknowledgement, receipt) = flume::bounded(1);
        self.start_with_transport_inner(role, addr, transport, Some(acknowledgement))?;
        Ok(receipt)
    }

    fn start_with_transport_inner(
        &self,
        role: SessionRole,
        addr: SocketAddr,
        transport: Option<TransportChoice>,
        acknowledgement: Option<FlumeSender<Result<(), String>>>,
    ) -> Result<Option<ConnectionId>, NetError> {
        if role == SessionRole::Offline {
            return Err(NetError::Transport(
                "cannot start a session with the offline role".into(),
            ));
        }

        let (generation, client_conn, previous) = {
            let mut status = self.inner.session.lock().unwrap_or_else(|e| e.into_inner());
            if status.state != SessionState::Stopped {
                return Err(NetError::Transport(format!(
                    "cannot start {role:?} while session is {:?}",
                    status.state
                )));
            }
            reset_session_event_queues(&self.inner);
            self.inner
                .authoritative_client_id
                .store(0, Ordering::Release);
            let previous = *status;
            let next = status.generation.0.wrapping_add(1).max(1);
            let generation = SessionGeneration(next);
            let client_conn = (role == SessionRole::Client).then(|| {
                let raw = self
                    .inner
                    .next_engine_id
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                ConnectionId(raw)
            });
            *status = SessionStatus {
                role,
                state: SessionState::Starting,
                generation,
            };
            (generation, client_conn, previous)
        };

        if let Err(error) = self.send(NetCommand::Start {
            generation,
            role,
            addr,
            client_conn,
            transport: transport.map(Box::new),
            acknowledgement,
        }) {
            let mut status = self.inner.session.lock().unwrap_or_else(|e| e.into_inner());
            if status.generation == generation && status.state == SessionState::Starting {
                *status = previous;
            }
            return Err(error);
        }

        Ok(client_conn)
    }

    pub(crate) fn stop(&self) -> Result<(), NetError> {
        let (generation, previous) = {
            let mut status = self.inner.session.lock().unwrap_or_else(|e| e.into_inner());
            match status.state {
                SessionState::Stopped | SessionState::Stopping => return Ok(()),
                _ => {}
            }
            let previous = *status;
            status.state = SessionState::Stopping;
            (status.generation, previous)
        };
        if let Err(error) = self.send(NetCommand::Stop(generation)) {
            let mut status = self.inner.session.lock().unwrap_or_else(|e| e.into_inner());
            if status.generation == generation && status.state == SessionState::Stopping {
                *status = previous;
            }
            return Err(error);
        }
        Ok(())
    }

    pub(crate) fn status(&self) -> SessionStatus {
        *self.inner.session.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn authoritative_client_id(&self) -> Option<ConnectionId> {
        let raw = self.inner.authoritative_client_id.load(Ordering::Acquire);
        (raw != 0).then_some(ConnectionId(raw))
    }

    pub(crate) fn register_decoder<T: NetMessage>(&self) -> Result<(), NetError> {
        let inbox_handle = {
            let inboxes = self.inner.inboxes.lock().unwrap_or_else(|e| e.into_inner());
            inboxes.get(&T::type_id()).map(|_| ())
        };

        if inbox_handle.is_none() {
            // The inbox itself is installed by the plugin builder into the
            // `World`; here we just need to make sure a decoder exists so
            // that frames addressed to T get routed. The actual storage is
            // in NetInbox<T>'s shared queue, which the plugin builder will
            // also stash in the runtime via `attach_inbox`.
        }
        Ok(())
    }

    /// Attach a real per-`T` inbox shared queue so the runtime can push
    /// decoded `NetIncoming<T>` into it. Called by the plugin builder.
    pub(crate) fn attach_inbox<T: NetMessage>(
        &self,
        queue: Arc<Mutex<std::collections::VecDeque<NetIncoming<T>>>>,
    ) {
        let wire_budget = Arc::new(Mutex::new(TypedWireBudget::default()));
        let sync_budget: Arc<dyn Fn() + Send + Sync + 'static> = {
            let queue = queue.clone();
            let wire_budget = wire_budget.clone();
            let global_bytes = self.inner.typed_inbox_bytes.clone();
            Arc::new(move || {
                let queue = queue.lock().unwrap_or_else(|e| e.into_inner());
                let mut budget = wire_budget.lock().unwrap_or_else(|e| e.into_inner());
                reconcile_typed_wire_budget(queue.len(), &mut budget, &global_bytes);
            })
        };
        let decoder: DecoderFn = {
            let queue = queue.clone();
            let wire_budget = wire_budget.clone();
            let shared = self.inner.clone();
            Arc::new(
                move |from: ConnectionId,
                      channel: ChannelKind,
                      header: &FrameHeader,
                      payload: &[u8]| {
                    let payload_len = payload.len();
                    if payload_len > TYPED_INBOX_BYTE_CAPACITY {
                        record_typed_inbox_drops(&shared, 1, payload_len as u64);
                        return DecodeOutcome::Dropped;
                    }
                    let (mut dropped_messages, mut dropped_bytes) = (0u64, 0u64);
                    {
                        let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
                        let mut budget = wire_budget.lock().unwrap_or_else(|e| e.into_inner());
                        reconcile_typed_wire_budget(
                            queue.len(),
                            &mut budget,
                            &shared.typed_inbox_bytes,
                        );
                        while queue.len() >= INBOX_QUEUE_CAPACITY
                            || budget.bytes.saturating_add(payload_len) > TYPED_INBOX_BYTE_CAPACITY
                        {
                            let Some(_dropped) = queue.pop_front() else {
                                break;
                            };
                            let encoded_bytes = budget
                                .sizes
                                .pop_front()
                                .expect("typed inbox wire ledger drift");
                            budget.bytes -= encoded_bytes;
                            release_bytes(&shared.typed_inbox_bytes, encoded_bytes);
                            dropped_messages += 1;
                            dropped_bytes += encoded_bytes as u64;
                        }
                    }
                    record_typed_inbox_drops(&shared, dropped_messages, dropped_bytes);

                    let mut reserved = try_reserve_bytes(
                        &shared.typed_inbox_bytes,
                        payload_len,
                        TYPED_INBOX_GLOBAL_BYTE_CAPACITY,
                    );
                    if !reserved {
                        sync_all_typed_inbox_budgets(&shared);
                        reserved = try_reserve_bytes(
                            &shared.typed_inbox_bytes,
                            payload_len,
                            TYPED_INBOX_GLOBAL_BYTE_CAPACITY,
                        );
                    }
                    if !reserved {
                        record_typed_inbox_drops(&shared, 1, payload_len as u64);
                        return DecodeOutcome::Dropped;
                    }

                    let message = match codec::decode_payload::<T>(header, payload) {
                        Ok(message) => message,
                        Err(e) => {
                            release_bytes(&shared.typed_inbox_bytes, payload_len);
                            tracing::warn!(
                                target: "acacia_net",
                                "decode failed for type 0x{:016x}: {}",
                                header.type_id.raw(),
                                e
                            );
                            return DecodeOutcome::DecodeError;
                        }
                    };

                    let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
                    let mut budget = wire_budget.lock().unwrap_or_else(|e| e.into_inner());
                    reconcile_typed_wire_budget(
                        queue.len(),
                        &mut budget,
                        &shared.typed_inbox_bytes,
                    );
                    queue.push_back(NetIncoming {
                        from,
                        channel,
                        message,
                    });
                    budget.sizes.push_back(payload_len);
                    budget.bytes += payload_len;
                    DecodeOutcome::Routed
                },
            )
        };
        let mut map = self
            .inner
            .decoders
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        map.insert(T::type_id(), decoder);
        // Mark inbox present (sentinel).
        self.inner
            .inboxes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(T::type_id(), ErasedInboxHandle { sync_budget });
    }

    /// Get a clone of the raw inbox handle for `type_id`, or `None` if
    /// no raw inbox is registered for that wire id. Only used by the
    /// `ffi` feature today.
    #[cfg(feature = "ffi")]
    pub(crate) fn raw_inbox_handle(&self, type_id: MessageTypeId) -> Option<RawInboxQueue> {
        self.inner
            .raw_inboxes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&type_id)
            .cloned()
    }

    #[cfg(feature = "ffi")]
    pub(crate) fn new_raw_inbox(&self) -> RawInboxQueue {
        Arc::new(Mutex::new(RawInboxBuffer::new(
            self.inner.raw_inbox_budget.clone(),
        )))
    }

    /// Attach a raw-bytes inbox keyed by `MessageTypeId`. The C ABI uses
    /// this in place of `attach_inbox::<T>` so messages from C# never need
    /// a Rust-side `T` for decoding.
    #[cfg(feature = "ffi")]
    pub(crate) fn attach_raw_inbox(&self, type_id: MessageTypeId, queue: RawInboxQueue) {
        self.inner
            .raw_inboxes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(type_id, queue);
    }

    /// Returns true if a typed *or* raw inbox is currently registered for
    /// `type_id`. Used by the C ABI for an "already registered" check.
    #[cfg(feature = "ffi")]
    pub(crate) fn has_inbox(&self, type_id: MessageTypeId) -> bool {
        #[cfg(feature = "ffi")]
        if self
            .inner
            .raw_inboxes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(&type_id)
        {
            return true;
        }
        self.inner
            .inboxes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(&type_id)
    }

    #[cfg(feature = "tap")]
    pub(crate) fn attach_tap(&self, queue: Arc<Mutex<std::collections::VecDeque<RawInbound>>>) {
        *self.inner.tap.lock().unwrap_or_else(|e| e.into_inner()) = Some(queue);
        *self
            .inner
            .tap_budget
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = TypedWireBudget::default();
    }

    pub(crate) fn drain_events(&self) -> Vec<NetEvent> {
        self.inner
            .event_buffer
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
            .collect()
    }

    /// Destructively drain at most `capacity` C-ABI lifecycle events. Events
    /// beyond the requested capacity remain queued for the next call.
    #[cfg(feature = "ffi")]
    pub(crate) fn drain_ffi_events(&self, capacity: usize) -> Vec<NetEvent> {
        let mut events = self
            .inner
            .ffi_event_buffer
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let count = capacity.min(events.len());
        events.drain(..count).collect()
    }

    #[cfg(feature = "ffi")]
    pub(crate) fn event_drop_counts(&self) -> (u64, u64) {
        (
            self.engine_events_dropped(),
            self.inner.ffi_events_dropped.load(Ordering::Relaxed),
        )
    }

    pub(crate) fn engine_events_dropped(&self) -> u64 {
        self.inner.engine_events_dropped.load(Ordering::Relaxed)
    }

    pub(crate) fn authenticated_identity(&self, conn: ConnectionId) -> Option<ClientData> {
        self.inner
            .authenticated_clients
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .get(&conn)
            .cloned()
    }

    pub(crate) fn stats(&self) -> NetStats {
        self.inner
            .stats
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub(crate) fn record_stats(&self, f: impl FnOnce(&mut NetStats)) {
        f(&mut self.inner.stats.lock().unwrap_or_else(|e| e.into_inner()));
    }
}

/// Driver loop: owns the transport. Runs on the network thread. Each
/// `pump` call drains the command queue, polls the transport, and feeds
/// decoded payloads into the appropriate inbox queues.
pub(crate) struct NetDriver {
    factory: EndpointFactory,
    transport: Option<ActiveTransport>,
    /// Map engine-side `ConnectionId` <-> transport-side opaque ids.
    eng_to_tport: HashMap<ConnectionId, u64>,
    tport_to_eng: HashMap<u64, ConnectionId>,
    cmd_rx: Receiver<NetCommand>,
    shared: Arc<RuntimeShared>,
    active_generation: Option<SessionGeneration>,
    /// Initial upstream link for a client session. Only this authenticated
    /// authority may assign the local authoritative client identity.
    client_authority_conn: Option<ConnectionId>,
    /// A client transport has completed TLS and application authentication,
    /// but is not public until the authority's identity assignment arrives.
    pending_client_connected: Option<(ConnectionId, std::net::SocketAddr)>,
    /// W8.5 fix A5: engine-side connection ids that have been issued by
    /// `Connect` but not yet established. If `CancelConnect` arrives
    /// before the transport completes the handshake, the entry is
    /// removed and the eventual `TransportEvent::Connected` is ignored
    /// (the transport-level connection is then disconnected).
    pending_connects: std::collections::HashSet<ConnectionId>,
    /// Cancelled engine ids whose transport-level connection has not yet
    /// produced an event. Used to disconnect the resulting transport
    /// connection when it eventually arrives.
    ///
    /// W9 S-H4: entries are TTL-evicted after [`CANCELLED_CONNECT_TTL`]
    /// to bound memory growth if `cancel_connect` is called for ids the
    /// driver never observed (a buggy or hostile caller looping the FFI
    /// can otherwise grow this set without limit). Each entry carries
    /// its insertion `Instant`; the next `pump` drops expired entries.
    cancelled_connects: HashMap<ConnectionId, std::time::Instant>,
}

/// W9 S-H4: TTL for `cancelled_connects` entries. 60 seconds is long
/// enough that a slow QUIC handshake (the legitimate use-case) will
/// complete and prune the entry naturally; spurious cancels do not
/// accumulate.
const CANCELLED_CONNECT_TTL: std::time::Duration = std::time::Duration::from_secs(60);

impl NetDriver {
    pub(crate) fn new(
        factory: EndpointFactory,
        cmd_rx: Receiver<NetCommand>,
        shared: Arc<RuntimeShared>,
    ) -> Self {
        Self {
            factory,
            transport: None,
            eng_to_tport: HashMap::new(),
            tport_to_eng: HashMap::new(),
            cmd_rx,
            shared,
            active_generation: None,
            client_authority_conn: None,
            pending_client_connected: None,
            pending_connects: std::collections::HashSet::new(),
            cancelled_connects: HashMap::new(),
        }
    }

    /// One pump tick. Returns `false` when the driver should exit.
    pub(crate) fn pump(&mut self) -> bool {
        if self.shared.shutdown_requested.load(Ordering::Acquire) {
            while let Ok(command) = self.cmd_rx.try_recv() {
                release_bytes(&self.shared.command_bytes, command.queued_bytes());
            }
            if let Some(generation) = self.active_generation {
                self.stop_session(generation);
            } else {
                self.set_session_stopped();
            }
            return false;
        }

        // W9 S-H4: TTL-evict stale cancellation markers so a buggy
        // caller looping `cancel_connect(random_id)` cannot grow the
        // set without bound.
        let now = std::time::Instant::now();
        self.cancelled_connects
            .retain(|_, inserted_at| now.duration_since(*inserted_at) < CANCELLED_CONNECT_TTL);

        // 1) Apply queued commands.
        while let Ok(cmd) = self.cmd_rx.try_recv() {
            release_bytes(&self.shared.command_bytes, cmd.queued_bytes());
            match cmd {
                NetCommand::Start {
                    generation,
                    role,
                    addr,
                    client_conn,
                    transport,
                    acknowledgement,
                } => {
                    self.client_authority_conn = None;
                    self.pending_client_connected = None;
                    self.shared
                        .authoritative_client_id
                        .store(0, Ordering::Release);
                    if self.transport.is_some() {
                        self.fail_start(
                            generation,
                            client_conn,
                            "a transport is already active".into(),
                            acknowledgement,
                        );
                        continue;
                    }
                    if let Some(transport) = transport {
                        self.factory.reconfigure(*transport);
                    }
                    let mode = match role {
                        SessionRole::Client => EndpointMode::Client,
                        SessionRole::Server | SessionRole::Host => EndpointMode::Server,
                        SessionRole::Offline => {
                            self.fail_start(
                                generation,
                                client_conn,
                                "offline is not a startable role".into(),
                                acknowledgement,
                            );
                            continue;
                        }
                    };
                    let mut transport = match self.factory.open(mode, addr) {
                        Ok(transport) => transport,
                        Err(error) => {
                            self.fail_start(
                                generation,
                                client_conn,
                                error.to_string(),
                                acknowledgement,
                            );
                            continue;
                        }
                    };
                    self.active_generation = Some(generation);
                    match role {
                        SessionRole::Client => {
                            let eng_id = client_conn.expect("client start has connection id");
                            self.client_authority_conn = Some(eng_id);
                            self.record_stats(|stats| stats.connect_commands += 1);
                            self.pending_connects.insert(eng_id);
                            match transport.connect(addr) {
                                Ok(tp) => {
                                    self.eng_to_tport.insert(eng_id, tp);
                                    self.tport_to_eng.insert(tp, eng_id);
                                    self.transport = Some(transport);
                                    self.set_session_state(
                                        generation,
                                        role,
                                        SessionState::Connecting,
                                    );
                                }
                                Err(error) => {
                                    self.pending_connects.remove(&eng_id);
                                    self.active_generation = None;
                                    self.fail_start(
                                        generation,
                                        Some(eng_id),
                                        format!("connect: {error}"),
                                        acknowledgement,
                                    );
                                }
                            }
                        }
                        SessionRole::Server | SessionRole::Host => {
                            self.transport = Some(transport);
                            self.set_session_state(generation, role, SessionState::Listening);
                            if let Some(acknowledgement) = acknowledgement {
                                let _ = acknowledgement.try_send(Ok(()));
                            }
                        }
                        SessionRole::Offline => unreachable!(),
                    }
                }
                NetCommand::Stop(generation) => {
                    self.stop_session(generation);
                }
                NetCommand::Connect { eng_id, addr } => {
                    self.record_stats(|stats| stats.connect_commands += 1);
                    // W8.5 fix A5: drop the connect entirely if cancelled
                    // before the network thread even got to it.
                    if self.cancelled_connects.remove(&eng_id).is_some() {
                        continue;
                    }
                    self.pending_connects.insert(eng_id);
                    let Some(transport) = self.transport.as_mut() else {
                        self.pending_connects.remove(&eng_id);
                        self.push_event(NetEvent::Error {
                            conn: Some(eng_id),
                            error: "connect: network session is stopped".into(),
                        });
                        continue;
                    };
                    match transport.connect(addr) {
                        Ok(tp) => {
                            self.eng_to_tport.insert(eng_id, tp);
                            self.tport_to_eng.insert(tp, eng_id);
                        }
                        Err(e) => {
                            self.pending_connects.remove(&eng_id);
                            self.push_event(NetEvent::Error {
                                conn: Some(eng_id),
                                error: format!("connect: {e}"),
                            });
                        }
                    }
                }
                NetCommand::CancelConnect(eng_id) => {
                    self.record_stats(|stats| stats.cancel_connect_commands += 1);
                    // W8.5 fix A5: cancel a pending connect.
                    //
                    // Case 1: the connect command has not yet been processed
                    //         by this driver (the command sits in the queue
                    //         after this CancelConnect).  Mark as cancelled
                    //         so the Connect arm below sees it and skips.
                    // Case 2: the connect has been issued but no transport
                    //         event has fired yet.  Eagerly disconnect the
                    //         transport mapping if present; otherwise mark
                    //         as cancelled so the eventual Connected event
                    //         triggers a disconnect.
                    // Case 3: the connection is already live.  Same as
                    //         Disconnect.
                    let was_pending = self.pending_connects.remove(&eng_id);
                    if let Some(tp) = self.eng_to_tport.remove(&eng_id) {
                        self.tport_to_eng.remove(&tp);
                        if let Some(transport) = self.transport.as_mut() {
                            transport.disconnect(tp);
                        }
                    } else if was_pending {
                        // Connect issued but no transport mapping yet:
                        // mark cancellation so the Connected event drops it.
                        self.cancelled_connects
                            .insert(eng_id, std::time::Instant::now());
                    } else {
                        // Connect command might still be sitting in the
                        // queue behind us; mark cancellation so we drop
                        // it when it pops.
                        self.cancelled_connects
                            .insert(eng_id, std::time::Instant::now());
                    }
                }
                NetCommand::Disconnect(conn) => {
                    self.record_stats(|stats| stats.disconnect_commands += 1);
                    if let Some(tp) = self.eng_to_tport.get(&conn).copied() {
                        if let Some(transport) = self.transport.as_mut() {
                            transport.disconnect(tp);
                        }
                    }
                }
                NetCommand::Send {
                    conn,
                    channel,
                    bytes,
                } => {
                    self.record_stats(|stats| stats.send_commands += 1);
                    if self.client_authority_conn == Some(conn)
                        && self.shared.authoritative_client_id.load(Ordering::Acquire) == 0
                    {
                        self.report_error(
                            Some(conn),
                            TransportError::Other(
                                "connection is awaiting authoritative identity assignment".into(),
                            ),
                        );
                        continue;
                    }
                    if let Some(tp) = self.eng_to_tport.get(&conn).copied() {
                        let len = bytes.len() as u64;
                        match self.transport.as_mut() {
                            Some(transport) => match transport.send(tp, channel, bytes) {
                                Ok(()) => self.record_stats(|stats| {
                                    stats.frames_sent += 1;
                                    stats.bytes_sent += len;
                                }),
                                Err(error) => self.report_error(Some(conn), error),
                            },
                            None => self.report_error(Some(conn), TransportError::Closed),
                        }
                    } else {
                        self.report_error(
                            Some(conn),
                            TransportError::UnknownConnection(format!("{conn:?}")),
                        );
                    }
                }
                NetCommand::Broadcast { channel, bytes } => {
                    self.record_stats(|stats| stats.broadcast_commands += 1);
                    let targets: Vec<(ConnectionId, u64)> = self
                        .eng_to_tport
                        .iter()
                        .filter(|(eng, _)| {
                            self.client_authority_conn != Some(**eng)
                                || self.shared.authoritative_client_id.load(Ordering::Acquire) != 0
                        })
                        .map(|(eng, tp)| (*eng, *tp))
                        .collect();
                    for (eng, tp) in targets {
                        let len = bytes.len() as u64;
                        match self.transport.as_mut() {
                            Some(transport) => match transport.send(tp, channel, bytes.clone()) {
                                Ok(()) => self.record_stats(|stats| {
                                    stats.frames_sent += 1;
                                    stats.bytes_sent += len;
                                }),
                                Err(error) => self.report_error(Some(eng), error),
                            },
                            None => self.report_error(Some(eng), TransportError::Closed),
                        }
                    }
                }
            }
        }

        // 2) Poll the transport.
        let mut events = Vec::new();
        if let Some(transport) = self.transport.as_mut() {
            let mut ctx = TransportContext::new(&mut events, Duration::from_millis(0));
            transport.poll(&mut ctx);
        }

        // 3) Dispatch events.
        for ev in events {
            match ev {
                TransportEvent::Connected { conn: tp, addr } => {
                    let client_data = self
                        .transport
                        .as_mut()
                        .and_then(|transport| transport.take_client_data(tp));
                    // If this transport id already maps to an engine id
                    // (we initiated the connect), reuse it; otherwise
                    // allocate a fresh one (we accepted).
                    let (eng, accepted) = match self.tport_to_eng.get(&tp).copied() {
                        Some(e) => (e, false),
                        None => {
                            let e = self.alloc_engine_id();
                            self.eng_to_tport.insert(e, tp);
                            self.tport_to_eng.insert(tp, e);
                            (e, true)
                        }
                    };
                    // W8.5 fix A5: if the connect was cancelled while in
                    // flight, tear it down immediately. The caller does
                    // not get a Connected event; the engine-side id is
                    // not exposed as a "live" connection.
                    self.pending_connects.remove(&eng);
                    if self.cancelled_connects.remove(&eng).is_some() {
                        if let Some(tp) = self.eng_to_tport.remove(&eng) {
                            self.tport_to_eng.remove(&tp);
                            if let Some(transport) = self.transport.as_mut() {
                                transport.disconnect(tp);
                            }
                        }
                        continue;
                    }
                    let status = self.session_status();
                    if accepted && matches!(status.role, SessionRole::Server | SessionRole::Host) {
                        if let Err(error) = self.send_client_identity_assignment(tp, eng) {
                            self.eng_to_tport.remove(&eng);
                            self.tport_to_eng.remove(&tp);
                            if let Some(transport) = self.transport.as_mut() {
                                transport.disconnect(tp);
                            }
                            self.report_error(
                                Some(eng),
                                TransportError::Other(format!(
                                    "authoritative client identity handshake failed: {error}"
                                )),
                            );
                            continue;
                        }
                        if let Some(client_data) = client_data {
                            self.shared
                                .authenticated_clients
                                .lock()
                                .unwrap_or_else(|error| error.into_inner())
                                .insert(eng, client_data);
                        }
                    }
                    if status.role == SessionRole::Client && self.client_authority_conn == Some(eng)
                    {
                        self.pending_client_connected = Some((eng, addr));
                    } else {
                        self.push_event(NetEvent::Connected { conn: eng, addr });
                        self.record_stats(|stats| stats.connections_opened += 1);
                    }
                    if status.role == SessionRole::Client && self.client_authority_conn != Some(eng)
                    {
                        self.set_session_state(
                            status.generation,
                            SessionRole::Client,
                            SessionState::Running,
                        );
                    }
                }
                TransportEvent::Disconnected { conn: tp, reason } => {
                    if let Some(eng) = self.tport_to_eng.remove(&tp) {
                        self.eng_to_tport.remove(&eng);
                        self.shared
                            .authenticated_clients
                            .lock()
                            .unwrap_or_else(|error| error.into_inner())
                            .remove(&eng);
                        self.pending_connects.remove(&eng);
                        if self.client_authority_conn == Some(eng) {
                            self.client_authority_conn = None;
                            self.pending_client_connected = None;
                            self.shared
                                .authoritative_client_id
                                .store(0, Ordering::Release);
                        }
                        self.push_event(NetEvent::Disconnected { conn: eng, reason });
                        self.record_stats(|stats| stats.connections_closed += 1);
                    }
                }
                TransportEvent::Received {
                    conn: tp,
                    channel,
                    bytes,
                } => {
                    let eng = match self.tport_to_eng.get(&tp).copied() {
                        Some(e) => e,
                        None => continue,
                    };
                    self.handle_inbound(eng, channel, bytes);
                }
            }
        }

        let status = self.session_status();
        if status.role == SessionRole::Client
            && matches!(
                status.state,
                SessionState::Connecting | SessionState::Running
            )
            && self.eng_to_tport.is_empty()
            && self.pending_connects.is_empty()
        {
            self.transport = None;
            self.active_generation = None;
            self.client_authority_conn = None;
            self.pending_client_connected = None;
            self.shared
                .authoritative_client_id
                .store(0, Ordering::Release);
            self.shared
                .authenticated_clients
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .clear();
            self.set_session_stopped_if(status.generation);
        }

        true
    }

    fn send_client_identity_assignment(
        &mut self,
        transport_conn: u64,
        authoritative_id: ConnectionId,
    ) -> Result<(), TransportError> {
        let frame = codec::encode_assign_client_id(authoritative_id.0);
        self.transport.as_mut().ok_or(TransportError::Closed)?.send(
            transport_conn,
            ChannelKind::ReliableOrdered,
            frame,
        )
    }

    fn fail_start(
        &mut self,
        generation: SessionGeneration,
        conn: Option<ConnectionId>,
        mut error: String,
        acknowledgement: Option<FlumeSender<Result<(), String>>>,
    ) {
        truncate_utf8(&mut error, crate::core::net::NET_EVENT_DETAIL_CAPACITY);
        self.transport = None;
        self.active_generation = None;
        self.client_authority_conn = None;
        self.pending_client_connected = None;
        self.shared
            .authoritative_client_id
            .store(0, Ordering::Release);
        self.shared
            .authenticated_clients
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clear();
        self.eng_to_tport.clear();
        self.tport_to_eng.clear();
        self.pending_connects.clear();
        self.set_session_stopped_if(generation);
        self.record_stats(|stats| stats.transport_errors += 1);
        if let Some(acknowledgement) = acknowledgement {
            let _ = acknowledgement.try_send(Err(error.clone()));
        }
        self.push_event(NetEvent::Error { conn, error });
    }

    fn stop_session(&mut self, generation: SessionGeneration) {
        if self.active_generation != Some(generation) {
            self.set_session_stopped_if(generation);
            return;
        }

        let connections: Vec<(ConnectionId, u64)> = self
            .eng_to_tport
            .iter()
            .map(|(engine, transport)| (*engine, *transport))
            .collect();
        if let Some(transport) = self.transport.as_mut() {
            for (_, conn) in &connections {
                transport.disconnect(*conn);
            }
        }
        self.transport = None;
        self.active_generation = None;
        self.client_authority_conn = None;
        self.pending_client_connected = None;
        self.shared
            .authoritative_client_id
            .store(0, Ordering::Release);
        self.shared
            .authenticated_clients
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .clear();
        self.eng_to_tport.clear();
        self.tport_to_eng.clear();
        self.pending_connects.clear();
        self.cancelled_connects.clear();
        for (conn, _) in connections {
            self.push_event(NetEvent::Disconnected {
                conn,
                reason: crate::core::error::DisconnectReason::LocalClose,
            });
            self.record_stats(|stats| stats.connections_closed += 1);
        }
        self.set_session_stopped_if(generation);
    }

    fn session_status(&self) -> SessionStatus {
        *self
            .shared
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    fn set_session_state(
        &self,
        generation: SessionGeneration,
        role: SessionRole,
        state: SessionState,
    ) {
        let mut status = self
            .shared
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if status.generation == generation {
            *status = SessionStatus {
                role,
                state,
                generation,
            };
        }
    }

    fn set_session_stopped_if(&self, generation: SessionGeneration) {
        let mut status = self
            .shared
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if status.generation == generation {
            *status = SessionStatus {
                role: SessionRole::Offline,
                state: SessionState::Stopped,
                generation,
            };
            self.shared
                .authoritative_client_id
                .store(0, Ordering::Release);
        }
    }

    fn set_session_stopped(&self) {
        let mut status = self
            .shared
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        status.role = SessionRole::Offline;
        status.state = SessionState::Stopped;
        self.shared
            .authoritative_client_id
            .store(0, Ordering::Release);
    }

    fn handle_inbound(&mut self, from: ConnectionId, channel: ChannelKind, bytes: Bytes) {
        // The bytes may contain one or more length-prefixed frames; the
        // transport already de-framed at the QUIC stream level, but the
        // codec frames sit on top. Decode all frames we can.
        let payload_len = bytes.len() as u64;
        self.record_stats(|stats| {
            stats.transport_payloads_received += 1;
            stats.bytes_received += payload_len;
        });
        let mut buf = bytes;
        loop {
            match codec::try_decode_frame(&mut buf) {
                Ok(Some(frame)) => {
                    self.record_stats(|stats| stats.frames_received += 1);
                    match codec::decode_internal_control(&frame.header, &frame.payload) {
                        Ok(Some(control)) => {
                            if let Err(error) = self.apply_internal_control(from, channel, control)
                            {
                                self.disconnect_protocol_violation(from, error);
                                return;
                            }
                            continue;
                        }
                        Ok(None) => {}
                        Err(error) => {
                            self.disconnect_protocol_violation(
                                from,
                                format!("invalid internal control frame: {error}"),
                            );
                            return;
                        }
                    }
                    if self
                        .pending_client_connected
                        .as_ref()
                        .is_some_and(|(pending, _)| *pending == from)
                    {
                        self.disconnect_protocol_violation(
                            from,
                            "gameplay frame arrived before authoritative identity assignment"
                                .into(),
                        );
                        return;
                    }
                    // Tap (always logs the raw frame regardless of typed
                    // registration).
                    #[cfg(feature = "tap")]
                    {
                        if let Some(tap) = self
                            .shared
                            .tap
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .as_ref()
                        {
                            let raw = RawInbound {
                                from,
                                type_id: frame.header.type_id,
                                channel,
                                bytes: frame.payload.clone(),
                            };
                            let (messages_dropped, bytes_dropped) =
                                push_bounded_tap(&self.shared, tap, raw);
                            if messages_dropped > 0 {
                                self.record_stats(|stats| {
                                    stats.tap_messages_dropped += messages_dropped;
                                    stats.tap_bytes_dropped += bytes_dropped;
                                });
                            }
                        }
                    }

                    // Raw inbox first: if the C ABI registered a raw
                    // inbox for this type, push the payload there. The C#
                    // side decodes it. We *also* run the typed decoder
                    // when one is present so a Rust system observing the
                    // same type continues to work (rare in practice;
                    // useful for tests that probe both surfaces).
                    #[cfg(feature = "ffi")]
                    let raw_inbox = self
                        .shared
                        .raw_inboxes
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .get(&frame.header.type_id)
                        .cloned();
                    #[cfg(feature = "ffi")]
                    let raw_routed = raw_inbox.is_some();
                    #[cfg(not(feature = "ffi"))]
                    let raw_routed = false;
                    #[cfg(feature = "ffi")]
                    if let Some(queue) = raw_inbox {
                        let mut q = queue.lock().unwrap_or_else(|e| e.into_inner());
                        let outcome = q.push(from, channel, &frame.payload);
                        self.record_stats(|stats| {
                            if outcome.stored {
                                stats.raw_messages_routed += 1;
                            }
                            stats.raw_inbox_messages_dropped += outcome.messages_dropped;
                            stats.raw_inbox_bytes_dropped += outcome.bytes_dropped;
                        });
                    }

                    let decoder = self
                        .shared
                        .decoders
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .get(&frame.header.type_id)
                        .cloned();
                    match decoder {
                        Some(decoder) => {
                            match decoder(from, channel, &frame.header, &frame.payload) {
                                DecodeOutcome::Routed => {
                                    self.record_stats(|stats| stats.typed_messages_routed += 1);
                                }
                                DecodeOutcome::DecodeError => {
                                    self.record_stats(|stats| stats.typed_decode_errors += 1);
                                }
                                DecodeOutcome::Dropped => {}
                            }
                        }
                        None if raw_routed => {
                            // Handled by the raw inbox above; no warning.
                        }
                        None => {
                            self.record_stats(|stats| stats.unknown_message_ids += 1);
                            // W10 #15: name the likely cause -- the receiver
                            // never called `NetPlugin::recv::<T>()` /
                            // `register_recv` / `OnMessage<T>`, so neither a
                            // typed decoder nor a raw inbox is registered for
                            // this wire id.
                            tracing::warn!(
                                target: "acacia_net",
                                "unknown MessageTypeId 0x{:016x} from {:?}, dropping; \
                                 no typed decoder or raw inbox is registered \
                                 (did the receiver call recv::<T>() / OnMessage<T>?)",
                                frame.header.type_id.raw(),
                                from
                            );
                        }
                    }
                }
                Ok(None) => {
                    // Partial frame -- the QUIC layer should have given us
                    // a whole frame per Received event (stream reader
                    // de-frames length-prefixed). If we see partial here
                    // it's a transport bug. Drop the remainder loudly.
                    if !buf.is_empty() {
                        self.record_stats(|stats| stats.partial_frames += 1);
                        tracing::warn!(
                            target: "acacia_net",
                            "leftover {} bytes in frame from {:?} -- transport gave partial frame",
                            buf.len(),
                            from
                        );
                    }
                    break;
                }
                Err(e) => {
                    self.record_stats(|stats| stats.frame_decode_errors += 1);
                    tracing::warn!(
                        target: "acacia_net",
                        "frame decode error from {:?}: {}",
                        from,
                        e
                    );
                    break;
                }
            }
            if buf.is_empty() {
                break;
            }
        }
    }

    fn apply_internal_control(
        &mut self,
        from: ConnectionId,
        transport_channel: ChannelKind,
        control: codec::InternalControlFrame,
    ) -> Result<(), String> {
        if transport_channel != ChannelKind::ReliableOrdered {
            return Err("identity assignment arrived on a non-reliable channel".into());
        }
        let status = self.session_status();
        if status.role != SessionRole::Client || self.client_authority_conn != Some(from) {
            return Err("identity assignment came from a non-authority connection".into());
        }
        let codec::InternalControlFrame::AssignClientId(authoritative_id) = control;
        match self.shared.authoritative_client_id.compare_exchange(
            0,
            authoritative_id,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => {
                if let Some((conn, addr)) = self.pending_client_connected.take() {
                    if conn != from {
                        return Err("identity assignment did not match the pending authority".into());
                    }
                    self.push_event(NetEvent::Connected { conn, addr });
                    self.record_stats(|stats| stats.connections_opened += 1);
                    self.set_session_state(
                        status.generation,
                        SessionRole::Client,
                        SessionState::Running,
                    );
                }
                Ok(())
            }
            Err(existing) if existing == authoritative_id => Ok(()),
            Err(existing) => Err(format!(
                "authority changed the assigned client identity from {existing} to {authoritative_id}"
            )),
        }
    }

    fn disconnect_protocol_violation(&mut self, from: ConnectionId, mut detail: String) {
        truncate_utf8(&mut detail, crate::core::net::NET_EVENT_DETAIL_CAPACITY);
        self.record_stats(|stats| {
            stats.frame_decode_errors += 1;
            stats.transport_errors += 1;
        });
        self.push_event(NetEvent::Error {
            conn: Some(from),
            error: detail.clone(),
        });

        let Some(transport_conn) = self.eng_to_tport.remove(&from) else {
            return;
        };
        self.tport_to_eng.remove(&transport_conn);
        self.shared
            .authenticated_clients
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .remove(&from);
        self.pending_connects.remove(&from);
        if self.client_authority_conn == Some(from) {
            self.client_authority_conn = None;
            self.pending_client_connected = None;
            self.shared
                .authoritative_client_id
                .store(0, Ordering::Release);
        }
        if let Some(transport) = self.transport.as_mut() {
            transport.disconnect(transport_conn);
        }
        self.push_event(NetEvent::Disconnected {
            conn: from,
            reason: DisconnectReason::Lost(detail),
        });
        self.record_stats(|stats| stats.connections_closed += 1);
    }

    fn alloc_engine_id(&self) -> ConnectionId {
        let id = self
            .shared
            .next_engine_id
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        ConnectionId(id)
    }

    fn push_event(&self, ev: NetEvent) {
        let ev = bound_event_detail(ev);
        #[cfg(feature = "ffi")]
        let engine_event = ev.clone();
        #[cfg(not(feature = "ffi"))]
        let engine_event = ev;
        let engine_dropped = push_bounded_event(
            &self.shared.event_buffer,
            crate::core::net::ENGINE_EVENT_QUEUE_CAPACITY,
            engine_event,
        );
        if engine_dropped {
            self.shared
                .engine_events_dropped
                .fetch_add(1, Ordering::Relaxed);
        }
        #[cfg(feature = "ffi")]
        {
            let ffi_dropped = push_bounded_event(
                &self.shared.ffi_event_buffer,
                crate::core::net::FFI_EVENT_QUEUE_CAPACITY,
                ev,
            );
            if ffi_dropped {
                self.shared
                    .ffi_events_dropped
                    .fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    fn report_error(&self, conn: Option<ConnectionId>, err: TransportError) {
        self.record_stats(|stats| stats.transport_errors += 1);
        self.push_event(NetEvent::Error {
            conn,
            error: format!("{err}"),
        });
    }

    fn record_stats(&self, f: impl FnOnce(&mut NetStats)) {
        f(&mut self.shared.stats.lock().unwrap_or_else(|e| e.into_inner()));
    }
}

/// Push into a fixed-capacity lifecycle queue. On overflow the oldest record
/// is discarded so the newest transport state is retained. Returns whether a
/// record was dropped, allowing an independent observable counter without
/// recursively trying to enqueue an overflow event.
fn push_bounded_event(queue: &Mutex<VecDeque<NetEvent>>, capacity: usize, event: NetEvent) -> bool {
    debug_assert!(capacity > 0);
    let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
    let dropped = if queue.len() >= capacity {
        queue.pop_front();
        true
    } else {
        false
    };
    queue.push_back(event);
    dropped
}

fn reset_session_event_queues(shared: &RuntimeShared) {
    shared
        .event_buffer
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    #[cfg(feature = "ffi")]
    shared
        .ffi_event_buffer
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    shared.engine_events_dropped.store(0, Ordering::Relaxed);
    #[cfg(feature = "ffi")]
    shared.ffi_events_dropped.store(0, Ordering::Relaxed);
}

fn bound_event_detail(mut event: NetEvent) -> NetEvent {
    let detail = match &mut event {
        NetEvent::Disconnected {
            reason: crate::core::error::DisconnectReason::Lost(detail),
            ..
        }
        | NetEvent::Disconnected {
            reason: crate::core::error::DisconnectReason::AuthRejected(detail),
            ..
        }
        | NetEvent::Error { error: detail, .. } => Some(detail),
        NetEvent::Connected { .. }
        | NetEvent::Disconnected {
            reason:
                crate::core::error::DisconnectReason::LocalClose
                | crate::core::error::DisconnectReason::RemoteClose,
            ..
        } => None,
    };
    if let Some(detail) = detail {
        truncate_utf8(detail, crate::core::net::NET_EVENT_DETAIL_CAPACITY);
    }
    event
}

fn truncate_utf8(value: &mut String, capacity: usize) {
    if value.len() <= capacity {
        return;
    }
    let mut end = capacity;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    value.truncate(end);
}

#[cfg(feature = "tap")]
fn push_bounded_tap(
    shared: &RuntimeShared,
    queue: &Arc<Mutex<VecDeque<RawInbound>>>,
    raw: RawInbound,
) -> (u64, u64) {
    let payload_len = raw.bytes.len();
    let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
    let mut budget = shared.tap_budget.lock().unwrap_or_else(|e| e.into_inner());

    while budget.sizes.len() > queue.len() {
        let consumed = budget.sizes.pop_front().expect("tap ledger length checked");
        budget.bytes -= consumed;
    }
    debug_assert_eq!(budget.sizes.len(), queue.len(), "tap byte ledger drift");

    if payload_len > TAP_QUEUE_BYTE_CAPACITY {
        return (1, payload_len as u64);
    }

    let (mut messages_dropped, mut bytes_dropped) = (0u64, 0u64);
    while queue.len() >= TAP_QUEUE_CAPACITY
        || budget.bytes.saturating_add(payload_len) > TAP_QUEUE_BYTE_CAPACITY
    {
        let Some(_dropped) = queue.pop_front() else {
            break;
        };
        let encoded_bytes = budget
            .sizes
            .pop_front()
            .expect("tap queue and byte ledger drifted");
        budget.bytes -= encoded_bytes;
        messages_dropped += 1;
        bytes_dropped += encoded_bytes as u64;
    }
    queue.push_back(raw);
    budget.sizes.push_back(payload_len);
    budget.bytes += payload_len;
    (messages_dropped, bytes_dropped)
}

// ---------------------------------------------------------------------------
// Construction
// ---------------------------------------------------------------------------

enum RuntimeExecution {
    Local(Mutex<Option<Box<dyn FnMut() -> bool + Send>>>),
    Background(Mutex<Option<std::thread::JoinHandle<()>>>),
}

/// Owns the driver execution context and guarantees an idempotent shutdown.
pub(crate) struct RuntimeOwner {
    shared: Arc<RuntimeShared>,
    execution: RuntimeExecution,
    shutdown_result: OnceLock<Result<(), String>>,
    shutdown_failure_observed: AtomicBool,
}

impl RuntimeOwner {
    pub(crate) fn pump(&self) {
        if let RuntimeExecution::Local(pumper) = &self.execution {
            let mut guard = pumper.lock().unwrap_or_else(|e| e.into_inner());
            let keep_running = guard.as_mut().map(|pump| pump()).unwrap_or(false);
            if !keep_running {
                *guard = None;
            }
        }
    }

    pub(crate) fn shutdown(&self) -> Result<(), String> {
        let result = self.shutdown_unobserved();
        self.shutdown_failure_observed
            .store(true, Ordering::Release);
        result
    }

    pub(crate) fn shutdown_unobserved(&self) -> Result<(), String> {
        self.shutdown_result
            .get_or_init(|| self.perform_shutdown())
            .clone()
    }

    fn perform_shutdown(&self) -> Result<(), String> {
        let mut failures = Vec::new();
        self.shared
            .shutdown_requested
            .store(true, Ordering::Release);

        match &self.execution {
            RuntimeExecution::Local(_) => {
                if let Err(error) = self.pump_for_shutdown() {
                    failures.push(error);
                }
            }
            RuntimeExecution::Background(join) => {
                if let Some(join) = join.lock().unwrap_or_else(|e| e.into_inner()).take() {
                    if let Err(payload) = join.join() {
                        failures.push(format!(
                            "network driver thread panicked: {}",
                            runtime_panic_message(payload)
                        ));
                    }
                }
            }
        }
        if failures.is_empty() {
            Ok(())
        } else {
            Err(failures.join("; "))
        }
    }

    fn pump_for_shutdown(&self) -> Result<(), String> {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.pump())).map_err(|payload| {
            if let RuntimeExecution::Local(pumper) = &self.execution {
                *pumper.lock().unwrap_or_else(|e| e.into_inner()) = None;
            }
            format!(
                "network driver shutdown pump panicked: {}",
                runtime_panic_message(payload)
            )
        })
    }
}

impl Drop for RuntimeOwner {
    fn drop(&mut self) {
        if let Err(error) = self.shutdown_unobserved() {
            if !self.shutdown_failure_observed.load(Ordering::Acquire) {
                tracing::error!(
                    target: "acacia_net",
                    error = %error,
                    "unobserved network runtime shutdown failure"
                );
            }
        }
    }
}

fn runtime_panic_message(payload: Box<dyn std::any::Any + Send>) -> String {
    if let Some(message) = payload.downcast_ref::<&'static str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "panic with non-string payload".to_string()
    }
}

/// Build an inert runtime. The driver exists immediately so message
/// registration has a stable handle, but no transport endpoint is opened
/// until a `Start` command is pumped.
fn create_shared() -> (Arc<RuntimeShared>, Receiver<NetCommand>) {
    let (cmd_tx, cmd_rx) = flume::bounded::<NetCommand>(4096);
    let shared = Arc::new(RuntimeShared {
        cmd_tx,
        shutdown_requested: AtomicBool::new(false),
        decoders: Mutex::new(HashMap::new()),
        inboxes: Mutex::new(HashMap::new()),
        #[cfg(feature = "ffi")]
        raw_inboxes: Mutex::new(HashMap::new()),
        command_bytes: AtomicUsize::new(0),
        typed_inbox_bytes: Arc::new(AtomicUsize::new(0)),
        #[cfg(feature = "ffi")]
        raw_inbox_budget: Arc::new(RawInboxBudget::default()),
        event_buffer: Mutex::new(VecDeque::new()),
        #[cfg(feature = "ffi")]
        ffi_event_buffer: Mutex::new(VecDeque::new()),
        engine_events_dropped: std::sync::atomic::AtomicU64::new(0),
        #[cfg(feature = "ffi")]
        ffi_events_dropped: std::sync::atomic::AtomicU64::new(0),
        stats: Mutex::new(NetStats::default()),
        session: Mutex::new(SessionStatus::default()),
        authoritative_client_id: AtomicU64::new(0),
        authenticated_clients: Mutex::new(HashMap::new()),
        next_engine_id: std::sync::atomic::AtomicU64::new(1),
        #[cfg(feature = "tap")]
        tap: Mutex::new(None),
        #[cfg(feature = "tap")]
        tap_budget: Mutex::new(TypedWireBudget::default()),
    });
    (shared, cmd_rx)
}

pub(crate) fn create(
    factory: EndpointFactory,
    same_thread: bool,
) -> (NetRuntimeHandle, Arc<RuntimeOwner>) {
    let (shared, cmd_rx) = create_shared();
    let handle = NetRuntimeHandle {
        inner: shared.clone(),
    };

    let driver_shared = shared.clone();
    let execution = if same_thread {
        let mut driver = NetDriver::new(factory, cmd_rx, driver_shared);
        let pumper: Box<dyn FnMut() -> bool + Send> = Box::new(move || driver.pump());
        RuntimeExecution::Local(Mutex::new(Some(pumper)))
    } else {
        let join = std::thread::Builder::new()
            .name("acacia-net".into())
            .spawn(move || {
                let mut driver = NetDriver::new(factory, cmd_rx, driver_shared);
                while driver.pump() {
                    std::thread::sleep(Duration::from_millis(1));
                }
            })
            .expect("spawn network thread");
        RuntimeExecution::Background(Mutex::new(Some(join)))
    };
    let owner = Arc::new(RuntimeOwner {
        shared,
        execution,
        shutdown_result: OnceLock::new(),
        shutdown_failure_observed: AtomicBool::new(false),
    });
    (handle, owner)
}

/// Internal type used by the driver's address book; exported because
/// `NetCommand` references it.
type _NetCommandType = NetCommand;

impl std::fmt::Debug for NetCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NetCommand::Start {
                generation,
                role,
                addr,
                ..
            } => write!(f, "Start({generation:?}, {role:?}, {addr})"),
            NetCommand::Stop(generation) => write!(f, "Stop({generation:?})"),
            NetCommand::Connect { addr, .. } => write!(f, "Connect({addr})"),
            NetCommand::CancelConnect(c) => write!(f, "CancelConnect({c:?})"),
            NetCommand::Disconnect(c) => write!(f, "Disconnect({c:?})"),
            NetCommand::Send {
                conn,
                channel,
                bytes,
            } => {
                write!(
                    f,
                    "Send(conn={conn:?}, ch={channel:?}, {} bytes)",
                    bytes.len()
                )
            }
            NetCommand::Broadcast { channel, bytes } => {
                write!(f, "Broadcast(ch={channel:?}, {} bytes)", bytes.len())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::error::DisconnectReason;
    use serde::{Deserialize, Deserializer, Serialize};
    use std::sync::atomic::AtomicUsize;

    static DECODE_CALLS: AtomicUsize = AtomicUsize::new(0);

    #[derive(Serialize)]
    struct DecodeProbe(u8);

    impl<'de> Deserialize<'de> for DecodeProbe {
        fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
        where
            D: Deserializer<'de>,
        {
            DECODE_CALLS.fetch_add(1, Ordering::Relaxed);
            u8::deserialize(deserializer).map(Self)
        }
    }

    impl NetMessage for DecodeProbe {
        fn type_id() -> MessageTypeId {
            MessageTypeId(0xDEC0_DE01)
        }

        fn type_name() -> &'static str {
            "DecodeProbe"
        }
    }

    #[test]
    fn lifecycle_detail_is_bounded_on_utf8_boundary_before_queueing() {
        let original = "transport-é".repeat(256);
        let error = bound_event_detail(NetEvent::Error {
            conn: None,
            error: original.clone(),
        });
        let NetEvent::Error { error, .. } = error else {
            unreachable!()
        };
        assert_eq!(error.len(), crate::core::net::NET_EVENT_DETAIL_CAPACITY);
        assert!(original.starts_with(&error));

        let lost = bound_event_detail(NetEvent::Disconnected {
            conn: ConnectionId(1),
            reason: DisconnectReason::Lost(original.clone()),
        });
        let NetEvent::Disconnected {
            reason: DisconnectReason::Lost(lost),
            ..
        } = lost
        else {
            unreachable!()
        };
        assert_eq!(lost.len(), crate::core::net::NET_EVENT_DETAIL_CAPACITY);
        assert!(original.starts_with(&lost));
    }

    #[test]
    fn byte_reservation_rejects_over_budget_without_changing_counter() {
        let counter = AtomicUsize::new(0);
        assert!(try_reserve_bytes(&counter, 48, 64));
        assert!(!try_reserve_bytes(&counter, 17, 64));
        assert_eq!(counter.load(Ordering::Relaxed), 48);
        release_bytes(&counter, 48);
        assert_eq!(counter.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn runtime_shutdown_reports_join_failure_and_caches_result() {
        let (shared, _cmd_rx) = create_shared();
        let join = std::thread::spawn(|| panic!("driver exploded"));
        let owner = RuntimeOwner {
            shared,
            execution: RuntimeExecution::Background(Mutex::new(Some(join))),
            shutdown_result: OnceLock::new(),
            shutdown_failure_observed: AtomicBool::new(false),
        };

        let failure = owner
            .shutdown()
            .expect_err("shutdown must aggregate failures");

        assert!(
            failure.contains("network driver thread panicked: driver exploded"),
            "{failure}"
        );
        assert_eq!(owner.shutdown(), Err(failure));
    }

    #[test]
    fn shutdown_preserves_in_flight_command_byte_reservation_until_sender_releases_it() {
        let (shared, _cmd_rx) = create_shared();
        assert!(try_reserve_bytes(
            &shared.command_bytes,
            4096,
            COMMAND_QUEUE_BYTE_CAPACITY,
        ));
        let owner = RuntimeOwner {
            shared: shared.clone(),
            execution: RuntimeExecution::Local(Mutex::new(Some(Box::new(|| false)))),
            shutdown_result: OnceLock::new(),
            shutdown_failure_observed: AtomicBool::new(false),
        };

        owner.shutdown().expect("inert runtime shutdown");

        assert_eq!(shared.command_bytes.load(Ordering::Acquire), 4096);
        release_bytes(&shared.command_bytes, 4096);
        assert_eq!(shared.command_bytes.load(Ordering::Acquire), 0);
    }

    #[test]
    fn saturated_background_queue_is_discarded_before_driver_join() {
        let (shared, cmd_rx) = create_shared();
        let handle = NetRuntimeHandle {
            inner: shared.clone(),
        };
        for index in 0..4096 {
            handle
                .send(NetCommand::Broadcast {
                    channel: ChannelKind::ReliableOrdered,
                    bytes: Bytes::from(vec![index as u8]),
                })
                .expect("command queue must accept its full bounded capacity");
        }
        assert_eq!(shared.command_bytes.load(Ordering::Acquire), 4096);

        let driver_shared = shared.clone();
        let exited = Arc::new(AtomicBool::new(false));
        let exited_from_driver = exited.clone();
        let join = std::thread::spawn(move || {
            while !driver_shared.shutdown_requested.load(Ordering::Acquire) {
                std::thread::yield_now();
            }
            let mut driver =
                NetDriver::new(EndpointFactory::new(None, None), cmd_rx, driver_shared);
            while driver.pump() {}
            exited_from_driver.store(true, Ordering::Release);
        });
        let owner = RuntimeOwner {
            shared: shared.clone(),
            execution: RuntimeExecution::Background(Mutex::new(Some(join))),
            shutdown_result: OnceLock::new(),
            shutdown_failure_observed: AtomicBool::new(false),
        };

        owner.shutdown().expect("terminal driver join must succeed");

        assert!(exited.load(Ordering::Acquire));
        assert_eq!(shared.command_bytes.load(Ordering::Acquire), 0);
        assert!(matches!(
            handle.send(NetCommand::Disconnect(ConnectionId(1))),
            Err(NetError::Transport(message)) if message == "network thread is gone"
        ));
    }

    #[test]
    fn outbound_command_byte_pressure_returns_backpressure_and_is_counted() {
        let factory = EndpointFactory::new(None, None);
        let (handle, _owner) = create(factory, true);
        handle
            .inner
            .command_bytes
            .store(COMMAND_QUEUE_BYTE_CAPACITY, Ordering::Relaxed);
        let result = handle.send(NetCommand::Broadcast {
            channel: ChannelKind::ReliableOrdered,
            bytes: Bytes::from_static(b"x"),
        });
        assert!(matches!(result, Err(NetError::Backpressure)));
        let stats = handle.stats();
        assert_eq!(stats.command_backpressure, 1);
        assert_eq!(stats.command_byte_backpressure, 1);
        handle.inner.command_bytes.store(0, Ordering::Relaxed);
    }

    #[test]
    fn engine_event_overflow_is_observable_without_ffi() {
        let factory = EndpointFactory::new(None, None);
        let (handle, owner) = create(factory, true);
        let session = crate::core::net::NetworkSession::new(handle.clone(), owner);
        handle
            .inner
            .engine_events_dropped
            .store(3, Ordering::Relaxed);
        assert_eq!(session.engine_events_dropped(), 3);
    }

    #[cfg(feature = "ffi")]
    #[test]
    fn raw_inbox_releases_bytes_on_drain_and_rejects_global_pressure() {
        let budget = Arc::new(RawInboxBudget::default());
        let mut inbox = RawInboxBuffer::new(budget.clone());
        let stored = inbox.push(ConnectionId(1), ChannelKind::ReliableOrdered, &[1, 2, 3, 4]);
        assert!(stored.stored);
        assert_eq!(budget.total_bytes(), 4);
        assert!(inbox.pop_front().is_some());
        assert_eq!(budget.total_bytes(), 0);

        budget
            .total_bytes
            .store(RAW_INBOX_GLOBAL_BYTE_CAPACITY - 1, Ordering::Relaxed);
        let dropped = inbox.push(ConnectionId(2), ChannelKind::ReliableOrdered, &[5, 6]);
        assert!(!dropped.stored);
        assert_eq!(dropped.messages_dropped, 1);
        assert_eq!(dropped.bytes_dropped, 2);
    }

    #[cfg(feature = "ffi")]
    #[test]
    fn raw_inbox_flood_evicts_only_the_offender_and_drains_fairly() {
        let budget = Arc::new(RawInboxBudget::default());
        let mut inbox = RawInboxBuffer::new(budget);
        let offender = ConnectionId(1);
        let healthy = ConnectionId(2);
        for value in 0..RAW_INBOX_QUEUE_CAPACITY_PER_PEER {
            assert!(
                inbox
                    .push(offender, ChannelKind::ReliableOrdered, &[value as u8])
                    .stored
            );
        }
        assert!(
            inbox
                .push(healthy, ChannelKind::ReliableOrdered, b"healthy")
                .stored
        );

        let overflow = inbox.push(offender, ChannelKind::ReliableOrdered, b"newest");

        assert!(overflow.stored);
        assert_eq!(overflow.messages_dropped, 1);
        assert_eq!(inbox.len(), RAW_INBOX_QUEUE_CAPACITY_PER_PEER + 1);
        let first = inbox.pop_front().unwrap();
        let second = inbox.pop_front().unwrap();
        assert_eq!(first.0, offender);
        assert_eq!(second.0, healthy);
        assert_eq!(second.2, b"healthy");
    }

    #[cfg(feature = "ffi")]
    #[test]
    fn raw_inbox_peer_byte_limit_is_shared_across_message_types() {
        let budget = Arc::new(RawInboxBudget::default());
        let mut first_type = RawInboxBuffer::new(budget.clone());
        let mut second_type = RawInboxBuffer::new(budget.clone());
        let mut third_type = RawInboxBuffer::new(budget.clone());
        let offender = ConnectionId(1);
        let healthy = ConnectionId(2);
        let half_capacity = vec![0; RAW_INBOX_BYTE_CAPACITY_PER_PEER / 2];

        assert!(
            first_type
                .push(offender, ChannelKind::ReliableOrdered, &half_capacity)
                .stored
        );
        assert!(
            second_type
                .push(offender, ChannelKind::ReliableOrdered, &half_capacity)
                .stored
        );

        let offender_overflow =
            third_type.push(offender, ChannelKind::ReliableOrdered, b"overflow");
        assert!(!offender_overflow.stored);
        assert_eq!(offender_overflow.messages_dropped, 1);
        assert!(
            third_type
                .push(healthy, ChannelKind::ReliableOrdered, b"healthy")
                .stored
        );

        assert!(first_type.pop_front().is_some());
        assert!(
            third_type
                .push(offender, ChannelKind::ReliableOrdered, b"recovered")
                .stored
        );

        drop(first_type);
        drop(second_type);
        drop(third_type);
        assert_eq!(budget.total_bytes(), 0);
    }

    #[test]
    fn typed_decode_is_skipped_when_global_wire_budget_is_full() {
        assert_eq!(
            TYPED_INBOX_BYTE_CAPACITY,
            crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES
        );
        let factory = EndpointFactory::new(None, None);
        let (handle, _owner) = create(factory, true);
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        handle.attach_inbox::<DecodeProbe>(queue);
        handle
            .inner
            .typed_inbox_bytes
            .store(TYPED_INBOX_GLOBAL_BYTE_CAPACITY, Ordering::Relaxed);

        DECODE_CALLS.store(0, Ordering::Relaxed);
        let payload = bincode::serialize(&DecodeProbe(9)).unwrap();
        let header = FrameHeader {
            flags: 0,
            channel: ChannelKind::ReliableOrdered,
            type_id: DecodeProbe::type_id(),
            payload_len: payload.len() as u32,
        };
        let decoder = handle
            .inner
            .decoders
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&DecodeProbe::type_id())
            .cloned()
            .unwrap();
        assert!(matches!(
            decoder(
                ConnectionId(1),
                ChannelKind::ReliableOrdered,
                &header,
                &payload,
            ),
            DecodeOutcome::Dropped
        ));
        assert_eq!(DECODE_CALLS.load(Ordering::Relaxed), 0);
        let stats = handle.stats();
        assert_eq!(stats.typed_inbox_messages_dropped, 1);
        assert_eq!(stats.typed_inbox_bytes_dropped, payload.len() as u64);
    }

    #[cfg(feature = "tap")]
    #[test]
    fn tap_byte_budget_drops_oldest_and_reports_encoded_bytes() {
        let factory = EndpointFactory::new(None, None);
        let (handle, _owner) = create(factory, true);
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let full = RawInbound {
            from: ConnectionId(1),
            type_id: MessageTypeId(1),
            channel: ChannelKind::ReliableOrdered,
            bytes: Bytes::from(vec![0u8; TAP_QUEUE_BYTE_CAPACITY]),
        };
        assert_eq!(push_bounded_tap(&handle.inner, &queue, full), (0, 0));

        let newest = RawInbound {
            from: ConnectionId(2),
            type_id: MessageTypeId(2),
            channel: ChannelKind::ReliableOrdered,
            bytes: Bytes::from_static(b"x"),
        };
        assert_eq!(
            push_bounded_tap(&handle.inner, &queue, newest),
            (1, TAP_QUEUE_BYTE_CAPACITY as u64)
        );
        let queue = queue.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(queue.len(), 1);
        assert_eq!(queue.front().unwrap().from, ConnectionId(2));
    }
}
