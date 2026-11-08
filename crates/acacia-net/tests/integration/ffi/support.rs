use std::mem::MaybeUninit;

use super::*;

fn ffi_len(len: usize) -> i32 {
    i32::try_from(len).expect("FFI test buffer length exceeds i32")
}

fn input_ptr(bytes: &[u8]) -> *const u8 {
    if bytes.is_empty() {
        std::ptr::null()
    } else {
        bytes.as_ptr()
    }
}

fn output_ptr(bytes: &mut [u8]) -> *mut u8 {
    if bytes.is_empty() {
        std::ptr::null_mut()
    } else {
        bytes.as_mut_ptr()
    }
}

/// Accepts any non-empty join ticket without reading it.
///
/// # Safety
///
/// Matches `FfiJoinTicketValidator`; neither the context nor the ticket bytes
/// are read.
#[cfg(feature = "quic")]
pub(super) unsafe extern "C" fn accept_bounded_join_ticket(
    _context: usize,
    ticket_ptr: *const u8,
    ticket_len: i32,
) -> u8 {
    u8::from(!ticket_ptr.is_null() && ticket_len > 0)
}

pub(super) fn call_message_type_id_from_path(path: &[u8], out: &mut u64) -> u32 {
    let mut id = MaybeUninit::new(*out);
    // SAFETY: `path` is readable for exactly the checked length for the duration of this
    // synchronous call.
    let status = unsafe {
        ffi::acacia_net_message_type_id_from_path(
            input_ptr(path),
            ffi_len(path.len()),
            Some(&mut id),
        )
    };
    // SAFETY: `id` starts initialized from `*out` and the export only
    // overwrites it.
    *out = unsafe { id.assume_init() };
    status
}

pub(super) fn call_message_type_id_from_path_over_cap(path: &[u8], out: &mut u64) -> u32 {
    const OVER_CAP_LEN: i32 = 1_000_000;
    let mut id = MaybeUninit::new(*out);
    // SAFETY: the deliberately oversized length is rejected before the entry point reads
    // `path`.
    let status = unsafe {
        ffi::acacia_net_message_type_id_from_path(input_ptr(path), OVER_CAP_LEN, Some(&mut id))
    };
    // SAFETY: `id` starts initialized from `*out` and the export only
    // overwrites it.
    *out = unsafe { id.assume_init() };
    status
}

pub(super) fn call_broadcast_oversized_without_payload(
    type_id: u64,
    channel: u8,
    payload_len: usize,
) -> u32 {
    assert!(payload_len > acacia_net::MAX_APPLICATION_PAYLOAD_BYTES);
    // SAFETY: an above-ceiling length is rejected before the entry point examines the null
    // payload pointer; the checked length is representable by the FFI.
    unsafe {
        ffi::acacia_net_broadcast_bytes(type_id, channel, std::ptr::null(), ffi_len(payload_len))
    }
}

pub(super) fn call_connections(connections: &mut [u64], count: &mut i32) -> u32 {
    let mut written = MaybeUninit::new(*count);
    // SAFETY: `connections` is writable for exactly the checked capacity and outlives this
    // synchronous call.
    let status = unsafe {
        ffi::acacia_net_connections(
            connections.as_mut_ptr(),
            ffi_len(connections.len()),
            Some(&mut written),
        )
    };
    // SAFETY: `written` starts initialized from `*count` and the export only
    // overwrites it.
    *count = unsafe { written.assume_init() };
    status
}

pub(super) fn call_send_bytes(connection: u64, type_id: u64, channel: u8, payload: &[u8]) -> u32 {
    // SAFETY: `payload` is readable for exactly the checked length and outlives the
    // synchronous send call.
    unsafe {
        ffi::acacia_net_send_bytes(
            connection,
            type_id,
            channel,
            input_ptr(payload),
            ffi_len(payload.len()),
        )
    }
}

