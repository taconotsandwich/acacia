use std::net::SocketAddr;

use acacia_ffi_abi::{ArgError, Out};
use acacia_net::core::join_ticket::MAX_JOIN_TICKET_BYTES;
use acacia_net::core::transport::quic::MAX_CERTIFICATE_DER_BYTES;
use acacia_net::engine::{NetSessionEngine as _, connection_id_raw};
use acacia_net::{NetworkCredentials, QuicClientTrust, TransportConfig};

use super::super::FfiByteSlice;
use super::super::support::{
    bad_arg, map_net_error, reject_managed_play_service_start, status_invalid, status_ok, with_net,
};
use super::{
    bounded_bytes_from_ffi, certificate_chain_from_ffi, map_quic_config_error, server_name_from_ffi,
    socket_addr_from_ffi,
};

/// Connect with Mozilla WebPKI roots and an explicit TLS DNS name or IP.
///
/// # Safety
///
/// The address and server name follow `client_target` and the credentials
/// `credentials_from_ffi`: each must be readable for its declared length
/// during the call. None of them is retained.
#[cfg(feature = "quic")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_quic_connect_webpki_authenticated(
    addr_ptr: *const u8,
    addr_len: i32,
    server_name_ptr: *const u8,
    server_name_len: i32,
    credentials_ptr: *const u8,
    credentials_len: i32,
    out_conn: Out<'_, u64>,
) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if out_conn.is_null() {
                return bad_arg("out_conn", ArgError::Null { len: None });
            }
            // SAFETY: C# passes the address and server-name bytes readable during the
            // call.
            let (addr, server_name) =
                match unsafe { client_target(addr_ptr, addr_len, server_name_ptr, server_name_len) } {
                    Ok(target) => target,
                    Err(code) => return code,
                };
            let trust = match QuicClientTrust::webpki(server_name) {
                Ok(trust) => trust,
                Err(error) => return map_quic_config_error(error),
            };
            // SAFETY: C# passes the join-ticket bytes readable during the call.
            let credentials = match unsafe { credentials_from_ffi(credentials_ptr, credentials_len) } {
                Ok(credentials) => credentials,
                Err(code) => return code,
            };
            connect_with_quic_trust(addr, trust, credentials, out_conn)
        },
    )
}

/// Connect with caller-provided DER trust anchors and an explicit TLS name.
///
/// # Safety
///
/// The address and server name follow `client_target`, the roots
/// `certificate_chain_from_ffi` and the credentials
/// `credentials_from_ffi`: each must be readable for its declared length
/// during the call. None of them is retained.
#[cfg(feature = "quic")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_quic_connect_custom_roots_authenticated(
    addr_ptr: *const u8,
    addr_len: i32,
    server_name_ptr: *const u8,
    server_name_len: i32,
    roots: *const FfiByteSlice,
    root_count: i32,
    credentials_ptr: *const u8,
    credentials_len: i32,
    out_conn: Out<'_, u64>,
) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if out_conn.is_null() {
                return bad_arg("out_conn", ArgError::Null { len: None });
            }
            // SAFETY: C# passes the address and server-name bytes readable during the
            // call.
            let (addr, server_name) =
                match unsafe { client_target(addr_ptr, addr_len, server_name_ptr, server_name_len) } {
                    Ok(target) => target,
                    Err(code) => return code,
                };
            // SAFETY: C# passes the root records and their certificate bytes readable
            // during the call.
            let roots = match unsafe { certificate_chain_from_ffi(roots, root_count) } {
                Ok(roots) => roots,
                Err(code) => return code,
            };
            let trust = match QuicClientTrust::custom_roots(server_name, roots) {
                Ok(trust) => trust,
                Err(error) => return map_quic_config_error(error),
            };
            // SAFETY: C# passes the join-ticket bytes readable during the call.
            let credentials = match unsafe { credentials_from_ffi(credentials_ptr, credentials_len) } {
                Ok(credentials) => credentials,
                Err(code) => return code,
            };
            connect_with_quic_trust(addr, trust, credentials, out_conn)
        },
    )
}

