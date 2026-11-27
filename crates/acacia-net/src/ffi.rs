//! C ABI for `acacia-net` (W4b).
//!
//! This module defines the C ABI contract consumed by the C# bridge agents
//! (W4c). Every choice here is constrained by the existing engine FFI
//! conventions in `crates/acacia-scripting-ffi/`:
//!
//! - Function naming: `acacia_net_<area>_<verb>`.
//! - Return values: `u32` status codes (`acacia_scripting_core::StatusCode`),
//!   not `i32`. The engine has settled on `u32` and we match.
//! - Call-level error text: thread-local, set via `set_last_error`, read with
//!   `acacia_get_last_error`. Lifecycle-event detail is instead embedded in
//!   every bounded event record so bursts retain independent context.
//! - World access: FFI functions reach the world the engine bound through
//!   `acacia_scripting_core::ffi::world_ptr` and look up `NetworkSession` as a
//!   `Resource` instead of taking a `NetworkSession*` handle.
//! - Buffer marshalling: `*const u8 + i32` length, UTF-8 for strings.
//!
//! Scalar and identifier pointers are typed `acacia_ffi_abi` references, so
//! those entry points are plain `extern "C"`; entry points that read or write
//! a raw buffer carry Rust's caller-safety qualifier.
//!
//! The implementation lives behind `#[cfg(feature = "script-bridge")]`. Default
//! builds do not link it.

#[cfg(test)]
use std::sync::atomic::Ordering;
#[cfg(test)]
use std::sync::{Arc, Mutex};

#[cfg(test)]
use acacia_app::App;
#[cfg(test)]
use acacia_scripting_core::StatusCode;
#[cfg(test)]
use acacia_scripting_core::error_buffer::peek_last_error;
#[cfg(test)]
use acacia_scripting_core::ffi::access::read_world as with_world;
#[cfg(test)]
use acacia_scripting_core::ffi::world_ptr::enter_world;

#[cfg(all(test, feature = "quic"))]
use crate::QuicLocalDevelopmentIdentity;
use crate::core::channel::ChannelKind;
use crate::core::error::DisconnectReason;
use crate::core::message::MessageTypeId;
#[cfg(test)]
use crate::core::net::NetEvent;
use crate::core::net::{
    ConnectionId, FFI_EVENT_QUEUE_CAPACITY, NetStats, SessionRole, SessionState,
};

#[cfg(any(feature = "quic", feature = "websocket"))]
mod authority;
mod input;
pub use input::{FfiNetworkInputAck, acacia_net_acknowledge_input, acacia_net_input_ack};
#[cfg(test)]
pub(crate) use input::{acknowledge_and_capture, take_acknowledgments};
mod clock;
pub use clock::{FfiNetworkTime, acacia_net_time};
mod retain;
pub use retain::retain_managed_exports;
mod ecs_ir;
mod events;
mod identity;
mod interest;
mod messaging;
#[cfg(feature = "quic")]
mod quic;
mod script_rpc;
#[cfg(any(feature = "quic", feature = "websocket"))]
mod server;
mod session;
pub use script_rpc::{FfiScriptRpcRequest, acacia_net_script_rpc_send};
#[cfg(test)]
pub(crate) use script_rpc::{
    capture as capture_script_rpc, take_calls as take_script_rpc_calls,
    test_send as send_script_rpc_test,
};
mod standalone;
mod support;
#[cfg(any(feature = "quic", feature = "websocket"))]
mod validator;

#[cfg(any(feature = "quic", feature = "websocket"))]
pub use server::{FfiServerListener, acacia_net_server_start};