pub(super) fn call_inbox_len(type_id: u64, out: &mut i32) -> u32 {
    let mut len = MaybeUninit::new(*out);
    let status = ffi::acacia_net_inbox_len(type_id, Some(&mut len));
    // SAFETY: `len` starts initialized from `*out` and the export only
    // overwrites it.
    *out = unsafe { len.assume_init() };
    status
}

pub(super) fn call_inbox_next_payload_len(type_id: u64, out: &mut i32) -> u32 {
    let mut len = MaybeUninit::new(*out);
    let status = ffi::acacia_net_inbox_next_payload_len(type_id, Some(&mut len));
    // SAFETY: `len` starts initialized from `*out` and the export only
    // overwrites it.
    *out = unsafe { len.assume_init() };
    status
}

pub(super) fn call_inbox_drain(
    type_id: u64,
    records: &mut [FfiRawIncoming],
    payload: &mut [u8],
    count: &mut i32,
    payload_used: &mut i32,
) -> u32 {
    let mut drained = MaybeUninit::new(*count);
    let mut used = MaybeUninit::new(*payload_used);
    // SAFETY: both mutable buffers are disjoint, writable for their checked capacities,
    // and live through the call.
    let status = unsafe {
        ffi::acacia_net_inbox_drain(
            type_id,
            records.as_mut_ptr(),
            ffi_len(records.len()),
            output_ptr(payload),
            ffi_len(payload.len()),
            Some(&mut drained),
            Some(&mut used),
        )
    };
    // SAFETY: `drained` starts initialized from `*count` and the export only
    // overwrites it.
    *count = unsafe { drained.assume_init() };
    // SAFETY: `used` starts initialized from `*payload_used` and the export only
    // overwrites it.
    *payload_used = unsafe { used.assume_init() };
    status
}

pub(super) fn call_drain_events(events: &mut [FfiNetEvent], count: &mut i32) -> u32 {
    let events_ptr = if events.is_empty() {
        std::ptr::null_mut()
    } else {
        events.as_mut_ptr()
    };
    let mut drained = MaybeUninit::new(*count);
    // SAFETY: `events_ptr` is null exactly for zero capacity or points to the checked number
    // of writable records.
    let status = unsafe {
        ffi::acacia_net_drain_events(events_ptr, ffi_len(events.len()), Some(&mut drained))
    };
    // SAFETY: `drained` starts initialized from `*count` and the export only
    // overwrites it.
    *count = unsafe { drained.assume_init() };
    status
}

pub(super) fn call_session_status(status: &mut FfiSessionStatus) -> u32 {
    let mut snapshot = MaybeUninit::new(*status);
    let code = ffi::acacia_net_session_status(Some(&mut snapshot));
    // SAFETY: `snapshot` starts initialized from `*status` and the export only
    // overwrites it.
    *status = unsafe { snapshot.assume_init() };
    code
}

pub(super) fn call_rpc_send(type_id: u64, target_kind: u8, target: u64, payload: &[u8]) -> u32 {
    // SAFETY: `payload` is either represented canonically as null plus zero or is readable
    // for exactly the checked length for the duration of the synchronous call.
    unsafe {
        ffi::acacia_net_rpc_send(
            type_id,
            target_kind,
            target,
            input_ptr(payload),
            ffi_len(payload.len()),
        )
    }
}

pub(super) fn call_local_client_id(id: &mut u64) -> u32 {
    let mut client = MaybeUninit::new(*id);
    let status = ffi::acacia_net_local_client_id(Some(&mut client));
    // SAFETY: `client` starts initialized from `*id` and the export only
    // overwrites it.
    *id = unsafe { client.assume_init() };
    status
}

pub(super) fn call_standalone_create(handle: &mut u64) -> u32 {
    let mut created = MaybeUninit::new(*handle);
    let status = ffi::acacia_net_standalone_create(Some(&mut created));
    // SAFETY: `created` starts initialized from `*handle` and the export only
    // overwrites it.
    *handle = unsafe { created.assume_init() };
    status
}

