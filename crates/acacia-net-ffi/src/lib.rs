//! C ABI of `acacia-net` for the managed networking API.
//!
//! The exports and their value types follow the conventions of the engine's
//! other C ABI crates:
//!
//! - Function naming: `acacia_net_<area>_<verb>`.
//! - Return values: `u32` status codes (`acacia_scripting_core::StatusCode`),
//!   not `i32`. The engine has settled on `u32` and we match.
//! - Call-level error text: thread-local, set via `set_last_error`, read with
//!   `acacia_error_get_last`. Lifecycle-event detail is instead embedded in
//!   every bounded event record so bursts retain independent context.
//! - World access: FFI functions reach the world the engine bound through
//!   `acacia_scripting_core::ffi::world_ptr` and look up `NetSession` as a
//!   `Resource` instead of taking a `NetSession*` handle.
//! - Buffer marshalling: `*const u8 + i32` length, UTF-8 for strings.
//!
//! Scalar and identifier pointers are typed `acacia_ffi_abi` references, so
//! those entry points are plain `extern "C"`; entry points that read or write
//! a raw buffer carry Rust's caller-safety qualifier.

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
use acacia_net::QuicLocalDevelopmentIdentity;
use acacia_net::core::channel::ChannelKind;
use acacia_net::core::error::DisconnectReason;
use acacia_net::core::message::MessageTypeId;
use acacia_net::core::net::{ConnectionId, NetStats, SessionRole, SessionState, disconnect_reason_code};

#[cfg(any(feature = "quic", feature = "websocket"))]
mod authority;
mod input;
pub use input::{FfiNetworkInputAck, acacia_net_acknowledge_input, acacia_net_input_ack};
mod clock;
pub use clock::{FfiNetworkTime, acacia_net_time};
mod identity;
mod interest;
mod messaging;
#[cfg(feature = "quic")]
mod quic;
mod replication;
mod script_rpc;
#[cfg(any(feature = "quic", feature = "websocket"))]
mod server;
mod session;
pub use script_rpc::{FfiScriptRpcRequest, acacia_net_script_rpc_send};
mod standalone;
mod support;
#[cfg(any(feature = "quic", feature = "websocket"))]
mod validator;

#[cfg(any(feature = "quic", feature = "websocket"))]
pub use server::{FfiServerListener, acacia_net_server_start};

pub use identity::{
    FfiNetworkIdentity, acacia_net_entity_find, acacia_net_entity_identity, acacia_net_entity_set_owner,
    acacia_net_peer_disconnect, acacia_net_peer_ready,
};
pub use interest::{
    acacia_net_interest_subscribe, acacia_net_interest_track, acacia_net_interest_untrack, acacia_net_interest_view,
};
pub use messaging::{
    acacia_net_broadcast_bytes, acacia_net_inbox_drain, acacia_net_inbox_len, acacia_net_inbox_next_payload_len,
    acacia_net_message_type_id_from_path, acacia_net_register_recv, acacia_net_register_send, acacia_net_send_bytes,
};
#[cfg(feature = "quic")]
pub use quic::{
    acacia_net_quic_connect_custom_roots_authenticated, acacia_net_quic_connect_pinned_certificate_authenticated,
    acacia_net_quic_connect_webpki_authenticated, acacia_net_quic_generate_local_development_identity,
    acacia_net_quic_host_authenticated, acacia_net_quic_listen_authenticated,
};
pub use replication::{
    acacia_net_replication_disconnect_complete, acacia_net_replication_disconnect_lease,
    acacia_net_replication_message_type_id, acacia_net_replication_outbound_complete,
    acacia_net_replication_outbound_lease, acacia_net_replication_outbound_next_len,
    acacia_net_replication_peer_connected, acacia_net_replication_peer_disconnected,
    acacia_net_replication_push_inbound, acacia_net_replication_set_session,
};
pub use session::{
    acacia_net_authenticated_abi, acacia_net_authenticated_identity, acacia_net_bound_endpoints,
    acacia_net_connections, acacia_net_disconnect, acacia_net_local_client_id, acacia_net_session_stats,
    acacia_net_session_status, acacia_net_stop,
};
#[cfg(feature = "quic")]
pub use standalone::{FfiStandaloneQuicServer, acacia_net_standalone_create_quic_server_authenticated};
pub use standalone::{
    acacia_net_standalone_create, acacia_net_standalone_destroy, acacia_net_standalone_tick, register,
};
#[cfg(any(feature = "quic", feature = "websocket"))]
pub use validator::acacia_net_managed_validator_revoke;

#[cfg(test)]
use standalone::{
    ACTIVE_STANDALONE_SESSION_COUNT, STANDALONE_SESSION_INVARIANT_BROKEN, STANDALONE_SESSIONS, StandaloneSession,
    begin_managed_play_session, finish_managed_play_session, next_standalone_session_id, restore_standalone_session,
    stop_and_destroy_all_standalone_sessions,
};
#[cfg(test)]
use support::status_ok;
#[cfg(all(test, feature = "quic"))]
use validator::{ManagedValidatorLease, register_managed_validator_lease};

