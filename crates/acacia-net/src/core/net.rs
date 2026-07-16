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
#[cfg(test)]
use crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES;
use crate::core::limits::{MAX_TRANSPORT_FRAME_BYTES, NATIVE_CODEC_HEADER_BYTES};
use crate::core::message::MessageTypeId;
use crate::core::runtime::{NetRuntimeHandle, RuntimeOwner};

mod bookkeeping;
mod messaging;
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
