//! C ABI for `acacia-net` (W4b).
//!
//! This module is the Rust side of the contract documented in
//! `crates/acacia-net/FFI_CONTRACT.md`. The C# bridge agents (W4c) are
//! the consumer. Every choice here is constrained by the existing engine
//! FFI conventions in `crates/acacia-scripting-ffi/`:
//!
//! - Function naming: `acacia_net_<area>_<verb>`.
//! - Return values: `u32` status codes (`acacia_scripting_core::StatusCode`),
//!   not `i32`. The engine has settled on `u32` and we match.
//! - Call-level error text: thread-local, set via `set_last_error`, read with
//!   `acacia_get_last_error`. Lifecycle-event detail is instead embedded in
//!   every bounded event record so bursts retain independent context.
//! - World access: the engine threads a `*mut World` via the world-pointer
//!   discipline (`acacia_scripting_core::ffi::world_ptr`). FFI functions
//!   look up `Net` as a `Resource` instead of taking a `Net*` handle.
//! - Buffer marshalling: `*const u8 + i32` length, UTF-8 for strings.
//!
//! All entry points are `#[no_mangle] pub unsafe extern "C"` (or
//! `extern "C"` when the function takes no raw pointers).
//!
//! The implementation lives behind `#[cfg(feature = "ffi")]`. Default
//! builds do not link it.

use std::net::SocketAddr;

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::StatusCode;

use crate::core::channel::ChannelKind;
use crate::core::error::{DisconnectReason, NetError};
use crate::core::message::MessageTypeId;
use crate::core::net::{
    ConnectionId, Net, NetEvent, SessionRole, SessionState, FFI_EVENT_QUEUE_CAPACITY,
};
use crate::{QuicClientTrust, QuicLocalDevelopmentIdentity, QuicServerIdentity, TransportConfig};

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
    /// No `Net` resource on the world (NetPlugin was never installed).
    pub const NetMissing: u32 = 110;
    /// World pointer not set on this thread, or contended with an
    /// existing borrow.
    pub const WorldUnavailable: u32 = 111;
}

/// Map a `NetError` to a `u32` status code and stash its `Display` text
/// in the thread-local error buffer.
fn map_net_error(err: NetError) -> u32 {
    let code = match &err {
        NetError::Io(_) => net_status::Io,
        NetError::Codec(_) => net_status::Codec,
        NetError::Backpressure => net_status::Backpressure,
        NetError::NotConnected => net_status::NotConnected,
        NetError::Conflict => net_status::Conflict,
        NetError::Transport(_) => net_status::Transport,
        NetError::AuthRejected(_) => net_status::AuthRejected,
        NetError::FrameTooLarge(_) => net_status::FrameTooLarge,
    };
    set_last_error(&format!("{err}"));
    code
}

/// Convenience: convert `StatusCode` to the same `u32` namespace.
fn status_ok() -> u32 {
    StatusCode::Ok as u32
}

fn status_invalid(msg: &str) -> u32 {
    set_last_error(msg);
    StatusCode::InvalidArgument as u32
}

/// Internal: run a closure with an immutable borrow on `Net`. Returns
/// `net_status::NetMissing` if the resource is absent and
/// `net_status::WorldUnavailable` if the world pointer is not set.
fn with_net<R>(f: impl FnOnce(&Net) -> Result<R, u32>) -> Result<R, u32> {
    match with_world(|world| world.get_resource::<Net>().map(f)) {
        Some(Some(Ok(r))) => Ok(r),
        Some(Some(Err(code))) => Err(code),
        Some(None) => {
            set_last_error("Net resource not installed on World (call NetPlugin::build first)");
            Err(net_status::NetMissing)
        }
        None => {
            set_last_error("world pointer not set on current thread, or borrow contended");
            Err(net_status::WorldUnavailable)
        }
    }
}

// ---------------------------------------------------------------------------
// Lifecycle (none): no `acacia_net_init`/`drop` here.
// ---------------------------------------------------------------------------
//
// The engine's existing convention is "the App / World owns the lifecycle".
// `Net` is added to the world by `NetPlugin::build`. C# never directly
// owns a `Net*` handle; it just accesses `Net` through the world-pointer
// machinery (`acacia_scripting_core::ffi::world_ptr`). All FFI calls
// below resolve `Net` via `with_net` / `with_net_mut`.
//
// Threading model: every call below is `Send + Sync`-safe inside the
// world-borrow window. The world-pointer guard already serialises
// reentrant FFI on the current thread; `Net` itself uses internal
// `Arc<Mutex<>>`s so cross-thread access (background driver thread vs
// engine thread) is sound.

// ---------------------------------------------------------------------------
// Connection control
// ---------------------------------------------------------------------------

/// Compute the `MessageTypeId` for a given UTF-8 type path. C# uses this
/// at startup to pre-compute the wire ids that the source generator
/// embedded as constants. The same hash is also returned by Rust's
/// `<T as NetMessage>::type_id`.
///
/// `path_ptr/path_len` is the fully-qualified type path, e.g.
/// `"my_game.Combat.RequestFire"`. The hash is xxh3-64; matching the
/// Rust path-hash exactly is the C#-side source generator's
/// responsibility.
///
/// # Safety
///
/// `path_ptr` must point to valid UTF-8 bytes of length `path_len`.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_message_type_id_from_path(
    path_ptr: *const u8,
    path_len: i32,
    out_id: *mut u64,
) -> u32 {
    if path_ptr.is_null() || path_len < 0 || out_id.is_null() {
        return status_invalid("invalid path pointer/length or out_id");
    }
    // W10 M7: cap the path at a sane upper bound (4096 bytes -- well
    // above the longest plausible fully-qualified .NET type name) so
    // an attacker-controlled `path_len` can't force the hasher to
    // walk multi-gigabyte slices of process memory.
    const MAX_PATH_LEN: i32 = 4096;
    if path_len > MAX_PATH_LEN {
        return status_invalid("path_len exceeds 4096-byte cap");
    }
    let slice = unsafe { std::slice::from_raw_parts(path_ptr, path_len as usize) };
    let s = match std::str::from_utf8(slice) {
        Ok(s) => s,
        Err(_) => return status_invalid("path is not valid UTF-8"),
    };
    // The `MessageTypeId` Rust API takes (module_path, type_name); for
    // C# callers the whole path is one string. Pass the full path as
    // the type_name and an empty module_path. The hash function
    // ultimately operates over "{module_path}::{type_name}", so C#
    // can either choose to pass the whole thing as type_name with
    // empty module_path, or split at the last `::`. We document this
    // in FFI_CONTRACT.md and recommend the C# generator pass the full
    // path as one string with `path_ptr` containing exactly what
    // Rust's `module_path!() + "::" + type_name` would produce.
    let id = MessageTypeId(xxhash_rust::xxh3::xxh3_64(s.as_bytes()));
    unsafe { *out_id = id.raw() };
    status_ok()
}