pub use ecs_ir::{
    acacia_net_ecs_ir_disconnect_complete, acacia_net_ecs_ir_disconnect_lease,
    acacia_net_ecs_ir_message_type_id, acacia_net_ecs_ir_outbound_complete,
    acacia_net_ecs_ir_outbound_lease, acacia_net_ecs_ir_outbound_next_len,
    acacia_net_ecs_ir_peer_connected, acacia_net_ecs_ir_peer_disconnected,
    acacia_net_ecs_ir_push_inbound, acacia_net_ecs_ir_set_session,
};
pub use events::acacia_net_drain_events;
pub use identity::{
    FfiNetworkIdentity, acacia_net_entity_find, acacia_net_entity_identity,
    acacia_net_entity_set_owner, acacia_net_peer_disconnect, acacia_net_peer_ready,
};
pub use interest::{
    acacia_net_interest_subscribe, acacia_net_interest_track, acacia_net_interest_untrack,
    acacia_net_interest_view,
};
pub use messaging::{
    acacia_net_broadcast_bytes, acacia_net_inbox_drain, acacia_net_inbox_len,
    acacia_net_inbox_next_payload_len, acacia_net_message_type_id_from_path,
    acacia_net_register_recv, acacia_net_register_send, acacia_net_rpc_send, acacia_net_send_bytes,
};
#[cfg(feature = "quic")]
pub use quic::{
    acacia_net_quic_connect_custom_roots_authenticated_v1,
    acacia_net_quic_connect_pinned_certificate_authenticated_v1,
    acacia_net_quic_connect_webpki_authenticated_v1,
    acacia_net_quic_generate_local_development_identity, acacia_net_quic_host_authenticated_v1,
    acacia_net_quic_listen_authenticated_v1,
};
pub use session::{
    acacia_net_authenticated_abi_v1, acacia_net_authenticated_identity_v1, acacia_net_connections,
    acacia_net_disconnect, acacia_net_local_client_id, acacia_net_session_stats,
    acacia_net_session_status, acacia_net_stop,
};
#[cfg(feature = "quic")]
pub use standalone::{
    FfiStandaloneQuicServer, acacia_net_standalone_create_quic_server_authenticated_v1,
};
pub use standalone::{
    acacia_net_standalone_create, acacia_net_standalone_destroy, acacia_net_standalone_tick,
    register,
};
#[cfg(any(feature = "quic", feature = "websocket"))]
pub use validator::acacia_net_managed_validator_revoke_v1;

#[cfg(test)]
use events::encode_event;
#[cfg(test)]
use standalone::{
    ACTIVE_STANDALONE_SESSION_COUNT, STANDALONE_SESSION_INVARIANT_BROKEN, STANDALONE_SESSIONS,
    StandaloneSession, begin_managed_play_session, finish_managed_play_session,
    next_standalone_session_id, restore_standalone_session,
    stop_and_destroy_all_standalone_sessions,
};
#[cfg(test)]
use support::status_ok;
#[cfg(all(test, feature = "quic"))]
use validator::{ManagedValidatorLease, register_managed_validator_lease};

// ---------------------------------------------------------------------------
// FFI-safe value types
// ---------------------------------------------------------------------------

/// FFI-safe `ConnectionId`. `#[repr(transparent)]` over `u64` so the
/// layout matches `core::net::ConnectionId` exactly.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FfiConnectionId(pub u64);

impl From<ConnectionId> for FfiConnectionId {
    fn from(c: ConnectionId) -> Self {
        Self(c.0)
    }
}

impl From<FfiConnectionId> for ConnectionId {
    fn from(c: FfiConnectionId) -> Self {
        ConnectionId(c.0)
    }
}

/// FFI-safe `MessageTypeId`. `#[repr(transparent)]` over `u64`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FfiMessageTypeId(pub u64);

impl From<MessageTypeId> for FfiMessageTypeId {
    fn from(m: MessageTypeId) -> Self {
        Self(m.raw())
    }
}

/// Borrowed immutable byte slice for variable-length certificate chains.
/// Every QUIC TLS FFI call copies the bytes before returning.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiByteSlice {
    pub ptr: *const u8,
    pub len: i32,
}

impl From<FfiMessageTypeId> for MessageTypeId {
    fn from(m: FfiMessageTypeId) -> Self {
        MessageTypeId(m.0)
    }
}

/// FFI-safe channel kind. Mirrors `ChannelKind` discriminants exactly.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FfiChannelKind {
    ReliableOrdered = 0,
    ReliableUnordered = 1,
    Unreliable = 2,
}

impl FfiChannelKind {
    fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::ReliableOrdered),
            1 => Some(Self::ReliableUnordered),
            2 => Some(Self::Unreliable),
            _ => None,
        }
    }
}

impl From<FfiChannelKind> for ChannelKind {
    fn from(c: FfiChannelKind) -> Self {
        match c {
            FfiChannelKind::ReliableOrdered => ChannelKind::ReliableOrdered,
            FfiChannelKind::ReliableUnordered => ChannelKind::ReliableUnordered,
            FfiChannelKind::Unreliable => ChannelKind::Unreliable,
        }
    }
}

