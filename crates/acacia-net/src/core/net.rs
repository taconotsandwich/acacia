//! The `Net` resource and lifecycle events.
//!
//! `Net` is the engine-thread handle for the network thread. Game systems
//! call `net.listen`, `net.connect`, `net.disconnect`, and (for plugin
//! composition) `net.open_sender::<T>` / `net.open_recv::<T>`. The actual
//! I/O happens on the network thread, which `Net` communicates with via a
//! flume queue.

use std::any::TypeId;
use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use acacia_core::Resource;
use acacia_ecs::event::Event;
use bytes::{BufMut, Bytes, BytesMut};

use crate::core::channel::ChannelKind;
use crate::core::codec::{FRAME_HEADER_BYTES, MAX_FRAME_BYTES};
use crate::core::error::{DisconnectReason, NetError};
use crate::core::message::{MessageTypeId, NetMessage};
use crate::core::runtime::{NetCommand, NetRuntimeHandle, RawInboxQueue};
use crate::core::sender::Sender;

/// Opaque, copyable handle for a remote endpoint. The wire identifier is
/// transport-defined; the engine surface only sees `ConnectionId(u64)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ConnectionId(pub u64);

/// Lifecycle events for connections.
#[derive(Debug, Clone)]
pub enum NetEvent {
    Connected {
        conn: ConnectionId,
        addr: SocketAddr,
    },
    Disconnected {
        conn: ConnectionId,
        reason: DisconnectReason,
    },
    Error {
        conn: Option<ConnectionId>,
        error: String,
    },
}

impl Event for NetEvent {}

/// Runtime counters for the engine-facing network handle.
///
/// This is intentionally a snapshot type: [`Net::stats`] clones the current
/// counters out of the runtime, so reading stats never blocks the network
/// driver for longer than one mutex acquisition. Counters are monotonic until
/// the `Net` resource is rebuilt.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetStats {
    pub connect_commands: u64,
    pub cancel_connect_commands: u64,
    pub disconnect_commands: u64,
    pub send_commands: u64,
    pub broadcast_commands: u64,
    pub command_backpressure: u64,
    pub command_disconnected: u64,
    pub transport_errors: u64,
    pub connections_opened: u64,
    pub connections_closed: u64,
    pub frames_sent: u64,
    pub bytes_sent: u64,
    pub transport_payloads_received: u64,
    pub bytes_received: u64,
    pub frames_received: u64,
    pub frame_decode_errors: u64,
    pub partial_frames: u64,
    pub unknown_message_ids: u64,
    pub raw_messages_routed: u64,
    pub typed_messages_routed: u64,
    pub typed_decode_errors: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Registration {
    kind: ChannelKind,
    has_sender: bool,
    has_recv: bool,
}

#[derive(Default)]
pub(crate) struct NetState {
    /// Per-type wire registrations. Keyed by `MessageTypeId` so the
    /// network thread can dispatch incoming payloads. Mirrored by
    /// `by_type_id` for type-erased lookups.
    by_rust_type: HashMap<TypeId, Registration>,
    by_wire_type: HashMap<MessageTypeId, TypeId>,
    /// Channel kind a `MessageTypeId` is bound to. This is the single
    /// source of truth for "does (wire_id, channel) conflict?" — it is
    /// populated by *both* typed (`Net::register`) and raw
    /// (`Net::register_raw_*`) registration paths.
    by_wire_channel: HashMap<MessageTypeId, ChannelKind>,
    /// All currently-known connections.
    connections: Vec<ConnectionId>,
    /// W9 C-B2: set to `true` once `Net::listen` has been called. The
    /// FFI's `acacia_net_local_client_id` uses this to return the
    /// "I am the server" sentinel (`ClientId::None == 0`) rather than
    /// the first remote client's id.
    is_server: bool,
    /// W9 C-B3: per-address dedup map. A repeat `connect(addr)` while a
    /// previous dial is still in flight returns the same `ConnectionId`
    /// (instead of issuing a parallel dial). Cleared when the
    /// connection transitions to `Connected` or terminally fails.
    pending_dials: HashMap<SocketAddr, ConnectionId>,
}