/// Start listening on an IPv4/IPv6 socket address.
///
/// `addr_ptr/addr_len` is a UTF-8 socket address string (e.g.
/// `"127.0.0.1:7777"` or `"[::1]:7777"`). Returns only after local endpoint
/// bind succeeds or fails, with a one-second upper bound. Peer activity stays
/// asynchronous and surfaces via `acacia_net_drain_events`.
///
/// # Safety
///
/// `addr_ptr` must point to valid UTF-8 of length `addr_len`.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_listen(addr_ptr: *const u8, addr_len: i32) -> u32 {
    let addr = match parse_addr(addr_ptr, addr_len) {
        Ok(a) => a,
        Err(code) => return code,
    };
    match with_net(|net| {
        net.start_server_and_wait(addr, std::time::Duration::from_secs(1))
            .map_err(map_net_error)
    }) {
        Ok(()) => status_ok(),
        Err(c) => c,
    }
}

/// Initiate a connection to the given address. Returns the engine-side
/// `ConnectionId` immediately via `out_conn`. The handshake completes
/// asynchronously; observe `NetEvent::Connected` via
/// `acacia_net_drain_events`.
///
/// # Safety
///
/// `addr_ptr` must point to valid UTF-8 of length `addr_len`; `out_conn`
/// must be a writable `u64`.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_connect(
    addr_ptr: *const u8,
    addr_len: i32,
    out_conn: *mut u64,
) -> u32 {
    if out_conn.is_null() {
        return status_invalid("out_conn is null");
    }
    let addr = match parse_addr(addr_ptr, addr_len) {
        Ok(a) => a,
        Err(code) => return code,
    };
    match with_net(|net| net.connect(addr).map_err(map_net_error)) {
        Ok(conn) => {
            unsafe { *out_conn = conn.0 };
            status_ok()
        }
        Err(c) => c,
    }
}

/// Start a QUIC server with a leaf-first DER certificate chain and DER
/// private key. The identity is copied into the restartable session factory.
///
/// # Safety
///
/// Address, certificate, and key pointers must remain readable for this call.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_quic_listen_with_identity(
    addr_ptr: *const u8,
    addr_len: i32,
    certificates: *const FfiByteSlice,
    certificate_count: i32,
    private_key_ptr: *const u8,
    private_key_len: i32,
) -> u32 {
    unsafe {
        quic_start_authority_with_identity(
            false,
            addr_ptr,
            addr_len,
            certificates,
            certificate_count,
            private_key_ptr,
            private_key_len,
        )
    }
}

/// Start a QUIC listen-host with a local gameplay participant and no
/// transport self-connection.
///
/// # Safety
///
/// Address, certificate, and key pointers must remain readable for this call.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_quic_host_with_identity(
    addr_ptr: *const u8,
    addr_len: i32,
    certificates: *const FfiByteSlice,
    certificate_count: i32,
    private_key_ptr: *const u8,
    private_key_len: i32,
) -> u32 {
    unsafe {
        quic_start_authority_with_identity(
            true,
            addr_ptr,
            addr_len,
            certificates,
            certificate_count,
            private_key_ptr,
            private_key_len,
        )
    }
}

unsafe fn quic_start_authority_with_identity(
    host: bool,
    addr_ptr: *const u8,
    addr_len: i32,
    certificates: *const FfiByteSlice,
    certificate_count: i32,
    private_key_ptr: *const u8,
    private_key_len: i32,
) -> u32 {
    let addr = match parse_addr(addr_ptr, addr_len) {
        Ok(addr) => addr,
        Err(code) => return code,
    };
    let certificates = match unsafe { copy_certificates(certificates, certificate_count) } {
        Ok(certificates) => certificates,
        Err(code) => return code,
    };
    let private_key = match unsafe {
        copy_bounded_bytes(
            private_key_ptr,
            private_key_len,
            crate::core::transport::quic::MAX_PRIVATE_KEY_DER_BYTES,
            "private_key",
        )
    } {
        Ok(private_key) => private_key,
        Err(code) => return code,
    };
    let identity = match QuicServerIdentity::from_der(certificates, private_key) {
        Ok(identity) => identity,
        Err(error) => return map_quic_config_error(error),
    };
    match with_net(|net| {
        let transport = TransportConfig::quic_server(identity);
        if host {
            net.start_host_with_and_wait(addr, transport, std::time::Duration::from_secs(1))
        } else {
            net.start_server_with_and_wait(addr, transport, std::time::Duration::from_secs(1))
        }
        .map_err(map_net_error)
    }) {
        Ok(()) => status_ok(),
        Err(code) => code,
    }
}

/// Connect with Mozilla WebPKI roots and an explicit TLS DNS name or IP.
///
/// # Safety
///
/// String pointers must be readable for their declared lengths and
/// `out_conn` must be writable.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_quic_connect_webpki(
    addr_ptr: *const u8,
    addr_len: i32,
    server_name_ptr: *const u8,
    server_name_len: i32,
    out_conn: *mut u64,
) -> u32 {
    if out_conn.is_null() {
        return status_invalid("out_conn is null");
    }
    let addr = match parse_addr(addr_ptr, addr_len) {
        Ok(addr) => addr,
        Err(code) => return code,
    };
    let server_name = match unsafe { copy_server_name(server_name_ptr, server_name_len) } {
        Ok(server_name) => server_name,
        Err(code) => return code,
    };
    let trust = match QuicClientTrust::webpki(server_name) {
        Ok(trust) => trust,
        Err(error) => return map_quic_config_error(error),
    };
    connect_with_quic_trust(addr, trust, out_conn)
}

/// Connect with caller-provided DER trust anchors and an explicit TLS name.
///
/// # Safety
///
/// All input pointers must remain readable for this call and `out_conn` must
/// be writable.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_quic_connect_custom_roots(
    addr_ptr: *const u8,
    addr_len: i32,
    server_name_ptr: *const u8,
    server_name_len: i32,
    roots: *const FfiByteSlice,
    root_count: i32,
    out_conn: *mut u64,
) -> u32 {
    if out_conn.is_null() {
        return status_invalid("out_conn is null");
    }
    let addr = match parse_addr(addr_ptr, addr_len) {
        Ok(addr) => addr,
        Err(code) => return code,
    };
    let server_name = match unsafe { copy_server_name(server_name_ptr, server_name_len) } {
        Ok(server_name) => server_name,
        Err(code) => return code,
    };
    let roots = match unsafe { copy_certificates(roots, root_count) } {
        Ok(roots) => roots,
        Err(code) => return code,
    };
    let trust = match QuicClientTrust::custom_roots(server_name, roots) {
        Ok(trust) => trust,
        Err(error) => return map_quic_config_error(error),
    };
    connect_with_quic_trust(addr, trust, out_conn)
}

