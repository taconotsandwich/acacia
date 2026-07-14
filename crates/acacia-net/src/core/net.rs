//! The world-owned `NetworkSession` resource and lifecycle events.
//!
//! `NetworkSession` is the engine-thread handle for the network driver. Game
//! systems call `start_client`, `start_server`, `start_host`, `stop`, and (for plugin
//! composition) `net.open_sender::<T>` / `net.open_recv::<T>`. The actual
//! I/O happens on the network thread, which `Net` communicates with via a
//! flume queue.

use std::any::TypeId;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use acacia_core::Resource;
use acacia_ecs::event::Event;
use bytes::{BufMut, Bytes, BytesMut};

use crate::core::channel::ChannelKind;
use crate::core::error::{DisconnectReason, NetError};
use crate::core::limits::{MAX_TRANSPORT_FRAME_BYTES, NATIVE_CODEC_HEADER_BYTES};
#[cfg(test)]
use crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES;
use crate::core::message::{MessageTypeId, NetMessage};
#[cfg(feature = "ffi")]
use crate::core::runtime::RawInboxQueue;
use crate::core::runtime::{NetCommand, NetRuntimeHandle, RuntimeOwner};
use crate::core::sender::Sender;

mod session;

#[cfg(feature = "replication")]
fn managed_play_start_admission(
) -> Result<acacia_scripting_core::dispatch::ManagedPlayServiceStartAdmission, NetError> {
    acacia_scripting_core::dispatch::enter_managed_play_service_start().map_err(NetError::Transport)
}

#[cfg(not(feature = "replication"))]
struct UnmanagedPlayStartAdmission;

#[cfg(not(feature = "replication"))]
fn managed_play_start_admission() -> Result<UnmanagedPlayStartAdmission, NetError> {
    Ok(UnmanagedPlayStartAdmission)
}

/// Maximum lifecycle events retained for ECS dispatch between engine drains.
/// This queue is intentionally larger than the command queue so one full
/// command burst cannot make internal connection bookkeeping miss an event.
pub const ENGINE_EVENT_QUEUE_CAPACITY: usize = 65_536;

/// Maximum lifecycle events retained for destructive C-ABI polling. Overflow
/// drops the oldest record deterministically and is reported by the FFI
/// session-status snapshot for the current session generation.
pub const FFI_EVENT_QUEUE_CAPACITY: usize = 1_024;

/// Maximum UTF-8 bytes retained by the Rust lifecycle queues for one error,
/// lost-connection, or authentication-rejection detail string. The FFI record
/// applies its own smaller inline cap when encoding managed events.
pub const NET_EVENT_DETAIL_CAPACITY: usize = 1_024;

/// Opaque, copyable handle for a remote endpoint. The wire identifier is
/// transport-defined; the engine surface only sees `ConnectionId(u64)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ConnectionId(pub u64);

/// Runtime role of the world-owned gameplay network session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SessionRole {
    #[default]
    Offline,
    Client,
    Server,
    Host,
}

/// Observable lifecycle state of the gameplay network session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SessionState {
    #[default]
    Stopped,
    Starting,
    Connecting,
    Listening,
    Running,
    Stopping,
}

/// Monotonically increasing identity for one start/stop lifetime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct SessionGeneration(pub u64);

/// Cheap snapshot of the session lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SessionStatus {
    pub role: SessionRole,
    pub state: SessionState,
    pub generation: SessionGeneration,
}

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
    pub command_byte_backpressure: u64,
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
    pub raw_inbox_messages_dropped: u64,
    pub raw_inbox_bytes_dropped: u64,
    pub typed_messages_routed: u64,
    pub typed_inbox_messages_dropped: u64,
    pub typed_inbox_bytes_dropped: u64,
    pub typed_decode_errors: u64,
    pub tap_messages_dropped: u64,
    pub tap_bytes_dropped: u64,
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
    /// W9 C-B3: per-address dedup map. A repeat `connect(addr)` while a
    /// previous dial is still in flight returns the same `ConnectionId`
    /// (instead of issuing a parallel dial). Cleared when the
    /// connection transitions to `Connected` or terminally fails.
    pending_dials: HashMap<SocketAddr, ConnectionId>,
}

/// World-owned gameplay network session.
///
/// `NetPlugin` installs this resource in the stopped state. Sockets and
/// loopback endpoints are constructed only by one of the `start_*` methods.
pub struct NetworkSession {
    pub(crate) state: Arc<Mutex<NetState>>,
    pub(crate) runtime: NetRuntimeHandle,
    pub(crate) owner: Arc<RuntimeOwner>,
}

impl Resource for NetworkSession {}

/// Transitional short name used by the existing gameplay layers.
pub type Net = NetworkSession;

impl NetworkSession {
    pub(crate) fn new(runtime: NetRuntimeHandle, owner: Arc<RuntimeOwner>) -> Self {
        Self {
            state: Arc::new(Mutex::new(NetState::default())),
            runtime,
            owner,
        }
    }

    /// Close a connection. `NetEvent::Disconnected` follows.
    pub fn disconnect(&self, conn: ConnectionId) -> Result<(), NetError> {
        self.runtime.send(NetCommand::Disconnect(conn))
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

    /// Generation-scoped number of ECS lifecycle records discarded because
    /// the bounded engine event queue overflowed.
    pub fn engine_events_dropped(&self) -> u64 {
        self.runtime.engine_events_dropped()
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
    #[cfg(feature = "ffi")]
    pub(crate) fn register_raw_recv(
        &self,
        type_id: MessageTypeId,
        channel: ChannelKind,
    ) -> Result<RawInboxQueue, NetError> {
        self.register_raw_wire(type_id, channel)?;
        let queue = self.runtime.new_raw_inbox();
        self.runtime.attach_raw_inbox(type_id, queue.clone());
        Ok(queue)
    }

    /// True if any inbox (typed or raw) is currently registered for
    /// `type_id`. Used by the C ABI to short-circuit double-registration.
    #[cfg(feature = "ffi")]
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

    /// True while the world owns an authoritative server or host session.
    /// The FFI's `local_client_id` uses this to return its server sentinel.
    pub fn is_server(&self) -> bool {
        matches!(self.status().role, SessionRole::Server | SessionRole::Host)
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
    let frame_bytes = NATIVE_CODEC_HEADER_BYTES.saturating_add(payload.len());
    if frame_bytes > MAX_TRANSPORT_FRAME_BYTES {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::limits::MAX_TRANSPORT_FRAME_BYTES;

    #[test]
    fn maximum_application_payload_produces_deliverable_transport_frame() {
        let payload = vec![0u8; MAX_APPLICATION_PAYLOAD_BYTES];
        let frame = encode_raw_frame(MessageTypeId(1), ChannelKind::ReliableOrdered, &payload)
            .expect("the application payload ceiling must be accepted");

        assert_eq!(frame.len(), MAX_TRANSPORT_FRAME_BYTES);

        let oversized = vec![0u8; MAX_APPLICATION_PAYLOAD_BYTES + 1];
        assert!(matches!(
            encode_raw_frame(
                MessageTypeId(1),
                ChannelKind::ReliableOrdered,
                &oversized
            ),
            Err(NetError::FrameTooLarge(size))
                if size == MAX_TRANSPORT_FRAME_BYTES + 1
        ));
    }
}