impl From<ChannelKind> for FfiChannelKind {
    fn from(c: ChannelKind) -> Self {
        match c {
            ChannelKind::ReliableOrdered => Self::ReliableOrdered,
            ChannelKind::ReliableUnordered => Self::ReliableUnordered,
            ChannelKind::Unreliable => Self::Unreliable,
        }
    }
}

/// FFI-safe `NetEvent` variant tag. C# polls events via
/// `acacia_net_drain_events`; each entry has a `kind` (this enum) plus a
/// connection id and a string-context out-pointer.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FfiNetEventKind {
    /// `(kind=0, conn=<engine id>, has_conn=1, addr_*=<peer>, reason_tag=0)`.
    Connected = 0,
    /// `(kind=1, conn=<engine id>, has_conn=1, reason_tag=<see FfiDisconnectReason>)`.
    Disconnected = 1,
    /// `(kind=2, conn=<engine id or 0>, has_conn=0 or 1, reason_tag=0)`.
    /// Error text is carried by the record's bounded `detail` field.
    Error = 2,
}

/// FFI tag for `DisconnectReason`. The string context for
/// `Lost`/`AuthRejected` is carried by the same event record.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FfiDisconnectReason {
    LocalClose = 0,
    RemoteClose = 1,
    Lost = 2,
    AuthRejected = 3,
}

impl From<&DisconnectReason> for FfiDisconnectReason {
    fn from(r: &DisconnectReason) -> Self {
        match r {
            DisconnectReason::LocalClose => Self::LocalClose,
            DisconnectReason::RemoteClose => Self::RemoteClose,
            DisconnectReason::Lost(_) => Self::Lost,
            DisconnectReason::AuthRejected(_) => Self::AuthRejected,
        }
    }
}

/// Maximum UTF-8 bytes stored inline for one event's disconnect/error detail.
pub const FFI_NET_EVENT_DETAIL_CAPACITY: usize = 240;

/// Maximum pending event records retained for managed destructive polling.
pub const FFI_NET_EVENT_QUEUE_CAPACITY: usize = FFI_EVENT_QUEUE_CAPACITY;

/// FFI-safe `NetEvent` record. The original 40-byte prefix is preserved and
/// a self-contained bounded detail payload is appended. `detail_len` bytes
/// are valid UTF-8. When `detail_truncated == 1`, the original string was
/// longer than the inline field; truncation always occurs on a UTF-8 codepoint
/// boundary.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiNetEvent {
    /// One of [`FfiNetEventKind`].
    pub kind: u8,
    /// `1` if `conn` is meaningful, `0` otherwise (true for the
    /// `Error` variant when the runtime did not associate the error with
    /// a specific connection).
    pub has_conn: u8,
    /// One of [`FfiDisconnectReason`]. Only meaningful when
    /// `kind == Disconnected`.
    pub disconnect_reason: u8,
    /// Padding so the next field aligns on a 4-byte boundary. Always 0.
    pub _pad0: u8,
    /// Connection id. Layout-compatible with [`FfiConnectionId`].
    pub conn: u64,
    /// IPv4-mapped IPv6 peer address. Only meaningful for `Connected`;
    /// otherwise zero. Stored in network-byte-order, big-endian, so a
    /// C# `IPAddress.IPv6Loopback` round-trip is straightforward.
    pub addr_v6: [u8; 16],
    /// Peer port. Only meaningful for `Connected`; otherwise zero.
    pub addr_port: u16,
    /// Padding so the struct's total size is a multiple of 8.
    pub _pad1: [u8; 6],
    /// Number of initialized UTF-8 bytes in `detail`.
    pub detail_len: u16,
    /// `1` when detail was truncated to the fixed field, otherwise `0`.
    pub detail_truncated: u8,
    /// Explicit padding keeps the appended byte array at offset 48.
    pub _pad2: [u8; 5],
    /// Per-event disconnect/error context. Never reads from the TLS error
    /// slot, so every record in a burst retains its own detail.
    pub detail: [u8; FFI_NET_EVENT_DETAIL_CAPACITY],
}