/// Connect with an exact DER server-certificate pin and explicit TLS name.
/// Name, validity, and signature checks remain enabled.
///
/// # Safety
///
/// Input pointers must remain readable for this call and `out_conn` must be
/// writable.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_quic_connect_pinned_certificate(
    addr_ptr: *const u8,
    addr_len: i32,
    server_name_ptr: *const u8,
    server_name_len: i32,
    certificate_ptr: *const u8,
    certificate_len: i32,
    out_conn: *mut u64,
) -> u32 {
    if out_conn.is_null() {
        return status_invalid("out_conn is null");
    }
    let addr = match parse_addr(addr_ptr, addr_len) {
        Ok(addr) => addr,
        Err(code) => return code,
    };
    let server_name = match unsafe { copy_server_name(server_name_ptr, server_name_len) } {
        Ok(server_name) => server_name,
        Err(code) => return code,
    };
    let certificate = match unsafe {
        copy_bounded_bytes(
            certificate_ptr,
            certificate_len,
            crate::core::transport::quic::MAX_CERTIFICATE_DER_BYTES,
            "certificate",
        )
    } {
        Ok(certificate) => certificate,
        Err(code) => return code,
    };
    let trust = match QuicClientTrust::pinned_certificate(server_name, certificate) {
        Ok(trust) => trust,
        Err(error) => return map_quic_config_error(error),
    };
    connect_with_quic_trust(addr, trust, out_conn)
}

fn connect_with_quic_trust(addr: SocketAddr, trust: QuicClientTrust, out_conn: *mut u64) -> u32 {
    match with_net(|net| {
        net.connect_with(addr, TransportConfig::quic_client(trust))
            .map_err(map_net_error)
    }) {
        Ok(conn) => {
            unsafe { *out_conn = conn.0 };
            status_ok()
        }
        Err(code) => code,
    }
}

/// Stop the active endpoint and wait up to one second for socket teardown.
/// On success the same world session can be restarted immediately.
#[no_mangle]
pub extern "C" fn acacia_net_stop() -> u32 {
    match with_net(|net| {
        net.stop_and_wait(std::time::Duration::from_secs(1))
            .map_err(map_net_error)
    }) {
        Ok(()) => status_ok(),
        Err(code) => code,
    }
}

/// Copy the current role/state/generation and generation-scoped lifecycle
/// queue overflow counters into `out_status`.
///
/// # Safety
///
/// `out_status` must point to writable storage for one [`FfiSessionStatus`].
#[no_mangle]
pub unsafe extern "C" fn acacia_net_session_status(out_status: *mut FfiSessionStatus) -> u32 {
    if out_status.is_null() {
        return status_invalid("out_status is null");
    }
    match with_net(|net| {
        let status = net.status();
        let (engine_events_dropped, ffi_events_dropped) = net.event_drop_counts();
        Ok(FfiSessionStatus {
            role: FfiSessionRole::from(status.role) as u8,
            state: FfiSessionState::from(status.state) as u8,
            _pad0: [0; 6],
            generation: status.generation.0,
            engine_events_dropped,
            ffi_events_dropped,
        })
    }) {
        Ok(status) => {
            unsafe { *out_status = status };
            status_ok()
        }
        Err(code) => code,
    }
}

/// Generate matching local-development server credentials. Both outputs are
/// DER and can be persisted, passed to
/// `acacia_net_quic_listen_with_identity`, and pinned by clients.
///
/// On insufficient capacity, required lengths are written and no bytes are
/// copied. Retrying generates a new matching certificate/key pair, so callers
/// should grow both buffers and discard any previous contents.
///
/// # Safety
///
/// All pointers must be valid for their declared capacities. Length outputs
/// must be writable.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_quic_generate_local_development_identity(
    server_name_ptr: *const u8,
    server_name_len: i32,
    certificate_out: *mut u8,
    certificate_capacity: i32,
    out_certificate_len: *mut i32,
    private_key_out: *mut u8,
    private_key_capacity: i32,
    out_private_key_len: *mut i32,
) -> u32 {
    if out_certificate_len.is_null() || out_private_key_len.is_null() {
        return status_invalid("identity output length pointer is null");
    }
    if certificate_capacity < 0 || private_key_capacity < 0 {
        return status_invalid("identity output capacity is negative");
    }
    let server_name = match unsafe { copy_server_name(server_name_ptr, server_name_len) } {
        Ok(server_name) => server_name,
        Err(code) => return code,
    };
    let identity = match QuicLocalDevelopmentIdentity::generate(server_name) {
        Ok(identity) => identity,
        Err(error) => return map_quic_config_error(error),
    };
    let certificate = identity.certificate_der();
    let private_key = identity.private_key_der();
    unsafe {
        *out_certificate_len = certificate.len() as i32;
        *out_private_key_len = private_key.len() as i32;
    }
    if certificate_out.is_null()
        || private_key_out.is_null()
        || (certificate_capacity as usize) < certificate.len()
        || (private_key_capacity as usize) < private_key.len()
    {
        return status_invalid("local-development identity output buffer is too small");
    }
    unsafe {
        std::ptr::copy_nonoverlapping(certificate.as_ptr(), certificate_out, certificate.len());
        std::ptr::copy_nonoverlapping(private_key.as_ptr(), private_key_out, private_key.len());
    }
    status_ok()
}

/// Close a connection. `NetEvent::Disconnected` follows.
#[no_mangle]
pub extern "C" fn acacia_net_disconnect(conn: u64) -> u32 {
    match with_net(|net| {
        net.disconnect(ConnectionId(conn));
        Ok(())
    }) {
        Ok(()) => status_ok(),
        Err(c) => c,
    }
}

/// Copy the current list of connected `ConnectionId`s into the caller's
/// buffer. If `buf` is null or `buf_capacity` is too small, writes
/// `*out_count = <required>` and returns `Ok` without copying. Otherwise
/// writes the ids and `*out_count = <copied>`.
///
/// # Safety
///
/// `buf` must point to a writable `[u64; buf_capacity]` (or be null);
/// `out_count` must be a writable `i32`.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_connections(
    buf: *mut u64,
    buf_capacity: i32,
    out_count: *mut i32,
) -> u32 {
    if out_count.is_null() {
        return status_invalid("out_count is null");
    }
    match with_net(|net| {
        let conns = net.connections();
        Ok(conns)
    }) {
        Ok(conns) => {
            unsafe { *out_count = conns.len() as i32 };
            if buf.is_null() || buf_capacity < conns.len() as i32 {
                return status_ok();
            }
            for (i, c) in conns.iter().enumerate() {
                unsafe { *buf.add(i) = c.0 };
            }
            status_ok()
        }
        Err(c) => c,
    }
}

