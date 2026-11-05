use std::net::SocketAddr;

use crate::{NetworkCredentials, QuicClientTrust, TransportConfig};

use super::super::common::{
    map_net_error, reject_managed_play_service_start, slice_arg, status_invalid, status_ok,
    str_arg, with_net, write_out,
};
use super::super::FfiByteSlice;
use super::{bounded_arg_len, map_quic_config_error, server_name_from_bytes, socket_addr_arg_len};

/// Connect with Mozilla WebPKI roots and an explicit TLS DNS name or IP.
///
/// # Safety
///
/// `addr_ptr` must be non-null and aligned for `u8`, even when `addr_len` is
/// zero; `addr_len` is a non-negative count of initialized address bytes.
/// `server_name_ptr` and `credentials_ptr` must each be non-null and aligned
/// for `u8`, and their corresponding lengths must be positive byte counts of
/// initialized data.
/// All three byte ranges must remain available for shared read access without
/// mutation until copied during this call; the input pointers are not retained.
///
/// `out_conn` must be non-null, aligned for `u64`, and exclusively writable for
/// one `u64` for this call. It is out-only: its prior contents are not read or
/// dropped, so the storage may be uninitialized. The pointer is not retained.
#[cfg(feature = "quic")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_quic_connect_webpki_authenticated_v1(
    addr_ptr: *const u8,
    addr_len: i32,
    server_name_ptr: *const u8,
    server_name_len: i32,
    credentials_ptr: *const u8,
    credentials_len: i32,
    out_conn: *mut u64,
) -> u32 {
    if out_conn.is_null() {
        return status_invalid("out_conn is null");
    }
    // SAFETY: The check above enforces a non-null `out_conn`; the input helpers
    // enforce a non-null address pointer, non-null positive-length server-name
    // and credentials pointers, and bounds on all signed byte lengths. The
    // managed caller guarantees `out_conn` is aligned and writable for one
    // `u64` without concurrent access for this call; it need not be initialized.
    // Each positive input range contains its declared number of initialized
    // bytes, is aligned for `u8`, and remains readable without mutation until
    // copied during this call.
    unsafe {
        let addr = socket_addr_from_ffi!(addr_ptr, addr_len);
        let server_name = match server_name_from_bytes(bounded_bytes_from_ffi!(
            server_name_ptr,
            server_name_len,
            crate::core::transport::quic::MAX_SERVER_NAME_BYTES,
            "server_name"
        )) {
            Ok(server_name) => server_name,
            Err(code) => return code,
        };
        let trust = match QuicClientTrust::webpki(server_name) {
            Ok(trust) => trust,
            Err(error) => return map_quic_config_error(error),
        };
        let credentials = match network_credentials_from_bytes(bounded_bytes_from_ffi!(
            credentials_ptr,
            credentials_len,
            crate::core::join_ticket::MAX_JOIN_TICKET_BYTES,
            "join_ticket"
        )) {
            Ok(credentials) => credentials,
            Err(code) => return code,
        };
        match connect_with_quic_trust(addr, trust, credentials) {
            Ok(conn) => {
                write_out(out_conn, conn);
                status_ok()
            }
            Err(code) => code,
        }
    }
}

/// Connect with caller-provided DER trust anchors and an explicit TLS name.
///
/// # Safety
///
/// `addr_ptr` must be non-null and aligned for `u8`, even when `addr_len` is
/// zero; `addr_len` is a non-negative count of initialized address bytes.
/// `server_name_ptr` and `credentials_ptr` must each be non-null and aligned
/// for `u8`, and their corresponding lengths must be positive byte counts of
/// initialized data.
/// `roots` must be non-null, aligned for [`FfiByteSlice`], and point to
/// `root_count` initialized slice records, where `root_count` is a positive
/// element count. Every root record must contain a non-null, `u8`-aligned
/// pointer to its positive `len` byte count of initialized certificate data.
/// All input records and byte ranges must remain available for shared read
/// access without mutation until copied during this call; they are not
/// retained.
///
/// `out_conn` must be non-null, aligned for `u64`, and exclusively writable for
/// one `u64` for this call. It is out-only: its prior contents are not read or
/// dropped, so the storage may be uninitialized. The pointer is not retained.
#[cfg(feature = "quic")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_quic_connect_custom_roots_authenticated_v1(
    addr_ptr: *const u8,
    addr_len: i32,
    server_name_ptr: *const u8,
    server_name_len: i32,
    roots: *const FfiByteSlice,
    root_count: i32,
    credentials_ptr: *const u8,
    credentials_len: i32,
    out_conn: *mut u64,
) -> u32 {
    if out_conn.is_null() {
        return status_invalid("out_conn is null");
    }
    // SAFETY: The check above enforces a non-null `out_conn`; the input helpers
    // enforce non-null pointers and bounds on all signed lengths. The managed
    // caller guarantees `out_conn` is aligned and writable for one `u64` without
    // concurrent access for this call; it need not be initialized. Address,
    // server-name, root, and credentials lengths are bytes, while `root_count`
    // counts initialized, aligned `FfiByteSlice` elements that remain readable
    // without mutation until copied. Every positive input byte range, including
    // each root range, likewise remains readable without mutation until copied
    // during this call.
    unsafe {
        let addr = socket_addr_from_ffi!(addr_ptr, addr_len);
        let server_name = match server_name_from_bytes(bounded_bytes_from_ffi!(
            server_name_ptr,
            server_name_len,
            crate::core::transport::quic::MAX_SERVER_NAME_BYTES,
            "server_name"
        )) {
            Ok(server_name) => server_name,
            Err(code) => return code,
        };
        let roots = certificate_chain_from_ffi!(roots, root_count);
        let trust = match QuicClientTrust::custom_roots(server_name, roots) {
            Ok(trust) => trust,
            Err(error) => return map_quic_config_error(error),
        };
        let credentials = match network_credentials_from_bytes(bounded_bytes_from_ffi!(
            credentials_ptr,
            credentials_len,
            crate::core::join_ticket::MAX_JOIN_TICKET_BYTES,
            "join_ticket"
        )) {
            Ok(credentials) => credentials,
            Err(code) => return code,
        };
        match connect_with_quic_trust(addr, trust, credentials) {
            Ok(conn) => {
                write_out(out_conn, conn);
                status_ok()
            }
            Err(code) => code,
        }
    }
}

