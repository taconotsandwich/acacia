use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::ffi::world_ptr::claim_world_ptr;
use acacia_scripting_core::StatusCode;

use crate::core::error::NetError;
use crate::core::message::MessageTypeId;
use crate::core::net::{ConnectionId, NetworkSession};

#[cfg(any(feature = "quic", feature = "websocket"))]
use super::FfiJoinTicketValidator;
use super::{net_status, AUTHENTICATED_ABI_V1};

#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_authenticated_abi_v1() -> u32 {
    AUTHENTICATED_ABI_V1
}

/// Map a `NetError` to a `u32` status code and stash its `Display` text
/// in the thread-local error buffer.
pub(super) fn map_net_error(err: NetError) -> u32 {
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
pub(super) fn status_ok() -> u32 {
    StatusCode::Ok as u32
}

pub(super) fn status_invalid(msg: &str) -> u32 {
    set_last_error(msg);
    StatusCode::InvalidArgument as u32
}

/// Borrow a caller-owned FFI input array for the duration of one endpoint call.
/// A zero length produces an empty slice without inspecting `ptr`.
///
/// # Safety
///
/// For a non-zero `len`, the managed caller must provide a non-null, aligned
/// pointer to `len` initialized `T` values that remain readable for the
/// returned borrow.
pub(super) unsafe fn slice_arg<'a, T>(ptr: *const T, len: usize) -> &'a [T] {
    if len == 0 {
        &[]
    } else {
        // SAFETY: The caller upholds the managed FFI input-array contract above.
        unsafe { std::slice::from_raw_parts(ptr, len) }
    }
}

/// Borrow a caller-owned FFI output buffer for the duration of one endpoint
/// call. A zero length produces an empty slice without inspecting `ptr`.
///
/// # Safety
///
/// For a non-zero `len`, the managed caller must provide a non-null, aligned
/// pointer to `len` initialized `T` values that remain exclusively writable
/// for the returned borrow.
pub(super) unsafe fn slice_arg_mut<'a, T>(ptr: *mut T, len: usize) -> &'a mut [T] {
    if len == 0 {
        &mut []
    } else {
        // SAFETY: The caller upholds the managed FFI output-buffer contract above.
        unsafe { std::slice::from_raw_parts_mut(ptr, len) }
    }
}

/// Write one value to a caller-owned FFI output pointer without reading or
/// dropping the prior storage contents.
///
/// # Safety
///
/// The managed caller must provide a non-null, aligned pointer writable for one
/// `T`.
pub(super) unsafe fn write_out<T>(out: *mut T, value: T) {
    // SAFETY: The caller upholds the managed FFI scalar-output contract above.
    unsafe { out.write(value) }
}

/// Copy as many values as fit into a caller-owned FFI output buffer starting
/// at `offset`, and return the number written.
///
/// # Safety
///
/// When `capacity` is non-zero, the managed caller must provide a non-null,
/// aligned pointer writable for `capacity` `T` values. The written range must
/// not overlap `values`.
pub(super) unsafe fn write_out_slice<T: Copy>(
    out: *mut T,
    capacity: usize,
    offset: usize,
    values: &[T],
) -> usize {
    let written = capacity.saturating_sub(offset).min(values.len());
    if written != 0 {
        // SAFETY: The caller upholds the managed FFI buffer contract above;
        // clamping keeps the destination range within `capacity`.
        unsafe {
            std::ptr::copy_nonoverlapping(values.as_ptr(), out.add(offset), written);
        }
    }
    written
}

/// Read one initialized value from a caller-owned FFI in/out pointer.
///
/// # Safety
///
/// The managed caller must provide a non-null, aligned pointer readable for one
/// initialized `T`.
pub(super) unsafe fn read_inout<T: Copy>(ptr: *const T) -> T {
    // SAFETY: The caller upholds the managed FFI in/out contract above.
    unsafe { ptr.read() }
}

/// Decode a caller-owned FFI byte range as UTF-8 for one endpoint call.
///
/// # Safety
///
/// The managed caller must uphold the input-array contract of [`slice_arg`] for
/// `len` bytes.
pub(super) unsafe fn str_arg<'a>(
    ptr: *const u8,
    len: usize,
) -> Result<&'a str, std::str::Utf8Error> {
    // SAFETY: The caller upholds the managed FFI byte-input contract above.
    std::str::from_utf8(unsafe { slice_arg(ptr, len) })
}