// ---------------------------------------------------------------------------
// Message registration + raw-bytes send/recv
// ---------------------------------------------------------------------------

/// Declare that the local app sends messages with the given
/// `MessageTypeId` on the given channel kind. Idempotent; safe to call
/// repeatedly. Returns `net_status::Conflict` if the same id was
/// already registered with a different channel kind.
#[no_mangle]
pub extern "C" fn acacia_net_register_send(type_id: u64, channel: u8) -> u32 {
    let Some(channel) = FfiChannelKind::from_u8(channel) else {
        return status_invalid("invalid channel kind");
    };
    match with_net(|net| {
        net.register_raw_send(MessageTypeId(type_id), channel.into())
            .map_err(map_net_error)
    }) {
        Ok(()) => status_ok(),
        Err(c) => c,
    }
}

/// Declare that the local app receives messages with the given
/// `MessageTypeId` on the given channel kind. Idempotent; safe to call
/// repeatedly. The receive path is materialised lazily — frames received
/// before this call are dropped with a warning.
#[no_mangle]
pub extern "C" fn acacia_net_register_recv(type_id: u64, channel: u8) -> u32 {
    let Some(channel) = FfiChannelKind::from_u8(channel) else {
        return status_invalid("invalid channel kind");
    };
    match with_net(|net| {
        net.register_raw_wire(MessageTypeId(type_id), channel.into())
            .map_err(map_net_error)?;
        if net.has_raw_inbox(MessageTypeId(type_id)) {
            return Ok(());
        }
        net.register_raw_recv(MessageTypeId(type_id), channel.into())
            .map(|_queue| ())
            .map_err(map_net_error)
    }) {
        Ok(()) => status_ok(),
        Err(c) => c,
    }
}

/// Send a pre-encoded payload of the given `MessageTypeId` on `channel`
/// to `conn`. The payload is the body the receiver's bincode decoder
/// will see; framing happens inside Rust. Returns
/// `net_status::Backpressure` when the outbound queue is full.
///
/// # Safety
///
/// `bytes_ptr` must point to a readable buffer of length `bytes_len`
/// (or be null if `bytes_len == 0`).
#[no_mangle]
pub unsafe extern "C" fn acacia_net_send_bytes(
    conn: u64,
    type_id: u64,
    channel: u8,
    bytes_ptr: *const u8,
    bytes_len: i32,
) -> u32 {
    let Some(channel) = FfiChannelKind::from_u8(channel) else {
        return status_invalid("invalid channel kind");
    };
    if bytes_len < 0 {
        return status_invalid("bytes_len is negative");
    }
    if bytes_len as usize > crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES {
        return map_net_error(NetError::FrameTooLarge(bytes_len as usize));
    }
    let payload: &[u8] = if bytes_len == 0 {
        &[]
    } else if bytes_ptr.is_null() {
        return status_invalid("bytes_ptr is null but bytes_len > 0");
    } else {
        unsafe { std::slice::from_raw_parts(bytes_ptr, bytes_len as usize) }
    };
    match with_net(|net| {
        net.send_raw(
            ConnectionId(conn),
            MessageTypeId(type_id),
            channel.into(),
            payload,
        )
        .map_err(map_net_error)
    }) {
        Ok(()) => status_ok(),
        Err(c) => c,
    }
}

/// Broadcast variant of [`acacia_net_send_bytes`]. Returns `Ok` even if
/// no connections are currently live (the message is silently dropped
/// by the driver loop).
///
/// # Safety
///
/// Same as [`acacia_net_send_bytes`].
#[no_mangle]
pub unsafe extern "C" fn acacia_net_broadcast_bytes(
    type_id: u64,
    channel: u8,
    bytes_ptr: *const u8,
    bytes_len: i32,
) -> u32 {
    let Some(channel) = FfiChannelKind::from_u8(channel) else {
        return status_invalid("invalid channel kind");
    };
    if bytes_len < 0 {
        return status_invalid("bytes_len is negative");
    }
    if bytes_len as usize > crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES {
        return map_net_error(NetError::FrameTooLarge(bytes_len as usize));
    }
    let payload: &[u8] = if bytes_len == 0 {
        &[]
    } else if bytes_ptr.is_null() {
        return status_invalid("bytes_ptr is null but bytes_len > 0");
    } else {
        unsafe { std::slice::from_raw_parts(bytes_ptr, bytes_len as usize) }
    };
    match with_net(|net| {
        net.broadcast_raw(MessageTypeId(type_id), channel.into(), payload)
            .map_err(map_net_error)
    }) {
        Ok(()) => status_ok(),
        Err(c) => c,
    }
}

/// Drain the raw inbox for `type_id` into the caller-provided buffer.
///
/// On success writes up to `capacity` `FfiRawIncoming` records into
/// `out_records` and up to `payload_capacity` bytes into `payload_buf`.
/// Records reference their payload via `payload_offset` /
/// `payload_len` inside `payload_buf`. Writes `*out_count` and
/// `*out_payload_used` with the actual sizes consumed.
///
/// If either buffer is too small for the next record, that record is
/// **left in the queue** (the drain is partial — call again with larger
/// buffers). Returns `Ok` whether the drain is partial or complete; C#
/// inspects `*out_count` vs. the remaining inbox depth (via
/// `acacia_net_inbox_len`) to decide whether to call again.
///
/// # Safety
///
/// `out_records`/`payload_buf` must each point to a writable buffer of
/// the corresponding capacity, or be null (capacity must be 0 in that
/// case). `out_count` and `out_payload_used` must be writable.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_inbox_drain(
    type_id: u64,
    out_records: *mut FfiRawIncoming,
    capacity: i32,
    payload_buf: *mut u8,
    payload_capacity: i32,
    out_count: *mut i32,
    out_payload_used: *mut i32,
) -> u32 {
    if out_count.is_null() || out_payload_used.is_null() {
        return status_invalid("out_count or out_payload_used is null");
    }
    if capacity < 0 || payload_capacity < 0 {
        return status_invalid("negative capacity");
    }
    if capacity > 0 && out_records.is_null() {
        return status_invalid("out_records null with non-zero capacity");
    }
    if payph_capacity_invalid(payload_buf, payload_capacity) {
        return status_invalid("payload_buf null with non-zero capacity");
    }

    match with_net(|net| {
        let queue = match net.runtime().raw_inbox_handle(MessageTypeId(type_id)) {
            Some(q) => q,
            None => {
                // No inbox registered = no messages to drain. Set
                // counts to zero and succeed.
                return Ok(0u32);
            }
        };
        // Pop while we have room in both buffers.
        let mut q = queue.lock().expect("raw inbox queue poisoned");
        let mut wrote_records: i32 = 0;
        let mut wrote_payload: i32 = 0;
        while wrote_records < capacity {
            let Some(needed) = q.front_payload_len() else {
                break;
            };
            if wrote_payload as usize + needed > payload_capacity as usize {
                break;
            }
            let (from, channel, payload) = q.pop_front().expect("checked front");
            let record = FfiRawIncoming {
                from: from.0,
                channel: channel as u8,
                _pad: [0; 3],
                payload_offset: wrote_payload as u32,
                payload_len: payload.len() as u32,
                _reserved: 0,
            };
            unsafe {
                *out_records.add(wrote_records as usize) = record;
                if !payload.is_empty() {
                    std::ptr::copy_nonoverlapping(
                        payload.as_ptr(),
                        payload_buf.add(wrote_payload as usize),
                        payload.len(),
                    );
                }
            }
            wrote_records += 1;
            wrote_payload += needed as i32;
        }
        unsafe {
            *out_count = wrote_records;
            *out_payload_used = wrote_payload;
        }
        Ok(0u32)
    }) {
        Ok(_) => status_ok(),
        Err(c) => c,
    }
}