pub(super) fn call_standalone_tick(handle: u64) -> u32 {
    ffi::acacia_net_standalone_tick(handle)
}

pub(super) fn call_standalone_destroy(handle: &mut u64) -> u32 {
    ffi::acacia_net_standalone_destroy(Some(handle))
}

pub(super) fn call_ecs_ir_outbound_next_len(out: &mut i32) -> u32 {
    let mut len = MaybeUninit::new(*out);
    let status = ffi::acacia_net_ecs_ir_outbound_next_len(Some(&mut len));
    // SAFETY: `len` starts initialized from `*out` and the export only
    // overwrites it.
    *out = unsafe { len.assume_init() };
    status
}

pub(super) fn call_ecs_ir_outbound_lease(
    lease: &mut FfiReplicationBridgeLease,
    payload: &mut [u8],
) -> u32 {
    let mut leased = MaybeUninit::new(*lease);
    // SAFETY: `payload` is writable for exactly its checked capacity and remains live through
    // the call.
    let status = unsafe {
        ffi::acacia_net_ecs_ir_outbound_lease(
            Some(&mut leased),
            output_ptr(payload),
            ffi_len(payload.len()),
        )
    };
    // SAFETY: `leased` starts initialized from `*lease` and the export only
    // overwrites it.
    *lease = unsafe { leased.assume_init() };
    status
}

pub(super) fn call_ecs_ir_push_inbound(peer: u64, payload: &[u8]) -> u32 {
    // SAFETY: `payload` is either represented canonically as null plus zero or is readable
    // for exactly the checked length through the synchronous call.
    unsafe { ffi::acacia_net_ecs_ir_push_inbound(peer, input_ptr(payload), ffi_len(payload.len())) }
}

pub(super) fn call_ecs_ir_disconnect_lease(lease: &mut FfiReplicationBridgeDisconnectLease) -> u32 {
    let mut leased = MaybeUninit::new(*lease);
    let status = ffi::acacia_net_ecs_ir_disconnect_lease(Some(&mut leased));
    // SAFETY: `leased` starts initialized from `*lease` and the export only
    // overwrites it.
    *lease = unsafe { leased.assume_init() };
    status
}

#[cfg(feature = "quic")]
pub(super) fn call_quic_host_authenticated(
    address: &[u8],
    certificate: &[u8],
    private_key: &[u8],
    validator: Option<ffi::FfiJoinTicketValidator>,
    validator_context: usize,
    validator_lease: &mut u64,
) -> u32 {
    let certificate = FfiByteSlice {
        ptr: input_ptr(certificate),
        len: ffi_len(certificate.len()),
    };
    let mut lease = MaybeUninit::new(*validator_lease);
    // SAFETY: all input pointers and the certificate descriptor match live slices for their
    // checked lengths through the synchronous call.
    let status = unsafe {
        ffi::acacia_net_quic_host_authenticated_v1(
            input_ptr(address),
            ffi_len(address.len()),
            &certificate,
            1,
            input_ptr(private_key),
            ffi_len(private_key.len()),
            validator,
            validator_context,
            Some(&mut lease),
        )
    };
    // SAFETY: `lease` starts initialized from `*validator_lease` and the export only
    // overwrites it.
    *validator_lease = unsafe { lease.assume_init() };
    status
}

#[cfg(feature = "quic")]
pub(super) fn call_quic_connect_pinned_certificate_authenticated(
    address: &[u8],
    server_name: &[u8],
    certificate: &[u8],
    credentials: Option<&[u8]>,
    connection: &mut u64,
) -> u32 {
    let credentials = credentials.unwrap_or_default();
    let mut conn = MaybeUninit::new(*connection);
    // SAFETY: all byte pointers are null only when paired with zero or point to their live
    // slices for exactly the checked lengths through the call.
    let status = unsafe {
        ffi::acacia_net_quic_connect_pinned_certificate_authenticated_v1(
            input_ptr(address),
            ffi_len(address.len()),
            input_ptr(server_name),
            ffi_len(server_name.len()),
            input_ptr(certificate),
            ffi_len(certificate.len()),
            input_ptr(credentials),
            ffi_len(credentials.len()),
            Some(&mut conn),
        )
    };
    // SAFETY: `conn` starts initialized from `*connection` and the export only
    // overwrites it.
    *connection = unsafe { conn.assume_init() };
    status
}

