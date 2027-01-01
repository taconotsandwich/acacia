//! The world-owned `NetSession` resource and lifecycle events.
//!
//! `NetSession` is the engine-thread handle for the network driver. Game
//! systems call `start_client`, `start_server`, `start_host`, `stop`, and (for plugin
//! composition) `net.open_sender::<T>` / `net.open_recv::<T>`. The actual
//! I/O happens on the network thread, which `NetSession` communicates with via a
//! flume queue.

use std::any::TypeId;
use std::collections::HashMap;
use std::fmt;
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
fn managed_play_start_admission() -> Result<acacia_scripting_core::dispatch::ManagedPlayServiceStartAdmission, NetError>
{
    acacia_scripting_core::dispatch::enter_managed_play_service_start()
        .map_err(|error| NetError::Transport(error.to_string()))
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

/// Maximum UTF-8 bytes retained by the lifecycle queues for one error,
/// lost-connection, or authentication-rejection detail string.
pub const NET_EVENT_DETAIL_CAPACITY: usize = 1_024;

/// Opaque, copyable handle for a remote endpoint, which only the session gives
/// out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ConnectionId(pub(crate) u64);

impl fmt::Display for ConnectionId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, formatter)
    }
}

/// Runtime role of the world-owned gameplay network session.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum SessionRole {
    #[default]
    Offline = 0,
    Client = 1,
    Server = 2,
    Host = 3,
}

impl SessionRole {
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Offline),
            1 => Some(Self::Client),
            2 => Some(Self::Server),
            3 => Some(Self::Host),
            _ => None,
        }
    }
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
pub struct SessionGeneration(u64);

impl SessionGeneration {
    /// The initial generation before any session has started.
    pub const INITIAL: Self = Self(0);

    /// Return the raw monotonic counter value.
    pub const fn value(self) -> u64 {
        self.0
    }

    /// Advance to the next non-zero session generation.
    pub(crate) const fn next(self) -> Self {
        let next = self.0.wrapping_add(1);
        Self(if next == 0 { 1 } else { next })
    }
}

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

/// Stable wire discriminant for [`DisconnectReason`].
pub const fn disconnect_reason_code(reason: &DisconnectReason) -> u8 {
    match reason {
        DisconnectReason::LocalClose => 0,
        DisconnectReason::RemoteClose => 1,
        DisconnectReason::Lost(_) => 2,
        DisconnectReason::AuthRejected(_) => 3,
    }
}

/// Publish one [`NetEvent`] into the unified [`acacia_events::EngineEventQueue`].
pub fn publish_net_event_to_queue(queue: &mut acacia_events::EngineEventQueue, event: &NetEvent) {
    use acacia_events::{EventDraft, EventId, EventPhase};
    match event {
        NetEvent::Connected { conn, addr } => {
            let mut octets = [0u8; 16];
            match addr {
                SocketAddr::V4(v4) => {
                    octets[10] = 0xff;
                    octets[11] = 0xff;
                    octets[12..16].copy_from_slice(&v4.ip().octets());
                }
                SocketAddr::V6(v6) => {
                    octets.copy_from_slice(&v6.ip().octets());
                }
            }
            let draft = EventDraft {
                source_id: conn.0,
                flags: 1,
                u32_0: u32::from(addr.port()),
                ..EventDraft::new(EventId::NET_CONNECTED, EventPhase::Start)
            };
            queue.push_with_arena(draft, |arena| arena.write_bytes(&octets));
        }
        NetEvent::Disconnected { conn, reason } => {
            let detail = match reason {
                DisconnectReason::LocalClose | DisconnectReason::RemoteClose => None,
                DisconnectReason::Lost(s) | DisconnectReason::AuthRejected(s) => (!s.is_empty()).then_some(s.as_str()),
            };
            let draft = EventDraft {
                source_id: conn.0,
                flags: 1,
                u32_0: u32::from(disconnect_reason_code(reason)),
                ..EventDraft::new(EventId::NET_DISCONNECTED, EventPhase::End)
            };
            match detail {
                Some(text) => queue.push_with_arena(draft, |arena| arena.write_str(text)),
                None => queue.push(draft),
            };
        }
        NetEvent::Error { conn, error } => {
            let draft = EventDraft {
                source_id: conn.map_or(0, |c| c.0),
                flags: u32::from(conn.is_some()),
                ..EventDraft::new(EventId::NET_ERROR, EventPhase::Cancel)
            };
            if error.is_empty() {
                queue.push(draft);
            } else {
                queue.push_with_arena(draft, |arena| arena.write_str(error));
            }
        }
    }
}

/// Runtime counters for the engine-facing network handle.
///
/// This is intentionally a snapshot type: [`NetSession::stats`] clones the current
/// counters out of the runtime, so reading stats never blocks the network
/// driver for longer than one mutex acquisition. Counters are monotonic until
/// the `NetSession` resource is rebuilt.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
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
    /// populated by *both* typed (`NetSession::register`) and raw
    /// (`NetSession::register_raw_*`) registration paths.
    by_wire_channel: HashMap<MessageTypeId, ChannelKind>,
    /// All currently-known connections.
    connections: Vec<ConnectionId>,
    /// Per-address dedup map. A repeat `connect(addr)` while a
    /// previous dial is still in flight returns the same `ConnectionId`
    /// (instead of issuing a parallel dial). Cleared when the
    /// connection transitions to `Connected` or terminally fails.
    pending_dials: HashMap<SocketAddr, ConnectionId>,
}

/// World-owned gameplay network session.
///
/// `NetPlugin` installs this resource in the stopped state. Sockets and
/// loopback endpoints are constructed only by one of the `start_*` methods.
pub struct NetSession {
    pub(crate) state: Arc<Mutex<NetState>>,
    pub(crate) runtime: NetRuntimeHandle,
    pub(crate) owner: Arc<RuntimeOwner>,
    #[cfg(feature = "replication")]
    pub(crate) replication: Option<crate::replication::native_transport::SessionStartLink>,
}

impl Resource for NetSession {}

/// Encode a raw payload into the wire frame layout documented in
/// `core/codec.rs`. Mirrors `codec::encode::<T>` but takes pre-serialised
/// bytes so the C ABI never sees `T`.
fn encode_raw_frame(type_id: MessageTypeId, channel: ChannelKind, payload: &[u8]) -> Result<Bytes, NetError> {
    let frame_bytes = NATIVE_CODEC_HEADER_BYTES.saturating_add(payload.len());
    if frame_bytes > MAX_TRANSPORT_FRAME_BYTES {
        return Err(NetError::FrameTooLarge(frame_bytes));
    }
    // Layout: flags(1) | chan(1) | type_id(8) | payload_len(4) | payload
    let mut frame = BytesMut::with_capacity(frame_bytes);
    frame.put_u8(0); // flags: raw bytes are never compressed in this path
    frame.put_u8(channel.as_u8());
    frame.put_u64(type_id.value());
    frame.put_u32(payload.len() as u32);
    frame.extend_from_slice(payload);
    Ok(frame.freeze())
}

#[cfg(test)]
#[path = "../tests/core/net/mod.rs"]
mod tests;
