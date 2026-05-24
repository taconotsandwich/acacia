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
//! - Error text: thread-local, set via `set_last_error`, read with
//!   `acacia_get_last_error`. Same primitive C# already binds against.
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
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;

use crate::core::channel::ChannelKind;
use crate::core::error::{DisconnectReason, NetError};
use crate::core::message::MessageTypeId;
use crate::core::net::{ConnectionId, Net, NetEvent};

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
    /// Error message text is in the thread-local error buffer for the
    /// most recent drain; future drains overwrite it. C# bridges typically
    /// surface error events synchronously inside the drain loop.
    Error = 2,
}

/// FFI tag for `DisconnectReason`. The string context for
/// `Lost`/`AuthRejected` is plumbed via the thread-local error buffer at
/// drain time.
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

/// FFI-safe `NetEvent` record. C# pre-allocates a `[N]FfiNetEvent` buffer
/// and passes it to `acacia_net_drain_events`. Fields that don't apply to
/// a given variant are zeroed.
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
}

const _: () = assert_size_align::<FfiNetEvent>(40, 8);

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
    /// `NetError::NotImplemented`. The C ABI stub for an
    /// rpc/authority/prediction entry has not yet been wired through.
    pub const NotImplemented: u32 = 108;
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
        NetError::NotImplemented(_) => net_status::NotImplemented,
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
    match with_world(|world| world.get_resource::<Net>().map(|net| f(net))) {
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
/// `"127.0.0.1:7777"` or `"[::1]:7777"`). Returns immediately; readiness
/// surfaces via `acacia_net_drain_events`.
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
    match with_net(|net| net.listen(addr).map_err(map_net_error)) {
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
            let Some(front) = q.front() else { break };
            let needed = front.2.len();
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
#[no_mangle]
pub extern "C" fn acacia_net_inbox_len(type_id: u64, out_len: *mut i32) -> u32 {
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

// ---------------------------------------------------------------------------
// Lifecycle event polling
// ---------------------------------------------------------------------------

/// Drain up to `capacity` `NetEvent`s into `out_events`. Writes the
/// number actually filled into `*out_count`. C# polls this once per
/// frame (typically at the start of `Update`).
///
/// The drain reads from `Res<Events<NetEvent>>` on the world. Because
/// the engine's event swap runs once per frame, events written in this
/// frame's `EarlyUpdate` are visible to this frame's `Update` reader —
/// matching the typed C# `NetEvent` listeners that the source generator
/// emits.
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
    let result = with_world_mut(|world| {
        let events = world
            .read_events::<NetEvent>()
            .map(|s| s.to_vec())
            .unwrap_or_default();
        events
    });
    match result {
        Some(events) => {
            let n = (events.len() as i32).min(capacity);
            for (i, ev) in events.iter().take(n as usize).enumerate() {
                let record = encode_event(ev);
                unsafe { *out_events.add(i) = record };
            }
            unsafe { *out_count = n };
            status_ok()
        }
        None => {
            set_last_error("world pointer not set on current thread");
            net_status::WorldUnavailable
        }
    }
}

fn encode_event(ev: &NetEvent) -> FfiNetEvent {
    let mut out = FfiNetEvent {
        kind: 0,
        has_conn: 0,
        disconnect_reason: 0,
        _pad0: 0,
        conn: 0,
        addr_v6: [0; 16],
        addr_port: 0,
        _pad1: [0; 6],
    };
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
                set_last_error(ctx);
            }
        }
        NetEvent::Error { conn, error } => {
            out.kind = FfiNetEventKind::Error as u8;
            if let Some(c) = conn {
                out.has_conn = 1;
                out.conn = c.0;
            }
            set_last_error(error);
        }
    }
    out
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
    let slice = unsafe { std::slice::from_raw_parts(addr_ptr, addr_len as usize) };
    let s = std::str::from_utf8(slice).map_err(|_| status_invalid("addr is not valid UTF-8"))?;
    s.parse::<SocketAddr>()
        .map_err(|e| status_invalid(&format!("addr parse: {e}")))
}

// ---------------------------------------------------------------------------
// Module-specific FFI entry points (RPC dispatch + authority/prediction stubs)
// ---------------------------------------------------------------------------
//
// `acacia_net_rpc_send` is fully wired for `Single` and `All` targets
// (W9 C-B1); `Owner` / `Others` still return `NotImplemented` because
// resolving them requires entity context the FFI does not carry today.
// The remaining authority / prediction surfaces are still stubs --
// they need generic Rust types and `Arc<dyn Fn>` closures that don't
// bridge cleanly through the C ABI.