#[cfg(feature = "quic")]
pub(super) fn call_quic_listen_with_overlong_address(
    address: &[u8],
    validator_lease: &mut u64,
) -> u32 {
    const OVER_CAP_LEN: i32 = 1_000_000;
    let mut lease = MaybeUninit::new(*validator_lease);
    // SAFETY: the deliberately oversized address length is rejected before the entry point
    // reads `address`; absent credentials are null-plus-zero.
    let status = unsafe {
        ffi::acacia_net_quic_listen_authenticated_v1(
            input_ptr(address),
            OVER_CAP_LEN,
            std::ptr::null(),
            0,
            std::ptr::null(),
            0,
            None,
            0,
            Some(&mut lease),
        )
    };
    // SAFETY: `lease` starts initialized from `*validator_lease` and the export only
    // overwrites it.
    *validator_lease = unsafe { lease.assume_init() };
    status
}

#[cfg(feature = "quic")]
pub(super) fn call_generate_local_development_identity(
    server_name: &[u8],
    certificate: &mut [u8],
    certificate_len: &mut i32,
    private_key: &mut [u8],
    private_key_len: &mut i32,
) -> u32 {
    let mut certificate_written = MaybeUninit::new(*certificate_len);
    let mut private_key_written = MaybeUninit::new(*private_key_len);
    // SAFETY: the input slice is readable and both output slices are disjoint and writable
    // for their checked capacities through the call.
    let status = unsafe {
        ffi::acacia_net_quic_generate_local_development_identity(
            input_ptr(server_name),
            ffi_len(server_name.len()),
            output_ptr(certificate),
            ffi_len(certificate.len()),
            Some(&mut certificate_written),
            output_ptr(private_key),
            ffi_len(private_key.len()),
            Some(&mut private_key_written),
        )
    };
    // SAFETY: `certificate_written` starts initialized from `*certificate_len` and the export only
    // overwrites it.
    *certificate_len = unsafe { certificate_written.assume_init() };
    // SAFETY: `private_key_written` starts initialized from `*private_key_len` and the export only
    // overwrites it.
    *private_key_len = unsafe { private_key_written.assume_init() };
    status
}

pub(super) fn addr(port: u16) -> SocketAddr {
    format!("127.0.0.1:{port}").parse().unwrap()
}

/// Single-app helper: build an `App` and install `NetPlugin` with a
/// loopback transport. Callers bind `app.world` with `enter_world` around
/// each FFI window, so frames between windows run unbound.
pub(super) fn boot_app(port: u16, fabric: &LoopbackFabric) -> App {
    let mut app = App::new();
    let plugin = NetPlugin::new()
        .transport(TransportChoice::Loopback {
            fabric: fabric.clone(),
            local: addr(port),
        })
        .same_thread();
    app.add_plugin(plugin);
    app.run_once();
    app
}

pub(super) fn read_error() -> String {
    let mut buf = vec![0u8; 512];
    // SAFETY: `buf` is writable for exactly the checked capacity and outlives the call.
    let len = unsafe { acacia_get_last_error(buf.as_mut_ptr(), ffi_len(buf.len())) };
    if len <= 1 {
        return String::new();
    }
    std::str::from_utf8(&buf[..len as usize - 1])
        .unwrap()
        .to_owned()
}

pub(super) fn event_detail(event: &FfiNetEvent) -> &str {
    std::str::from_utf8(&event.detail[..event.detail_len as usize])
        .expect("FFI event detail must be valid UTF-8")
}