/// Engine-facing handle for the network.
pub struct Net {
    pub(crate) state: Arc<Mutex<NetState>>,
    pub(crate) runtime: NetRuntimeHandle,
}

impl Resource for Net {}

impl Net {
    pub(crate) fn new(runtime: NetRuntimeHandle) -> Self {
        Self {
            state: Arc::new(Mutex::new(NetState::default())),
            runtime,
        }
    }

    /// Start listening on `addr`. Returns immediately; readiness surfaces
    /// as `NetEvent::Error` (failed) or implicitly via subsequent
    /// `Connected` events.
    pub fn listen(&self, addr: SocketAddr) -> Result<(), NetError> {
        // W9 C-B2: mark this app as the server side so the FFI's
        // `local_client_id` knows to return `ClientId::None` rather than
        // the first remote connection's id.
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.is_server = true;
        }
        self.runtime.send(NetCommand::Listen(addr))
    }

    /// Initiate a connection to `addr`. Returns a `ConnectionId` immediately
    /// (the actual handshake completes asynchronously and surfaces as
    /// `NetEvent::Connected`).
    ///
    /// **Idempotency (W9 C-B3):** if a previous `connect(addr)` issued
    /// the same `addr` has not yet resolved (no `Connected` /
    /// `Disconnected` / `Error` event observed for the connection), this
    /// returns the previously-issued `ConnectionId`. This prevents
    /// reconnect loops from accumulating parallel dials.
    pub fn connect(&self, addr: SocketAddr) -> Result<ConnectionId, NetError> {
        // W9 C-B3: check the pending-dial map first.
        {
            let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(existing) = st.pending_dials.get(&addr) {
                return Ok(*existing);
            }
        }
        let conn = self.runtime.connect(addr)?;
        {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.pending_dials.insert(addr, conn);
        }
        Ok(conn)
    }

    /// Close a connection. `NetEvent::Disconnected` follows.
    pub fn disconnect(&self, conn: ConnectionId) {
        let _ = self.runtime.send(NetCommand::Disconnect(conn));
    }

    /// W8.5 fix A5: cancel a pending `connect`. If the handshake has not
    /// yet completed the in-flight attempt is dropped; if it has, this is
    /// equivalent to `disconnect`.
    ///
    /// W9 C-B3: `connect(addr)` is now idempotent — repeated calls return
    /// the same `ConnectionId` while a dial is in flight. Reconnect
    /// loops therefore no longer accumulate parallel dials; explicit
    /// `cancel_connect` is only needed to abandon a dial without
    /// transitioning through the connected state.
    ///
    /// W10 #12: returns `Result` so the caller can distinguish "cancel
    /// posted" from "command queue closed". The dedup-map entry is
    /// always dropped first regardless of queue state.
    pub fn cancel_connect(&self, conn: ConnectionId) -> Result<(), NetError> {
        // Drop the dedup-map entry first so a subsequent `connect(addr)`
        // issues a fresh dial rather than returning the cancelled id.
        self.clear_pending_dial_for(conn);
        self.runtime.send(NetCommand::CancelConnect(conn))
    }

    /// Snapshot of currently-known connections.
    pub fn connections(&self) -> Vec<ConnectionId> {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .connections
            .clone()
    }

    /// Snapshot current runtime counters.
    pub fn stats(&self) -> NetStats {
        self.runtime.stats()
    }

    /// Open an outbound sender for type `T` on the given channel kind.
    ///
    /// Late-open is the plugin-composition path: plugins that add their own
    /// messages call this after `NetPlugin::build`. Returns
    /// `NetError::Conflict` if `T` was already opened with a different
    /// kind.
    pub fn open_sender<T: NetMessage>(&self, kind: ChannelKind) -> Result<Sender<T>, NetError> {
        self.register(TypeId::of::<T>(), T::type_id(), kind, true, false)?;
        Ok(Sender::new(self.runtime.clone(), kind))
    }

    /// Declare that this app receives messages of type `T` on the given
    /// channel kind. Inbound messages are surfaced via `Res<NetInbox<T>>`.
    ///
    /// **W3 limitation:** this records the registration on the `Net`
    /// resource so conflict detection works, but it does NOT install the
    /// `NetInbox<T>` resource into the `World` (this method has no `&mut
    /// World`). Use `NetPlugin::recv::<T>()` at plugin construction to get
    /// a working inbox. Late-open of recv-only types is a W4 follow-up
    /// once a plugin-composition use case lands.
    pub fn open_recv<T: NetMessage>(&self, kind: ChannelKind) -> Result<(), NetError> {
        self.register(TypeId::of::<T>(), T::type_id(), kind, false, true)?;
        // The runtime would also need a decoder closure for T -- which
        // requires the inbox storage, see W4.
        let _ = self.runtime.register_decoder::<T>();
        Ok(())
    }

    pub(crate) fn register(
        &self,
        rust_id: TypeId,
        wire_id: MessageTypeId,
        kind: ChannelKind,
        want_sender: bool,
        want_recv: bool,
    ) -> Result<(), NetError> {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        // Cross-namespace conflict: another registration (typed or raw)
        // already pinned this wire id to a different channel.
        if let Some(existing) = st.by_wire_channel.get(&wire_id) {
            if *existing != kind {
                return Err(NetError::Conflict);
            }
        }
        match st.by_rust_type.get_mut(&rust_id) {
            Some(existing) => {
                if existing.kind != kind {
                    return Err(NetError::Conflict);
                }
                if want_sender {
                    existing.has_sender = true;
                }
                if want_recv {
                    existing.has_recv = true;
                }
            }
            None => {
                st.by_rust_type.insert(
                    rust_id,
                    Registration {
                        kind,
                        has_sender: want_sender,
                        has_recv: want_recv,
                    },
                );
                st.by_wire_type.insert(wire_id, rust_id);
            }
        }
        st.by_wire_channel.insert(wire_id, kind);
        Ok(())
    }

    /// Raw-namespace counterpart of [`Net::register`]. Used by the C ABI
    /// for C# types that have no Rust `T`. Only the `by_wire_channel`
    /// map is touched; `by_rust_type` is reserved for typed
    /// registrations.
    pub(crate) fn register_raw_wire(
        &self,
        wire_id: MessageTypeId,
        kind: ChannelKind,
    ) -> Result<(), NetError> {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = st.by_wire_channel.get(&wire_id) {
            if *existing != kind {
                return Err(NetError::Conflict);
            }
        }
        st.by_wire_channel.insert(wire_id, kind);
        Ok(())
    }

    /// Send a pre-encoded payload addressed to `type_id`/`channel`.
    ///
    /// The C ABI uses this so C# code can ship bincode bytes its source
    /// generator produced without any Rust-side `T`. The caller must have
    /// previously called [`Net::register_raw_send`] (or
    /// [`Net::register_raw_recv`]) with the same `(type_id, channel)`
    /// pair so the channel-kind conflict detector and Rust-side wire
    /// registrations stay coherent.
    ///
    /// Frame layout matches [`crate::core::codec`] exactly so a peer
    /// using the typed `Sender<T>` decodes interchangeably with one using
    /// `send_raw`.
    pub fn send_raw(
        &self,
        conn: ConnectionId,
        type_id: MessageTypeId,
        channel: ChannelKind,
        payload: &[u8],
    ) -> Result<(), NetError> {
        let bytes = encode_raw_frame(type_id, channel, payload)?;
        self.runtime.send(NetCommand::Send {
            conn,
            channel,
            bytes,
        })
    }

    /// Broadcast variant of [`Net::send_raw`].
    pub fn broadcast_raw(
        &self,
        type_id: MessageTypeId,
        channel: ChannelKind,
        payload: &[u8],
    ) -> Result<(), NetError> {
        let bytes = encode_raw_frame(type_id, channel, payload)?;
        self.runtime.send(NetCommand::Broadcast { channel, bytes })
    }

    /// Register a raw-bytes outbound message keyed by `MessageTypeId`.
    /// The C ABI calls this when a C# `[NetMessage]` is registered for
    /// sending. Updates the channel-conflict map on the `Net` resource
    /// so a subsequent typed `open_sender::<T>` with the same id + a
    /// different channel kind fails with `NetError::Conflict`.
    pub fn register_raw_send(
        &self,
        type_id: MessageTypeId,
        channel: ChannelKind,
    ) -> Result<(), NetError> {
        self.register_raw_wire(type_id, channel)
    }

    /// Register a raw-bytes inbound inbox keyed by `MessageTypeId`.
    /// Returns a shared queue handle the C ABI can drain on each tick.
    ///
    /// The queue stores `(from, channel, payload_bytes)` triples in
    /// receive order. Drain semantics match [`crate::NetInbox`]: a single
    /// consumer per type.
    pub fn register_raw_recv(
        &self,
        type_id: MessageTypeId,
        channel: ChannelKind,
    ) -> Result<RawInboxQueue, NetError> {
        self.register_raw_wire(type_id, channel)?;
        let queue: RawInboxQueue = Arc::new(Mutex::new(VecDeque::new()));
        self.runtime.attach_raw_inbox(type_id, queue.clone());
        Ok(queue)
    }

    /// True if any inbox (typed or raw) is currently registered for
    /// `type_id`. Used by the C ABI to short-circuit double-registration.
    pub fn has_raw_inbox(&self, type_id: MessageTypeId) -> bool {
        self.runtime.has_inbox(type_id)
    }

    pub(crate) fn record_connection(&self, conn: ConnectionId) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if !st.connections.contains(&conn) {
            st.connections.push(conn);
        }
        // W9 C-B3: clear matching pending_dials entry (find by conn id).
        st.pending_dials.retain(|_, c| *c != conn);
    }

    pub(crate) fn forget_connection(&self, conn: ConnectionId) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.connections.retain(|c| *c != conn);
        // W9 C-B3: clear matching pending_dials entry too.
        st.pending_dials.retain(|_, c| *c != conn);
    }

    /// W9 C-B2: true after `listen()` has been called. The FFI's
    /// `local_client_id` queries this to decide whether to return
    /// `ClientId::None` (server) or the local client's connection id.
    pub fn is_server(&self) -> bool {
        self.state
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_server
    }

    /// W9 C-B3: clear the pending-dial entry for `conn`. Called by the
    /// `cancel_connect` path so a subsequent `connect(same_addr)` issues a
    /// fresh dial rather than returning the cancelled id.
    pub(crate) fn clear_pending_dial_for(&self, conn: ConnectionId) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.pending_dials.retain(|_, c| *c != conn);
    }

    /// W10 M6 test affordance. Deliberately poisons the internal state
    /// `Mutex` by panicking inside a held lock guard. Used by the
    /// `runtime_survives_panic_in_lock_holder` regression test to prove
    /// every `state.lock()` call is poison-tolerant
    /// (`unwrap_or_else(|e| e.into_inner())`) and `Net` remains usable
    /// after a panic in any lock holder.
    ///
    /// Not part of the stable surface. Hidden from rustdoc.
    #[doc(hidden)]
    pub fn __w10_poison_state_for_test(&self) {
        let state = self.state.clone();
        // Spawn a thread that panics while holding the lock; the panic
        // unwinds and the `Mutex` transitions to the poisoned state.
        let _ = std::thread::spawn(move || {
            let _guard = state.lock().expect("first lock must succeed");
            panic!("W10 M6 test: deliberate panic inside state lock");
        })
        .join();
    }
}

/// Encode a raw payload into the wire frame layout documented in
/// `core/codec.rs`. Mirrors `codec::encode::<T>` but takes pre-serialised
/// bytes so the C ABI never sees `T`.
fn encode_raw_frame(
    type_id: MessageTypeId,
    channel: ChannelKind,
    payload: &[u8],
) -> Result<Bytes, NetError> {
    let frame_bytes = FRAME_HEADER_BYTES.saturating_add(payload.len());
    if frame_bytes > MAX_FRAME_BYTES {
        return Err(NetError::FrameTooLarge(frame_bytes));
    }
    // Layout: flags(1) | chan(1) | type_id(8) | payload_len(4) | payload
    let mut frame = BytesMut::with_capacity(frame_bytes);
    frame.put_u8(0); // flags: raw bytes are never compressed in this path
    frame.put_u8(channel.as_u8());
    frame.put_u64(type_id.raw());
    frame.put_u32(payload.len() as u32);
    frame.extend_from_slice(payload);
    Ok(frame.freeze())
}