/// Claim a standalone app's stable world address and transfer both owners into
/// one session whose field drop order keeps the claim alive through world
/// destruction.
pub(super) fn claim_standalone_session(
    mut app: Box<acacia_app::App>,
) -> Result<super::standalone::StandaloneSession, Box<acacia_app::App>> {
    // SAFETY: The boxed app keeps its world stable and exclusively owned until
    // the returned session clears the claim, destroys the world, and finally
    // drops the claim guard.
    let Some(world_claim) = (unsafe { claim_world_ptr(&mut app.world as *mut acacia_ecs::World) })
    else {
        return Err(app);
    };
    super::standalone::StandaloneSession::with_world_claim(app, world_claim)
}

#[cfg(any(feature = "quic", feature = "websocket"))]
/// Invoke the managed join-ticket validator while its lease holds the callback
/// and context alive.
///
/// # Safety
///
/// `callback` and `context` must name a live managed callback for this
/// invocation. `token` is exposed read-only only until the callback returns.
pub(super) unsafe fn call_join_ticket_validator(
    callback: FfiJoinTicketValidator,
    context: usize,
    token: &[u8],
) -> u8 {
    // SAFETY: The caller upholds the managed callback lease contract above.
    unsafe {
        callback(
            context,
            token.as_ptr(),
            i32::try_from(token.len()).unwrap_or(i32::MAX),
        )
    }
}

pub(super) fn reject_managed_play_service_start() -> Option<u32> {
    if acacia_scripting_core::dispatch::managed_play_service_starts_blocked() {
        set_last_error("network service starts are blocked during managed play administration");
        Some(net_status::Conflict)
    } else {
        None
    }
}

/// Internal: run a closure with an immutable borrow on `NetworkSession`. Returns
/// `net_status::NetMissing` if the resource is absent and
/// `net_status::WorldUnavailable` if the world pointer is not set.
pub(super) fn with_net<R>(f: impl FnOnce(&NetworkSession) -> Result<R, u32>) -> Result<R, u32> {
    match with_world(|world| {
        world
            .get_resource::<NetworkSession>()
            .map(|session| f(&session))
    }) {
        Some(Some(Ok(r))) => Ok(r),
        Some(Some(Err(code))) => Err(code),
        Some(None) => {
            set_last_error(
                "NetworkSession resource not installed on World (call NetPlugin::build first)",
            );
            Err(net_status::NetMissing)
        }
        None => {
            set_last_error("world pointer not set on current thread, or borrow contended");
            Err(net_status::WorldUnavailable)
        }
    }
}

pub(super) fn with_replication_bridge<R>(
    f: impl FnOnce(&crate::replication::ReplicationBridgeSession) -> Result<R, u32>,
) -> Result<R, u32> {
    match with_world(|world| {
        world
            .get_resource::<crate::replication::ReplicationBridgeSession>()
            .map(|session| f(&session))
    }) {
        Some(Some(Ok(result))) => Ok(result),
        Some(Some(Err(code))) => Err(code),
        Some(None) => {
            set_last_error("replication bridge resource is not installed on World");
            Err(net_status::NetMissing)
        }
        None => {
            set_last_error("world pointer not set on current thread, or borrow contended");
            Err(net_status::WorldUnavailable)
        }
    }
}