/// Forward an RPC payload to one or more peers.
///
/// `target_kind` encodes the `RpcTarget` discriminant emitted by the C#
/// source generator:
/// - `0` (Single): send to `target_conn` only.
/// - `1` (All): broadcast to every connected peer.
/// - `2` (Owner): not resolvable from FFI today; the source generator
///   must pre-resolve `Owner` to a `ClientId` and pass `target_kind = 0`
///   (`Single`). Returns `NotImplemented` if invoked.
/// - `3` (Others): same as `Owner`; not resolvable from FFI today.
///   The C# generator must call with `target_kind = 1` and a managed-side
///   filter, or resolve to a `Single` per recipient.
///
/// Channel kind is always `ReliableOrdered` for RPCs (consistent with
/// the W6 spec: RPCs are reliable + ordered relative to other RPCs on
/// the same wire id). If the caller needs a different kind they should
/// use `acacia_net_send_bytes` directly.
///
/// W9 C-B1: prior to W9 this returned `NotImplemented` unconditionally.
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
        2 /* Owner */ | 3 /* Others */ => {
            // The FFI does not know which entity this RPC is associated
            // with; resolving the owner requires an Entity context the
            // source generator must pre-resolve. Document and surface
            // `NotImplemented` so the C# bridge reports a clean status.
            set_last_error(
                "acacia_net_rpc_send: Owner/Others target requires the source generator to \
                 pre-resolve to a Single ClientId; the FFI has no entity context",
            );
            net_status::NotImplemented
        }
        _ => status_invalid("invalid target_kind (expected 0=Single, 1=All, 2=Owner, 3=Others)"),
    }
}

/// **STUB.** Register a C# validator for a component type id.
///
/// Source generator wiring (W4c). Today this returns
/// `net_status::NotImplemented`. The validator path requires careful
/// reentrancy design: the Rust side calls the C# delegate with a
/// `&self`/`&prev` pair, which must not reenter the world. W4c will
/// resolve this together with the C# `INetworkValidator<T>` shim.
#[no_mangle]
pub extern "C" fn acacia_net_authority_register_validator(
    _component_type_id: u64,
    _validator_fn_ptr: *const std::ffi::c_void,
    _validator_ctx_ptr: *mut std::ffi::c_void,
) -> u32 {
    set_last_error("acacia_net_authority_register_validator: pending W4c");
    net_status::NotImplemented
}

/// **STUB.** Bind a prediction state type to a Rust `Predicted` impl.
///
/// Source generator wiring (W4c). The prediction module is heavily
/// generic over `S: Predicted` and the bridge between C# state structs
/// and Rust `PredictedState<S>` needs a per-S vtable that W4c will
/// generate.
#[no_mangle]
pub extern "C" fn acacia_net_prediction_register_state(
    _state_type_id: u64,
    _vtable_ptr: *const std::ffi::c_void,
) -> u32 {
    set_last_error("acacia_net_prediction_register_state: pending W4c");
    net_status::NotImplemented
}