/// Connect with an exact DER server-certificate pin and explicit TLS name.
/// Name, validity, and signature checks remain enabled.
///
/// # Safety
///
/// The address and server name follow `client_target`, the certificate
/// `bounded_bytes_from_ffi` and the credentials `credentials_from_ffi`:
/// each must be readable for its declared length during the call. None of
/// them is retained.
#[cfg(feature = "quic")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_quic_connect_pinned_certificate_authenticated(
    addr_ptr: *const u8,
    addr_len: i32,
    server_name_ptr: *const u8,
    server_name_len: i32,
    certificate_ptr: *const u8,
    certificate_len: i32,
    credentials_ptr: *const u8,
    credentials_len: i32,
    out_conn: Out<'_, u64>,
) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if out_conn.is_null() {
                return bad_arg("out_conn", ArgError::Null { len: None });
            }
            // SAFETY: C# passes the address and server-name bytes readable during the
            // call.
            let (addr, server_name) =
                match unsafe { client_target(addr_ptr, addr_len, server_name_ptr, server_name_len) } {
                    Ok(target) => target,
                    Err(code) => return code,
                };
            // SAFETY: C# passes the pinned certificate bytes readable during the call.
            let certificate = match unsafe {
                bounded_bytes_from_ffi(
                    certificate_ptr,
                    certificate_len,
                    MAX_CERTIFICATE_DER_BYTES,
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
            // SAFETY: C# passes the join-ticket bytes readable during the call.
            let credentials = match unsafe { credentials_from_ffi(credentials_ptr, credentials_len) } {
                Ok(credentials) => credentials,
                Err(code) => return code,
            };
            connect_with_quic_trust(addr, trust, credentials, out_conn)
        },
    )
}

/// Reads a client's server address and TLS server name.
///
/// # Safety
///
/// The address follows `socket_addr_from_ffi` and the server name
/// `server_name_from_ffi`.
#[cfg(feature = "quic")]
unsafe fn client_target(
    addr_ptr: *const u8,
    addr_len: i32,
    server_name_ptr: *const u8,
    server_name_len: i32,
) -> Result<(SocketAddr, String), u32> {
    // SAFETY: `addr_ptr`/`addr_len` are this function's address argument, which its
    // contract requires to meet `socket_addr_from_ffi`.
    let addr = unsafe { socket_addr_from_ffi(addr_ptr, addr_len) }?;
    // SAFETY: `server_name_ptr`/`server_name_len` are this function's server-name argument,
    // which its contract requires to meet `server_name_from_ffi`.
    let server_name = unsafe { server_name_from_ffi(server_name_ptr, server_name_len) }?;
    Ok((addr, server_name))
}

/// Reads join-ticket credentials.
///
/// # Safety
///
/// When `ptr` is non-null and `len` is within the join-ticket cap, `ptr` must
/// point to `len` initialized bytes readable during the call.
#[cfg(feature = "quic")]
unsafe fn credentials_from_ffi(ptr: *const u8, len: i32) -> Result<NetworkCredentials, u32> {
    // SAFETY: when `ptr` is non-null and `len` is in `1..=MAX_JOIN_TICKET_BYTES`, this
    // function's contract makes it point to `len` readable bytes, as `bounded_bytes_from_ffi`
    // asks.
    let ticket = unsafe { bounded_bytes_from_ffi(ptr, len, MAX_JOIN_TICKET_BYTES, "join_ticket") }?;
    NetworkCredentials::join_ticket(ticket).map_err(|error| status_invalid(&error.to_string()))
}

#[cfg(feature = "quic")]
fn connect_with_quic_trust(
    addr: SocketAddr,
    trust: QuicClientTrust,
    credentials: NetworkCredentials,
    out_conn: Out<'_, u64>,
) -> u32 {
    if let Some(code) = reject_managed_play_service_start() {
        return code;
    }
    match with_net(|net| {
        net.start_client_at(
            addr,
            Some(TransportConfig::quic_client_authenticated(trust, credentials)),
        )
        .map_err(map_net_error)
    }) {
        Ok(conn) => {
            out_conn.write(connection_id_raw(conn));
            status_ok()
        }
        Err(code) => code,
    }
}