fn payph_capacity_invalid(payload_buf: *mut u8, payload_capacity: i32) -> bool {
    payload_capacity > 0 && payload_buf.is_null()
}

/// Returns the current pending-message count for the raw inbox keyed by
/// `type_id`, or 0 if no inbox is registered. Useful as a cheap
/// "should I bother allocating drain buffers?" probe.
///
/// # Safety
///
/// `out_len` must point to writable memory for one `i32`.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_inbox_len(type_id: u64, out_len: *mut i32) -> u32 {
    if out_len.is_null() {
        return status_invalid("out_len is null");
    }
    match with_net(|net| {
        let len = net
            .runtime()
            .raw_inbox_handle(MessageTypeId(type_id))
            .map(|q| q.lock().expect("raw inbox queue poisoned").len())
            .unwrap_or(0);
        Ok(len as i32)
    }) {
        Ok(n) => {
            unsafe { *out_len = n };
            status_ok()
        }
        Err(c) => c,
    }
}

/// Returns the byte length required to drain the next raw inbox record for
/// `type_id`, or 0 when the inbox is empty or not registered. Callers can use
/// this before [`acacia_net_inbox_drain`] to size the shared payload buffer
/// without removing the record.
///
/// # Safety
///
/// `out_len` must point to writable memory for one `i32`.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_inbox_next_payload_len(type_id: u64, out_len: *mut i32) -> u32 {
    if out_len.is_null() {
        return status_invalid("out_len is null");
    }
    match with_net(|net| {
        let len = net
            .runtime()
            .raw_inbox_handle(MessageTypeId(type_id))
            .and_then(|q| {
                q.lock()
                    .expect("raw inbox queue poisoned")
                    .front_payload_len()
            })
            .unwrap_or(0);
        Ok(len as i32)
    }) {
        Ok(n) => {
            unsafe { *out_len = n };
            status_ok()
        }
        Err(c) => c,
    }
}

// ---------------------------------------------------------------------------
// Lifecycle event polling
// ---------------------------------------------------------------------------

/// Drain up to `capacity` `NetEvent`s into `out_events`. Writes the
/// number actually filled into `*out_count`. C# polls this once per
/// frame (typically at the start of `Update`).
///
/// This is an independent destructive cursor over a bounded runtime queue.
/// A partial drain leaves the remaining burst queued for the next call and a
/// completed drain never repeats records. Overflow drops the oldest record;
/// query [`acacia_net_session_status`] for the generation-scoped count.
///
/// # Safety
///
/// `out_events` must point to a writable `[FfiNetEvent; capacity]` (or be
/// null if `capacity == 0`). `out_count` must be writable.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_drain_events(
    out_events: *mut FfiNetEvent,
    capacity: i32,
    out_count: *mut i32,
) -> u32 {
    if out_count.is_null() {
        return status_invalid("out_count is null");
    }
    if capacity < 0 {
        return status_invalid("negative capacity");
    }
    if capacity > 0 && out_events.is_null() {
        return status_invalid("out_events null with non-zero capacity");
    }
    match with_net(|net| Ok(net.runtime().drain_ffi_events(capacity as usize))) {
        Ok(events) => {
            let n = events.len() as i32;
            for (i, ev) in events.iter().enumerate() {
                let record = encode_event(ev);
                unsafe { *out_events.add(i) = record };
            }
            unsafe { *out_count = n };
            status_ok()
        }
        Err(code) => code,
    }
}

fn encode_event(ev: &NetEvent) -> FfiNetEvent {
    let mut out = FfiNetEvent::default();
    match ev {
        NetEvent::Connected { conn, addr } => {
            out.kind = FfiNetEventKind::Connected as u8;
            out.has_conn = 1;
            out.conn = conn.0;
            encode_addr(addr, &mut out.addr_v6, &mut out.addr_port);
        }
        NetEvent::Disconnected { conn, reason } => {
            out.kind = FfiNetEventKind::Disconnected as u8;
            out.has_conn = 1;
            out.conn = conn.0;
            out.disconnect_reason = FfiDisconnectReason::from(reason) as u8;
            if let Some(ctx) = disconnect_ctx(reason) {
                encode_event_detail(&mut out, ctx);
            }
        }
        NetEvent::Error { conn, error } => {
            out.kind = FfiNetEventKind::Error as u8;
            if let Some(c) = conn {
                out.has_conn = 1;
                out.conn = c.0;
            }
            encode_event_detail(&mut out, error);
        }
    }
    out
}

fn encode_event_detail(out: &mut FfiNetEvent, detail: &str) {
    let mut len = detail.len().min(FFI_NET_EVENT_DETAIL_CAPACITY);
    while !detail.is_char_boundary(len) {
        len -= 1;
    }
    out.detail[..len].copy_from_slice(&detail.as_bytes()[..len]);
    out.detail_len = len as u16;
    out.detail_truncated = u8::from(len < detail.len());
}

fn disconnect_ctx(reason: &DisconnectReason) -> Option<&str> {
    match reason {
        DisconnectReason::LocalClose | DisconnectReason::RemoteClose => None,
        DisconnectReason::Lost(s) | DisconnectReason::AuthRejected(s) => Some(s.as_str()),
    }
}