// `acacia_net_quic_listen_authenticated` and `acacia_net_quic_host_authenticated`
// stay out: managed code starts servers through `acacia_net_server_start`, and
// the ABI parity check rejects a retained export the managed API never binds.
acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-net-ffi",
    exports: [
        acacia_net_acknowledge_input,
        acacia_net_authenticated_abi,
        acacia_net_authenticated_identity,
        acacia_net_bound_endpoints,
        acacia_net_broadcast_bytes,
        acacia_net_connections,
        acacia_net_disconnect,
        acacia_net_entity_find,
        acacia_net_entity_identity,
        acacia_net_entity_set_owner,
        acacia_net_inbox_drain,
        acacia_net_inbox_len,
        acacia_net_inbox_next_payload_len,
        acacia_net_input_ack,
        acacia_net_interest_subscribe,
        acacia_net_interest_track,
        acacia_net_interest_untrack,
        acacia_net_interest_view,
        acacia_net_local_client_id,
        #[cfg(any(feature = "quic", feature = "websocket"))]
        acacia_net_managed_validator_revoke,
        acacia_net_message_type_id_from_path,
        acacia_net_peer_disconnect,
        acacia_net_peer_ready,
        #[cfg(feature = "quic")]
        acacia_net_quic_connect_custom_roots_authenticated,
        #[cfg(feature = "quic")]
        acacia_net_quic_connect_pinned_certificate_authenticated,
        #[cfg(feature = "quic")]
        acacia_net_quic_connect_webpki_authenticated,
        #[cfg(feature = "quic")]
        acacia_net_quic_generate_local_development_identity,
        acacia_net_register_recv,
        acacia_net_register_send,
        acacia_net_replication_disconnect_complete,
        acacia_net_replication_disconnect_lease,
        acacia_net_replication_message_type_id,
        acacia_net_replication_outbound_complete,
        acacia_net_replication_outbound_lease,
        acacia_net_replication_outbound_next_len,
        acacia_net_replication_peer_connected,
        acacia_net_replication_peer_disconnected,
        acacia_net_replication_push_inbound,
        acacia_net_replication_set_session,
        acacia_net_script_rpc_send,
        acacia_net_send_bytes,
        #[cfg(any(feature = "quic", feature = "websocket"))]
        acacia_net_server_start,
        acacia_net_session_stats,
        acacia_net_session_status,
        acacia_net_standalone_create,
        #[cfg(feature = "quic")]
        acacia_net_standalone_create_quic_server_authenticated,
        acacia_net_standalone_destroy,
        acacia_net_standalone_tick,
        acacia_net_stop,
        acacia_net_time,
    ],
}

// ---------------------------------------------------------------------------
// FFI-safe value types
// ---------------------------------------------------------------------------

/// FFI-safe `ConnectionId`. `#[repr(transparent)]` over `u64` so the
/// layout is the number that names a connection in the C ABI.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FfiConnectionId(pub u64);

impl From<ConnectionId> for FfiConnectionId {
    fn from(c: ConnectionId) -> Self {
        Self(acacia_net::engine::connection_id_raw(c))
    }
}

/// FFI-safe `MessageTypeId`. `#[repr(transparent)]` over `u64`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FfiMessageTypeId(pub u64);

impl From<MessageTypeId> for FfiMessageTypeId {
    fn from(m: MessageTypeId) -> Self {
        Self(m.value())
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
        MessageTypeId::from_raw_unchecked(m.0)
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

    pub(crate) fn into_channel_kind(self) -> ChannelKind {
        match self {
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
            // A channel kind this ABI has no number for cannot promise a managed
            // caller more than an unreliable channel does.
            _ => Self::Unreliable,
        }
    }
}

/// Wire discriminant for `DisconnectReason` in [`acacia_events::EngineEventQueue`].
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
        match disconnect_reason_code(r) {
            0 => Self::LocalClose,
            1 => Self::RemoteClose,
            2 => Self::Lost,
            _ => Self::AuthRejected,
        }
    }
}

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
            SessionRole::Client => Self::Client,
            SessionRole::Server => Self::Server,
            SessionRole::Host => Self::Host,
            _ => Self::Offline,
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
}

const _: () = assert_size_align::<FfiSessionStatus>(24, 8);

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
            ..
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
    pub subject: [u8; acacia_net::core::join_ticket::JOIN_TICKET_SUBJECT_BYTES],
    pub issued_at: u64,
    pub expires_at: u64,
    pub claims_len: u16,
    pub _pad: [u8; 6],
    pub claims: [u8; acacia_net::core::join_ticket::MAX_JOIN_TICKET_CLAIMS_BYTES],
}

impl Default for FfiAuthenticatedIdentity {
    fn default() -> Self {
        Self {
            subject: [0; acacia_net::core::join_ticket::JOIN_TICKET_SUBJECT_BYTES],
            issued_at: 0,
            expires_at: 0,
            claims_len: 0,
            _pad: [0; 6],
            claims: [0; acacia_net::core::join_ticket::MAX_JOIN_TICKET_CLAIMS_BYTES],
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
    /// `NetError::IO`. Context in the thread-local error buffer.
    pub const IO: u32 = 100;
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
    /// No `NetSession` resource on the world (NetPlugin was never installed).
    pub const NetMissing: u32 = 110;
    /// World pointer not set on this thread, or contended with an
    /// existing borrow.
    pub const WorldUnavailable: u32 = 111;
}

pub const AUTHENTICATED_ABI: u32 = 0;

#[cfg(any(feature = "quic", feature = "websocket"))]
// SAFETY: The managed owner must keep the callback and context alive through
// every native invocation.
pub type FfiJoinTicketValidator = unsafe extern "C" fn(context: usize, ticket_ptr: *const u8, ticket_len: i32) -> u8;

#[cfg(test)]
#[path = "tests/ready_pair.rs"]
mod ready_pair;

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