impl Default for FfiNetEvent {
    fn default() -> Self {
        Self {
            kind: 0,
            has_conn: 0,
            disconnect_reason: 0,
            _pad0: 0,
            conn: 0,
            addr_v6: [0; 16],
            addr_port: 0,
            _pad1: [0; 6],
            detail_len: 0,
            detail_truncated: 0,
            _pad2: [0; 5],
            detail: [0; FFI_NET_EVENT_DETAIL_CAPACITY],
        }
    }
}

const _: () = assert_size_align::<FfiNetEvent>(288, 8);

/// FFI role discriminants for [`FfiSessionStatus::role`].
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FfiSessionRole {
    Offline = 0,
    Client = 1,
    Server = 2,
    Host = 3,
}

impl From<SessionRole> for FfiSessionRole {
    fn from(role: SessionRole) -> Self {
        match role {
            SessionRole::Offline => Self::Offline,
            SessionRole::Client => Self::Client,
            SessionRole::Server => Self::Server,
            SessionRole::Host => Self::Host,
        }
    }
}

/// FFI state discriminants for [`FfiSessionStatus::state`].
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FfiSessionState {
    Stopped = 0,
    Starting = 1,
    Connecting = 2,
    Listening = 3,
    Running = 4,
    Stopping = 5,
}

impl From<SessionState> for FfiSessionState {
    fn from(state: SessionState) -> Self {
        match state {
            SessionState::Stopped => Self::Stopped,
            SessionState::Starting => Self::Starting,
            SessionState::Connecting => Self::Connecting,
            SessionState::Listening => Self::Listening,
            SessionState::Running => Self::Running,
            SessionState::Stopping => Self::Stopping,
        }
    }
}

/// Atomic session snapshot returned to managed callers. Overflow counters are
/// generation-scoped and reset when the driver applies a new start command.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FfiSessionStatus {
    pub role: u8,
    pub state: u8,
    pub _pad0: [u8; 6],
    pub generation: u64,
    pub engine_events_dropped: u64,
    pub ffi_events_dropped: u64,
}

const _: () = assert_size_align::<FfiSessionStatus>(32, 8);

/// FFI-safe snapshot of the runtime network counters. Counters are monotonic
/// until the world-owned network session is rebuilt.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FfiNetStats {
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

impl From<NetStats> for FfiNetStats {
    fn from(stats: NetStats) -> Self {
        let NetStats {
            connect_commands,
            cancel_connect_commands,
            disconnect_commands,
            send_commands,
            broadcast_commands,
            command_backpressure,
            command_byte_backpressure,
            command_disconnected,
            transport_errors,
            connections_opened,
            connections_closed,
            frames_sent,
            bytes_sent,
            transport_payloads_received,
            bytes_received,
            frames_received,
            frame_decode_errors,
            partial_frames,
            unknown_message_ids,
            raw_messages_routed,
            raw_inbox_messages_dropped,
            raw_inbox_bytes_dropped,
            typed_messages_routed,
            typed_inbox_messages_dropped,
            typed_inbox_bytes_dropped,
            typed_decode_errors,
            tap_messages_dropped,
            tap_bytes_dropped,
        } = stats;
        Self {
            connect_commands,
            cancel_connect_commands,
            disconnect_commands,
            send_commands,
            broadcast_commands,
            command_backpressure,
            command_byte_backpressure,
            command_disconnected,
            transport_errors,
            connections_opened,
            connections_closed,
            frames_sent,
            bytes_sent,
            transport_payloads_received,
            bytes_received,
            frames_received,
            frame_decode_errors,
            partial_frames,
            unknown_message_ids,
            raw_messages_routed,
            raw_inbox_messages_dropped,
            raw_inbox_bytes_dropped,
            typed_messages_routed,
            typed_inbox_messages_dropped,
            typed_inbox_bytes_dropped,
            typed_decode_errors,
            tap_messages_dropped,
            tap_bytes_dropped,
        }
    }
}

const _: () = assert_size_align::<FfiNetStats>(224, 8);

/// Bounded authenticated ACJT principal snapshot. The subject uses RFC 4122
/// network byte order, matching the ticket wire format and .NET's
/// `Guid(ReadOnlySpan<byte>, bigEndian: true)` constructor.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiAuthenticatedIdentity {
    pub subject: [u8; crate::core::join_ticket::JOIN_TICKET_SUBJECT_BYTES],
    pub issued_at: u64,
    pub expires_at: u64,
    pub claims_len: u16,
    pub _pad: [u8; 6],
    pub claims: [u8; crate::core::join_ticket::MAX_JOIN_TICKET_CLAIMS_BYTES],
}