fn encode_addr(addr: &SocketAddr, out: &mut [u8; 16], port: &mut u16) {
    *port = addr.port();
    match addr {
        SocketAddr::V4(v4) => {
            // IPv4-mapped IPv6: ::ffff:a.b.c.d
            out[10] = 0xff;
            out[11] = 0xff;
            let octets = v4.ip().octets();
            out[12] = octets[0];
            out[13] = octets[1];
            out[14] = octets[2];
            out[15] = octets[3];
        }
        SocketAddr::V6(v6) => {
            out.copy_from_slice(&v6.ip().octets());
        }
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn parse_addr(addr_ptr: *const u8, addr_len: i32) -> Result<SocketAddr, u32> {
    if addr_ptr.is_null() || addr_len < 0 {
        return Err(status_invalid("invalid addr pointer/length"));
    }
    // Validate the attacker-controlled length before constructing a slice.
    // This comfortably covers IPv4, bracketed IPv6, and scoped IPv6 names.
    const MAX_SOCKET_ADDRESS_BYTES: i32 = 256;
    if addr_len > MAX_SOCKET_ADDRESS_BYTES {
        return Err(status_invalid("addr_len exceeds 256-byte cap"));
    }
    let slice = unsafe { std::slice::from_raw_parts(addr_ptr, addr_len as usize) };
    let s = std::str::from_utf8(slice).map_err(|_| status_invalid("addr is not valid UTF-8"))?;
    s.parse::<SocketAddr>()
        .map_err(|e| status_invalid(&format!("addr parse: {e}")))
}

unsafe fn copy_bounded_bytes(
    ptr: *const u8,
    len: i32,
    max_len: usize,
    label: &str,
) -> Result<Vec<u8>, u32> {
    if ptr.is_null() || len <= 0 {
        return Err(status_invalid(&format!(
            "{label} pointer/length is invalid"
        )));
    }
    let len = len as usize;
    if len > max_len {
        return Err(status_invalid(&format!(
            "{label} exceeds {max_len}-byte cap"
        )));
    }
    Ok(unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec())
}

unsafe fn copy_server_name(ptr: *const u8, len: i32) -> Result<String, u32> {
    let bytes = unsafe {
        copy_bounded_bytes(
            ptr,
            len,
            crate::core::transport::quic::MAX_SERVER_NAME_BYTES,
            "server_name",
        )?
    };
    String::from_utf8(bytes).map_err(|_| status_invalid("server_name is not valid UTF-8"))
}

unsafe fn copy_certificates(
    certificates: *const FfiByteSlice,
    certificate_count: i32,
) -> Result<Vec<Vec<u8>>, u32> {
    if certificates.is_null() || certificate_count <= 0 {
        return Err(status_invalid("certificate chain pointer/count is invalid"));
    }
    let certificate_count = certificate_count as usize;
    if certificate_count > crate::core::transport::quic::MAX_CERTIFICATE_CHAIN_LENGTH {
        return Err(status_invalid("certificate chain exceeds 16-entry cap"));
    }
    let slices = unsafe { std::slice::from_raw_parts(certificates, certificate_count) };
    let mut copied = Vec::with_capacity(certificate_count);
    for (index, certificate) in slices.iter().enumerate() {
        copied.push(unsafe {
            copy_bounded_bytes(
                certificate.ptr,
                certificate.len,
                crate::core::transport::quic::MAX_CERTIFICATE_DER_BYTES,
                &format!("certificate[{index}]"),
            )?
        });
    }
    Ok(copied)
}

fn map_quic_config_error(error: crate::QuicConfigError) -> u32 {
    status_invalid(&error.to_string())
}

// ---------------------------------------------------------------------------
// Module-specific FFI entry points
// ---------------------------------------------------------------------------
//
// `acacia_net_rpc_send` is fully wired for `Single` and `All` targets
// (W9 C-B1). `Owner` / `Others` are not valid FFI targets; managed code
// resolves those forms to `Single` or `All` before crossing the C ABI.

/// Forward an RPC payload to one or more peers.
///
/// `target_kind` encodes the `RpcTarget` discriminant emitted by the C#
/// source generator:
/// - `0` (Single): send to `target_conn` only.
/// - `1` (All): broadcast to every connected peer.
/// - `2` (Owner): invalid at this ABI boundary. The source generator must
///   pre-resolve `Owner` to a `ClientId` and call with `target_kind = 0`
///   (`Single`).
/// - `3` (Others): invalid at this ABI boundary. The source generator must
///   broadcast through `target_kind = 1` after applying any managed-side
///   filtering, or send one `Single` call per recipient.
///
/// Channel kind is always `ReliableOrdered` for RPCs (consistent with
/// the W6 spec: RPCs are reliable + ordered relative to other RPCs on
/// the same wire id). If the caller needs a different kind they should
/// use `acacia_net_send_bytes` directly.
///
/// # Safety
///
/// `bytes_ptr` must point to a readable buffer of length `bytes_len`
/// (or be null if `bytes_len == 0`).
#[no_mangle]
pub unsafe extern "C" fn acacia_net_rpc_send(
    type_id: u64,
    target_kind: u8,
    target_conn: u64,
    bytes_ptr: *const u8,
    bytes_len: i32,
) -> u32 {
    if bytes_len < 0 {
        return status_invalid("bytes_len is negative");
    }
    if bytes_len as usize > crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES {
        return map_net_error(NetError::FrameTooLarge(bytes_len as usize));
    }
    let payload: &[u8] = if bytes_len == 0 {
        &[]
    } else if bytes_ptr.is_null() {
        return status_invalid("bytes_ptr is null but bytes_len > 0");
    } else {
        unsafe { std::slice::from_raw_parts(bytes_ptr, bytes_len as usize) }
    };
    // RPCs always use ReliableOrdered. The C# generator that calls this
    // assumes RPCs preserve issue order; see `RpcTarget` in
    // `dotnet/Acacia/Engine/NetworkingAttributes.cs` and the wire
    // expectations documented in W6.
    let channel = ChannelKind::ReliableOrdered;
    let type_id = MessageTypeId(type_id);

    match target_kind {
        0 /* Single */ => {
            match with_net(|net| {
                net.send_raw(ConnectionId(target_conn), type_id, channel, payload)
                    .map_err(map_net_error)
            }) {
                Ok(()) => status_ok(),
                Err(c) => c,
            }
        }
        1 /* All */ => {
            match with_net(|net| {
                net.broadcast_raw(type_id, channel, payload)
                    .map_err(map_net_error)
            }) {
                Ok(()) => status_ok(),
                Err(c) => c,
            }
        }
        2 /* Owner */ | 3 /* Others */ => status_invalid(
            "acacia_net_rpc_send: Owner/Others targets must be resolved to Single or All before FFI",
        ),
        _ => status_invalid("invalid target_kind (expected 0=Single, 1=All, 2=Owner, 3=Others)"),
    }
}

// ---------------------------------------------------------------------------
// Internal accessor: runtime handle on Net
// ---------------------------------------------------------------------------
//
// The FFI inbox-drain path needs the runtime's raw-inbox map. We add a
// pub(crate) accessor on `Net` rather than exposing `NetRuntimeHandle`
// from the public API.
impl Net {
    pub(crate) fn runtime(&self) -> &crate::core::runtime::NetRuntimeHandle {
        &self.runtime
    }
}

// ---------------------------------------------------------------------------
// W8.5 fix A2: standalone bootstrap
// ---------------------------------------------------------------------------
//
// Until W8.5, every FFI entry-point required the thread-local world pointer
// to be set by `acacia-runtime`. Tools / samples / integration tests that
// only want to exercise the networking surface had no way in -- the bare
// dotnet test host triggered `WorldUnavailable (111)` on every call.
//
// `acacia_net_standalone_create` builds a private `App` with `NetPlugin`,
// stores it in a creator-thread registry, sets the thread-local world pointer
// to its `World`, and returns a process-unique opaque registry ID.
// `acacia_net_standalone_tick` drives `App::update_guarded()`.
// `acacia_net_standalone_destroy` clears the thread-local pointer and drops
// the App only when called from the creator thread.
//
// The standalone session is intended for harnesses; production games
// continue to drive the engine runtime which manages the world pointer
// via its existing path.

use acacia_app::App;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};

/// Process-wide monotonically allocated registry identity. IDs are never raw
/// addresses and are never intentionally reused, so stale values cannot alias
/// a later allocation during a process lifetime.
static NEXT_STANDALONE_SESSION_ID: AtomicU64 = AtomicU64::new(1);

thread_local! {
    /// Standalone Apps are deliberately stored in a creator-thread registry.
    /// `App` need not be `Send`, arbitrary integers are only map keys, and a
    /// foreign thread can neither access nor free another thread's session.
    static STANDALONE_SESSIONS: RefCell<HashMap<u64, StandaloneSession>> =
        RefCell::new(HashMap::new());
}

/// Registry-owned standalone `App` + thread-local world-pointer lifetime.
struct StandaloneSession {
    /// Boxed App so the World pointer we stash in TLS stays stable.
    app: Box<App>,
    creator_thread: std::thread::ThreadId,
    /// Tracks whether `set_world_ptr` succeeded. Cleared on explicit destroy.
    world_ptr_installed: bool,
    /// A guarded tick panic leaves the world in an unspecified state. Keep the
    /// session registered for creator-thread teardown, but never drive it
    /// again after the first failure.
    tick_failure: Option<String>,
}

fn next_standalone_session_id() -> u64 {
    loop {
        let id = NEXT_STANDALONE_SESSION_ID.fetch_add(1, AtomicOrdering::Relaxed);
        if id != 0 {
            return id;
        }
    }
}

fn take_standalone_session(handle: u64) -> Result<StandaloneSession, u32> {
    if handle == 0 {
        return Err(status_invalid("standalone: session handle is zero"));
    }
    STANDALONE_SESSIONS.with(|sessions| {
        sessions.borrow_mut().remove(&handle).ok_or_else(|| {
            status_invalid("standalone: unknown, stale, or non-creator-thread session handle")
        })
    })
}

fn restore_standalone_session(handle: u64, session: StandaloneSession) {
    STANDALONE_SESSIONS.with(|sessions| {
        let previous = sessions.borrow_mut().insert(handle, session);
        debug_assert!(previous.is_none());
    });
}

/// Bootstrap a standalone networking session. On success returns a handle
/// via `out_handle` and sets the thread-local world pointer.
///
/// `mode`:
/// - 0 = QUIC client (no listen address). Use `acacia_net_connect` next.
/// - 1 = QUIC server. `addr_ptr/addr_len` is the listen address.
///
/// Calling this from a thread that already has a world pointer installed
/// returns `net_status::Conflict` and does not allocate.
///
/// # Safety
///
/// `out_handle` must be a writable `u64`. `addr_ptr/addr_len` must be a
/// valid UTF-8 socket address when `mode == 1`.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_standalone_create(
    mode: u8,
    _addr_ptr: *const u8,
    _addr_len: i32,
    out_handle: *mut u64,
) -> u32 {
    if out_handle.is_null() {
        return status_invalid("out_handle is null");
    }
    use crate::core::plugin::{NetPlugin, TransportChoice};

    let mut plugin = NetPlugin::new().same_thread();
    if mode == 1 {
        return status_invalid(
            "standalone QUIC server identity required; use acacia_net_standalone_create_quic_server",
        );
    } else if mode == 0 {
        plugin = plugin.transport(TransportChoice::QuicClient);
    } else {
        return status_invalid("invalid mode (expected 0=client, 1=server)");
    }

    let mut app = Box::new(App::new());
    app.add_plugin(plugin);

    let world_ptr: *mut acacia_ecs::World = &mut app.world as *mut acacia_ecs::World;
    let installed = set_world_ptr(world_ptr);
    if !installed {
        set_last_error("standalone: thread-local world pointer is already active");
        return net_status::Conflict;
    }

    let handle = next_standalone_session_id();
    let session = StandaloneSession {
        app,
        creator_thread: std::thread::current().id(),
        world_ptr_installed: true,
        tick_failure: None,
    };
    STANDALONE_SESSIONS.with(|sessions| {
        let previous = sessions.borrow_mut().insert(handle, session);
        debug_assert!(previous.is_none());
    });
    unsafe {
        *out_handle = handle;
    }
    status_ok()
}