/// **STUB.** Dump the full replication state of an entity to a caller
/// buffer.
///
/// Source generator wiring (W4c). Requires `ReplicationRegistry`
/// to expose a `dump_full(world, entity)` helper — see the should-fix
/// note in `prototypes/W4_5_INTEGRATION.md` §6.
#[no_mangle]
pub extern "C" fn acacia_net_replication_dump_full(
    _entity: u64,
    _out_buf: *mut u8,
    _out_buf_capacity: i32,
    _out_len: *mut i32,
) -> u32 {
    set_last_error("acacia_net_replication_dump_full: pending W4c");
    net_status::NotImplemented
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
// stashes it on the heap, sets the thread-local world pointer to its
// `World`, and returns an opaque handle. `acacia_net_standalone_tick`
// drives `App::update()`. `acacia_net_standalone_destroy` clears the
// thread-local pointer and drops the App.
//
// The standalone session is intended for harnesses; production games
// continue to drive the engine runtime which manages the world pointer
// via its existing path.

use acacia_app::App;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

/// Magic cookie stamped in the first field of [`StandaloneSession`] so
/// that `acacia_net_standalone_tick` / `_destroy` can reject
/// attacker-controlled `u64` handles before any further deref.
///
/// Picked to be a recognisable, unlikely-to-occur-at-random constant
/// (reads as "ACACIA NET" in leetspeak, followed by `5701`). The
/// value is part of the FFI's internal invariant only; C# callers
/// never see it.
const STANDALONE_SESSION_MAGIC: u64 = 0xACAC1A_AE7_5701;

/// Opaque handle to a standalone `App` + thread-local world-ptr lifetime.
/// The C# side only sees a `u64`.
///
/// `magic` is the first field so the cookie check can be performed via
/// a single aligned `u64` load. W10 M2: `acacia_net_standalone_tick`
/// and `acacia_net_standalone_destroy` verify this cookie before
/// touching any other field.
#[repr(C)]
struct StandaloneSession {
    /// Magic cookie. Must equal [`STANDALONE_SESSION_MAGIC`] on every
    /// observed access. Placed first so the FFI can validate the
    /// handle without depending on the rest of the struct layout.
    magic: u64,
    /// Boxed App so the World pointer we stash in TLS stays stable.
    app: Box<App>,
    /// Tracks whether `set_world_ptr` succeeded. Cleared on drop.
    world_ptr_installed: bool,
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
    addr_ptr: *const u8,
    addr_len: i32,
    out_handle: *mut u64,
) -> u32 {
    if out_handle.is_null() {
        return status_invalid("out_handle is null");
    }
    use crate::core::plugin::{NetPlugin, TransportChoice};

    let mut plugin = NetPlugin::new().same_thread();
    if mode == 1 {
        let addr = match parse_addr(addr_ptr, addr_len) {
            Ok(a) => a,
            Err(c) => return c,
        };
        plugin = plugin.transport(TransportChoice::QuicListen(addr));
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

    let boxed = Box::new(StandaloneSession {
        magic: STANDALONE_SESSION_MAGIC,
        app,
        world_ptr_installed: true,
    });
    let handle = Box::into_raw(boxed) as u64;
    unsafe {
        *out_handle = handle;
    }
    status_ok()
}

/// Drive one schedule tick on a standalone session. The session must have
/// been created with `acacia_net_standalone_create` on the same thread.
///
/// # Safety
///
/// `handle` must be a value returned by `acacia_net_standalone_create` that
/// has not yet been destroyed.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_standalone_tick(handle: u64) -> u32 {
    if handle == 0 {
        return status_invalid("handle is zero");
    }
    // W10 M2: verify the magic cookie at offset 0 BEFORE any further
    // deref. Reading only the first `u64` keeps the bad-handle case
    // from touching `Box<App>` or any other field.
    let magic_ptr = handle as *const u64;
    let observed = unsafe { std::ptr::read(magic_ptr) };
    if observed != STANDALONE_SESSION_MAGIC {
        return status_invalid("standalone: invalid session handle (magic cookie mismatch)");
    }
    let sess = unsafe { &mut *(handle as *mut StandaloneSession) };
    // The world pointer is already set; App::update will see Net via
    // the TLS path the rest of the FFI uses.
    sess.app.update();
    status_ok()
}

/// W8.5 fix A8 / W9 C-B2: read the local "client id" the runtime uses
/// to refer to this app's network identity.
///
/// Semantics:
/// - On a **server** (i.e. `Net::listen` has been called on this app),
///   the local app does not have a peer connection that refers back to
///   itself; this returns `0` (`ClientId::None` on the C# side). The C#
///   bridge treats `0` as "I am the server" and gates
///   `NetworkIdentity.IsOwner` accordingly.
/// - On a **client** with at least one outbound connection, this
///   returns the engine-side `ConnectionId` of the first such link.
///   That id is what the server uses when it sends
///   `ClientRpc(target: Owner)` to this client; the C# bridge compares
///   it against `NetworkIdentity.Owner.Raw`.
/// - On a client that has not yet established any connection, this
///   returns `0`. Callers expecting a real id should retry after
///   observing `NetEvent::Connected`.
///
/// Prior to W9 the implementation returned the first remote client's
/// id on a server (the server's connection list contains *remote*
/// peers), causing `IsOwner` to spuriously match the first connected
/// client. W9 C-B2 carries an explicit `is_server` flag on the `Net`
/// resource (set when `listen` succeeds) and short-circuits to `0` for
/// that case.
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
        // Client: the first known outbound connection is the upstream
        // server link. `0` means "not yet connected".
        let conns = net.connections();
        Ok(conns.first().map(|c| c.0).unwrap_or(0))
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
/// `handle` must be a value returned by `acacia_net_standalone_create`
/// that has not yet been destroyed.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_standalone_destroy(handle: u64) -> u32 {
    if handle == 0 {
        return status_ok();
    }
    // W10 M2: verify the magic cookie at offset 0 BEFORE the
    // `Box::from_raw` reconstruction. Without this an attacker-supplied
    // `u64` would let `Box`'s drop glue walk arbitrary memory.
    let magic_ptr = handle as *const u64;
    let observed = unsafe { std::ptr::read(magic_ptr) };
    if observed != STANDALONE_SESSION_MAGIC {
        return status_invalid("standalone: invalid session handle (magic cookie mismatch)");
    }
    let mut sess: Box<StandaloneSession> =
        unsafe { Box::from_raw(handle as *mut StandaloneSession) };
    // Stamp the cookie so a stale handle reused after free fails the
    // check rather than aliasing freshly allocated memory that happens
    // to carry the cookie.
    sess.magic = 0;
    if sess.world_ptr_installed {
        let _ = clear_world_ptr();
        sess.world_ptr_installed = false;
    }
    // `sess` is dropped here, deallocating the App + World.
    drop(sess);
    status_ok()
}