impl Default for FfiAuthenticatedIdentity {
    fn default() -> Self {
        Self {
            subject: [0; crate::core::join_ticket::JOIN_TICKET_SUBJECT_BYTES],
            issued_at: 0,
            expires_at: 0,
            claims_len: 0,
            _pad: [0; 6],
            claims: [0; crate::core::join_ticket::MAX_JOIN_TICKET_CLAIMS_BYTES],
        }
    }
}

const _: () = assert_size_align::<FfiAuthenticatedIdentity>(2088, 8);

const fn assert_size_align<T>(expected_size: usize, expected_align: usize) {
    // const_assert via const-evaluation. If either side mismatches the
    // build fails at compile time.
    if std::mem::size_of::<T>() != expected_size {
        panic!("FFI struct size drift");
    }
    if std::mem::align_of::<T>() != expected_align {
        panic!("FFI struct alignment drift");
    }
}

/// FFI-safe raw inbound message slot. C# pre-allocates a `[N]FfiRawIncoming`
/// buffer + a single payload buffer of `payload_capacity` bytes and
/// passes both to `acacia_net_inbox_drain`. Each slot records where its
/// payload lives inside the payload buffer.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct FfiRawIncoming {
    pub from: u64,
    pub channel: u8,
    pub _pad: [u8; 3],
    /// Offset (in bytes) into the caller's payload buffer where this
    /// message's bytes start.
    pub payload_offset: u32,
    /// Length (in bytes) of this message's payload.
    pub payload_len: u32,
    /// Reserved for future use; always zero on write.
    pub _reserved: u32,
}

const _: () = assert_size_align::<FfiRawIncoming>(24, 8);

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FfiReplicationBridgeLease {
    pub lease_id: u64,
    pub peer: u64,
    pub payload_len: i32,
    pub _reserved: u32,
}

const _: () = assert_size_align::<FfiReplicationBridgeLease>(24, 8);

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FfiReplicationBridgeDisconnectLease {
    pub request_id: u64,
    pub peer: u64,
}

const _: () = assert_size_align::<FfiReplicationBridgeDisconnectLease>(16, 8);

// ---------------------------------------------------------------------------
// NetError -> StatusCode mapping
// ---------------------------------------------------------------------------

/// Additional status codes returned by `acacia-net` on top of the engine-
/// wide `StatusCode` enum (which only covers `Ok` + ECS errors).
///
/// We expose these as `u32` constants so C# can match them without
/// requiring the upstream `StatusCode` enum to grow. The numbers are
/// disjoint from `StatusCode` (which currently occupies 0..=7).
#[allow(non_upper_case_globals)]
pub mod net_status {
    /// `NetError::Io`. Context in the thread-local error buffer.
    pub const Io: u32 = 100;
    /// `NetError::Codec`.
    pub const Codec: u32 = 101;
    /// `NetError::Backpressure`. The outbound queue is full; the caller
    /// decides drop / retry / escalate.
    pub const Backpressure: u32 = 102;
    /// `NetError::NotConnected`. No such connection, or the requested
    /// operation requires an established connection.
    pub const NotConnected: u32 = 103;
    /// `NetError::Conflict`. The wire type id is already registered with
    /// a different channel kind.
    pub const Conflict: u32 = 104;
    /// `NetError::Transport`.
    pub const Transport: u32 = 105;
    /// `NetError::AuthRejected`.
    pub const AuthRejected: u32 = 106;
    /// `NetError::FrameTooLarge`. Payload exceeded the wire cap.
    pub const FrameTooLarge: u32 = 107;
    /// No `NetworkSession` resource on the world (NetPlugin was never installed).
    pub const NetMissing: u32 = 110;
    /// World pointer not set on this thread, or contended with an
    /// existing borrow.
    pub const WorldUnavailable: u32 = 111;
}

pub const AUTHENTICATED_ABI_V1: u32 = 0x4143_4E31;

#[cfg(any(feature = "quic", feature = "websocket"))]
// SAFETY: The managed owner must keep the callback and context alive through
// every native invocation.
pub type FfiJoinTicketValidator =
    unsafe extern "C" fn(context: usize, ticket_ptr: *const u8, ticket_len: i32) -> u8;

#[cfg(test)]
#[path = "tests/ffi/mod.rs"]
mod tests;