/// Bootstrap a standalone QUIC server with an explicit DER identity.
///
/// # Safety
///
/// All pointers follow the same contracts as
/// [`acacia_net_standalone_create`] and
/// [`acacia_net_quic_listen_with_identity`].
#[no_mangle]
pub unsafe extern "C" fn acacia_net_standalone_create_quic_server(
    addr_ptr: *const u8,
    addr_len: i32,
    certificates: *const FfiByteSlice,
    certificate_count: i32,
    private_key_ptr: *const u8,
    private_key_len: i32,
    out_handle: *mut u64,
) -> u32 {
    let create_status = unsafe { acacia_net_standalone_create(0, std::ptr::null(), 0, out_handle) };
    if create_status != status_ok() {
        return create_status;
    }
    let listen_status = unsafe {
        acacia_net_quic_listen_with_identity(
            addr_ptr,
            addr_len,
            certificates,
            certificate_count,
            private_key_ptr,
            private_key_len,
        )
    };
    if listen_status != status_ok() {
        let handle = unsafe { *out_handle };
        let _ = unsafe { acacia_net_standalone_destroy(handle) };
        unsafe { *out_handle = 0 };
    }
    listen_status
}

/// Drive one schedule tick on a standalone session. The session must have
/// been created with `acacia_net_standalone_create` on the same thread.
///
/// # Safety
///
/// No raw pointer is dereferenced. Unknown, stale, random, and foreign-thread
/// registry IDs are rejected with `InvalidArgument`.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_standalone_tick(handle: u64) -> u32 {
    let mut session = match take_standalone_session(handle) {
        Ok(session) => session,
        Err(code) => return code,
    };
    debug_assert_eq!(session.creator_thread, std::thread::current().id());
    if let Some(error) = session.tick_failure.clone() {
        restore_standalone_session(handle, session);
        set_last_error(&error);
        return net_status::Transport;
    }
    // The world pointer is already set; App::update_guarded will see Net via
    // the TLS path the rest of the FFI uses and prevents a system panic from
    // unwinding across `extern "C"`.
    match session.app.update_guarded() {
        Ok(()) => {
            restore_standalone_session(handle, session);
            status_ok()
        }
        Err(panic) => {
            let mut error = format!("standalone tick failed: {panic}");
            if error.len() > crate::core::net::NET_EVENT_DETAIL_CAPACITY {
                let mut end = crate::core::net::NET_EVENT_DETAIL_CAPACITY;
                while !error.is_char_boundary(end) {
                    end -= 1;
                }
                error.truncate(end);
            }
            session.tick_failure = Some(error.clone());
            restore_standalone_session(handle, session);
            set_last_error(&error);
            net_status::Transport
        }
    }
}