pub(super) fn map_replication_bridge_error(
    error: crate::replication::ReplicationBridgeError,
) -> u32 {
    use crate::replication::ReplicationBridgeError;

    let code = match error {
        ReplicationBridgeError::Offline | ReplicationBridgeError::UnknownPeer => {
            net_status::NotConnected
        }
        ReplicationBridgeError::PeerCapacity
        | ReplicationBridgeError::QueueCapacity
        | ReplicationBridgeError::ByteCapacity
        | ReplicationBridgeError::PeerQueueCapacity
        | ReplicationBridgeError::PeerByteCapacity
        | ReplicationBridgeError::DisconnectCapacity
        | ReplicationBridgeError::LeaseActive
        | ReplicationBridgeError::DisconnectLeaseActive => net_status::Backpressure,
        ReplicationBridgeError::PayloadTooLarge => net_status::FrameTooLarge,
        ReplicationBridgeError::InvalidClientIdentity
        | ReplicationBridgeError::StaleGeneration
        | ReplicationBridgeError::DisconnectPending
        | ReplicationBridgeError::LeaseMismatch
        | ReplicationBridgeError::DisconnectLeaseMismatch
        | ReplicationBridgeError::LeaseExhausted => net_status::Conflict,
        ReplicationBridgeError::BufferTooSmall => StatusCode::InvalidArgument as u32,
    };
    set_last_error(&error.to_string());
    code
}

pub(super) fn push_replication_bridge_inbound(
    bridge: &crate::replication::ReplicationBridgeSession,
    peer: ConnectionId,
    payload: &[u8],
) -> Result<(), u32> {
    use crate::replication::ReplicationBridgeError;

    match bridge.push_inbound(peer, payload) {
        Ok(()) => Ok(()),
        Err(
            ReplicationBridgeError::PeerQueueCapacity | ReplicationBridgeError::PeerByteCapacity,
        ) => match bridge.request_disconnect(peer) {
            Ok(_) | Err(ReplicationBridgeError::UnknownPeer) => Ok(()),
            Err(error) => Err(map_replication_bridge_error(error)),
        },
        Err(error) => Err(map_replication_bridge_error(error)),
    }
}

// ---------------------------------------------------------------------------
// Lifecycle (none): no `acacia_net_init`/`drop` here.
// ---------------------------------------------------------------------------
//
// The engine's existing convention is "the App / World owns the lifecycle".
// `NetworkSession` is added to the world by `NetPlugin::build`. C# never directly
// owns a `NetworkSession*` handle; it just accesses `NetworkSession` through the world-pointer
// machinery (`acacia_scripting_core::ffi::world_ptr`). All FFI calls
// below resolve `NetworkSession` via `with_net` / `with_net_mut`.
//
// Threading model: every call below is `Send + Sync`-safe inside the
// world-borrow window. The world-pointer guard already serialises
// reentrant FFI on the current thread; `NetworkSession` itself uses internal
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
/// `path_ptr` must be non-null and aligned for `u8`, even when `path_len` is
/// zero. `path_len` must be in `0..=4096` and counts initialized bytes, which
/// must contain valid UTF-8 and remain available for shared read access without
/// mutation for this call. The input is not retained.
///
/// `out_id` must be non-null, aligned for `u64`, and exclusively writable for
/// one `u64` for this call. It is an out-only pointer: its prior contents are
/// not read or dropped, so the storage may be uninitialized. It is not retained.
#[unsafe(no_mangle)]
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
    // SAFETY: The checks above enforce non-null pointers and bound `path_len` to
    // 0..=4096 bytes. The managed caller guarantees that `path_ptr` is aligned
    // for `u8` and addresses `path_len` initialized bytes that remain readable
    // without mutation for this call, and that `out_id` is aligned and writable
    // for one `u64` without concurrent access for the call. `out_id` need not be
    // initialized because `write_out` does not read or drop its prior contents.
    unsafe {
        let s = match str_arg(path_ptr, path_len as usize) {
            Ok(s) => s,
            Err(_) => return status_invalid("path is not valid UTF-8"),
        };
        // The `MessageTypeId` Rust API takes (module_path, type_name); for
        // C# callers the whole path is one string. Pass the full path as
        // the type_name and an empty module_path. The hash function
        // ultimately operates over "{module_path}::{type_name}", so C#
        // can either choose to pass the whole thing as type_name with
        // empty module_path, or split at the last `::`. The C# generator
        // should pass the full path as one string with `path_ptr` containing
        // exactly what Rust's `module_path!() + "::" + type_name` would produce.
        let id = MessageTypeId(xxhash_rust::xxh3::xxh3_64(s.as_bytes()));
        write_out(out_id, id.raw());
        status_ok()
    }
}