/// Connect with an exact DER server-certificate pin and explicit TLS name.
/// Name, validity, and signature checks remain enabled.
///
/// # Safety
///
/// `addr_ptr` must be non-null and aligned for `u8`, even when `addr_len` is
/// zero; `addr_len` is a non-negative count of initialized address bytes.
/// `server_name_ptr`, `certificate_ptr`, and `credentials_ptr` must each be
/// non-null and aligned for `u8`, and their corresponding lengths must be
/// positive byte counts of initialized data. All four byte ranges must remain
/// available for shared read access without mutation until copied during this
/// call; the input pointers are not retained.
///
/// `out_conn` must be non-null, aligned for `u64`, and exclusively writable for
/// one `u64` for this call. It is out-only: its prior contents are not read or
/// dropped, so the storage may be uninitialized. The pointer is not retained.
#[cfg(feature = "quic")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_quic_connect_pinned_certificate_authenticated_v1(
    addr_ptr: *const u8,
    addr_len: i32,
    server_name_ptr: *const u8,
    server_name_len: i32,
    certificate_ptr: *const u8,
    certificate_len: i32,
    credentials_ptr: *const u8,
    credentials_len: i32,
    out_conn: *mut u64,
) -> u32 {
    if out_conn.is_null() {
        return status_invalid("out_conn is null");
    }
    // SAFETY: The check above enforces a non-null `out_conn`; the input helpers
    // enforce non-null pointers and bounds on all signed byte lengths. The
    // managed caller guarantees `out_conn` is aligned and writable for one
    // `u64` without concurrent access for this call; it need not be initialized.
    // Each positive address, server-name, certificate, and credentials range
    // contains its declared number of initialized bytes, is aligned for `u8`,
    // and remains readable without mutation until copied during this call.
    unsafe {
        let addr = socket_addr_from_ffi!(addr_ptr, addr_len);
        let server_name = match server_name_from_bytes(bounded_bytes_from_ffi!(
            server_name_ptr,
            server_name_len,
            crate::core::transport::quic::MAX_SERVER_NAME_BYTES,
            "server_name"
        )) {
            Ok(server_name) => server_name,
            Err(code) => return code,
        };
        let certificate = bounded_bytes_from_ffi!(
            certificate_ptr,
            certificate_len,
            crate::core::transport::quic::MAX_CERTIFICATE_DER_BYTES,
            "certificate"
        );
        let trust = match QuicClientTrust::pinned_certificate(server_name, certificate) {
            Ok(trust) => trust,
            Err(error) => return map_quic_config_error(error),
        };
        let credentials = match network_credentials_from_bytes(bounded_bytes_from_ffi!(
            credentials_ptr,
            credentials_len,
            crate::core::join_ticket::MAX_JOIN_TICKET_BYTES,
            "join_ticket"
        )) {
            Ok(credentials) => credentials,
            Err(code) => return code,
        };
        match connect_with_quic_trust(addr, trust, credentials) {
            Ok(conn) => {
                write_out(out_conn, conn);
                status_ok()
            }
            Err(code) => code,
        }
    }
}

#[cfg(feature = "quic")]
fn connect_with_quic_trust(
    addr: SocketAddr,
    trust: QuicClientTrust,
    credentials: NetworkCredentials,
) -> Result<u64, u32> {
    if let Some(code) = reject_managed_play_service_start() {
        return Err(code);
    }
    match with_net(|net| {
        net.connect_with(
            addr,
            TransportConfig::quic_client_authenticated(trust, credentials),
        )
        .map_err(map_net_error)
    }) {
        Ok(conn) => Ok(conn.0),
        Err(code) => Err(code),
    }
}

#[cfg(feature = "quic")]
fn network_credentials_from_bytes(ticket: Vec<u8>) -> Result<NetworkCredentials, u32> {
    NetworkCredentials::join_ticket(ticket).map_err(|error| status_invalid(&error.to_string()))
}