/// Read the server-issued identity for this client in the authority's
/// connection-id namespace.
///
/// Semantics:
/// - On a **server** (i.e. `Net::listen` has been called on this app),
///   the local app does not have a peer connection that refers back to
///   itself; this returns `0` (`ClientId::None` on the C# side). The C#
///   bridge treats `0` as "I am the server" and gates
///   `NetworkIdentity.IsOwner` accordingly.
/// - On a **client**, this returns the identity allocated by the accepting
///   server and delivered over Acacia's reliable internal control lane. It is
///   deliberately not the client's endpoint-local upstream connection handle.
/// - Before that assignment arrives, and after disconnect/stop, this returns
///   `0`. Callers should retry on a later tick.
///
/// # Safety
///
/// `out_conn` must be a writable `u64`.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_local_client_id(out_conn: *mut u64) -> u32 {
    if out_conn.is_null() {
        return status_invalid("out_conn is null");
    }
    match with_net(|net| {
        if net.is_server() {
            // Server: no peer link to ourselves; the sentinel is 0
            // (ClientId::None on the C# side).
            return Ok(0u64);
        }
        Ok(net.authoritative_client_id().map(|id| id.0).unwrap_or(0))
    }) {
        Ok(raw) => {
            unsafe { *out_conn = raw };
            status_ok()
        }
        Err(c) => c,
    }
}

/// Tear down a standalone session, clearing the thread-local world
/// pointer and dropping the App.
///
/// # Safety
///
/// Teardown succeeds only on the creator thread. Foreign-thread calls cannot
/// find the ID in their registry and therefore cannot free the owning App.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_standalone_destroy(handle: u64) -> u32 {
    if handle == 0 {
        return status_ok();
    }
    let mut session = match take_standalone_session(handle) {
        Ok(session) => session,
        Err(code) => return code,
    };
    debug_assert_eq!(session.creator_thread, std::thread::current().id());
    if session.world_ptr_installed {
        let _ = clear_world_ptr();
        session.world_ptr_installed = false;
    }
    drop(session);
    status_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detail(record: &FfiNetEvent) -> &str {
        std::str::from_utf8(&record.detail[..record.detail_len as usize]).unwrap()
    }

    #[test]
    fn disconnect_detail_is_inline_and_truncated_on_utf8_boundary() {
        let original = "network-lost-é".repeat(64);
        let event = NetEvent::Disconnected {
            conn: ConnectionId(7),
            reason: DisconnectReason::Lost(original.clone()),
        };
        let record = encode_event(&event);
        assert_eq!(record.kind, FfiNetEventKind::Disconnected as u8);
        assert_eq!(record.disconnect_reason, FfiDisconnectReason::Lost as u8);
        assert_eq!(record.detail_truncated, 1);
        assert!(record.detail_len as usize <= FFI_NET_EVENT_DETAIL_CAPACITY);
        assert!(original.starts_with(detail(&record)));
    }

    #[test]
    fn error_records_keep_independent_detail() {
        let first = encode_event(&NetEvent::Error {
            conn: Some(ConnectionId(1)),
            error: "first failure".into(),
        });
        let second = encode_event(&NetEvent::Error {
            conn: Some(ConnectionId(2)),
            error: "second failure".into(),
        });
        assert_eq!(detail(&first), "first failure");
        assert_eq!(detail(&second), "second failure");
    }

    #[test]
    fn standalone_tick_restores_registry_after_schedule_panic() {
        let _ = clear_world_ptr();
        let mut app = Box::new(App::new());
        app.add_exclusive_system(acacia_ecs::schedule::Phase::Update, |_world| {
            panic!("standalone schedule exploded");
        });
        let world_ptr: *mut acacia_ecs::World = &mut app.world;
        assert!(set_world_ptr(world_ptr));

        let handle = next_standalone_session_id();
        restore_standalone_session(
            handle,
            StandaloneSession {
                app,
                creator_thread: std::thread::current().id(),
                world_ptr_installed: true,
                tick_failure: None,
            },
        );

        let status = unsafe { acacia_net_standalone_tick(handle) };
        assert_eq!(status, net_status::Transport);
        assert!(STANDALONE_SESSIONS.with(|sessions| sessions.borrow().contains_key(&handle)));

        let mut error = [0u8; 256];
        let len = unsafe {
            acacia_scripting_core::error_buffer::acacia_get_last_error(
                error.as_mut_ptr(),
                error.len() as i32,
            )
        };
        let message = std::str::from_utf8(&error[..len.saturating_sub(1) as usize]).unwrap();
        assert!(
            message.contains("standalone schedule exploded"),
            "{message}"
        );

        assert_eq!(
            unsafe { acacia_net_standalone_tick(handle) },
            net_status::Transport,
            "a panic-damaged standalone world must not be driven again"
        );

        assert_eq!(
            unsafe { acacia_net_standalone_destroy(handle) },
            status_ok()
        );
        let _ = clear_world_ptr();
    }
}
