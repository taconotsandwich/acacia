use std::net::SocketAddr;
use std::sync::Arc;

use crate::{
    NetworkCredentials, QuicClientTrust, QuicLocalDevelopmentIdentity, QuicServerIdentity,
    TransportConfig,
};

use super::common::{
    map_net_error, reject_managed_play_service_start, status_invalid, status_ok, with_net,
};
use super::validator::{
    register_managed_validator_lease, remove_managed_validator_lease, ManagedValidatorLease,
};
use super::{FfiByteSlice, FfiJoinTicketValidator};

/// Start a QUIC server with a leaf-first DER certificate chain and DER
/// private key. The identity is copied into the restartable session factory.
///
/// # Safety
///
/// Address, certificate, and key pointers must remain readable for this call.
#[cfg(feature = "quic")]
#[no_mangle]
pub unsafe extern "C" fn acacia_net_quic_listen_authenticated_v1(
    addr_ptr: *const u8,
    addr_len: i32,
    certificates: *const FfiByteSlice,
    certificate_count: i32,
    private_key_ptr: *const u8,
    private_key_len: i32,
    validator: Option<FfiJoinTicketValidator>,
    validator_context: usize,
    out_validator_lease: *mut u64,
) -> u32 {
    unsafe {
        quic_start_authority_with_identity(FfiQuicAuthorityArgs {
            host: false,
            addr_ptr,
            addr_len,
            certificates,
            certificate_count,
            private_key_ptr,
            private_key_len,
            validator,
            validator_context,
            out_validator_lease,
        })
    }
}

/// Start a QUIC listen-host with a local gameplay participant and no
/// transport self-connection.
///
/// # Safety
///
/// Address, certificate, and key pointers must remain readable for this call.
#[cfg(feature = "quic")]
#[no_mangle]
pub unsafe extern "C" fn acacia_net_quic_host_authenticated_v1(
    addr_ptr: *const u8,
    addr_len: i32,
    certificates: *const FfiByteSlice,
    certificate_count: i32,
    private_key_ptr: *const u8,
    private_key_len: i32,
    validator: Option<FfiJoinTicketValidator>,
    validator_context: usize,
    out_validator_lease: *mut u64,
) -> u32 {
    unsafe {
        quic_start_authority_with_identity(FfiQuicAuthorityArgs {
            host: true,
            addr_ptr,
            addr_len,
            certificates,
            certificate_count,
            private_key_ptr,
            private_key_len,
            validator,
            validator_context,
            out_validator_lease,
        })
    }
}

#[cfg(feature = "quic")]
struct FfiQuicAuthorityArgs {
    host: bool,
    addr_ptr: *const u8,
    addr_len: i32,
    certificates: *const FfiByteSlice,
    certificate_count: i32,
    private_key_ptr: *const u8,
    private_key_len: i32,
    validator: Option<FfiJoinTicketValidator>,
    validator_context: usize,
    out_validator_lease: *mut u64,
}

#[cfg(feature = "quic")]
unsafe fn quic_start_authority_with_identity(args: FfiQuicAuthorityArgs) -> u32 {
    if args.out_validator_lease.is_null() {
        return status_invalid("out_validator_lease is null");
    }
    unsafe { *args.out_validator_lease = 0 };
    if let Some(code) = reject_managed_play_service_start() {
        return code;
    }
    let addr = match parse_addr(args.addr_ptr, args.addr_len) {
        Ok(addr) => addr,
        Err(code) => return code,
    };
    let certificates = match unsafe { copy_certificates(args.certificates, args.certificate_count) }
    {
        Ok(certificates) => certificates,
        Err(code) => return code,
    };
    let private_key = match unsafe {
        copy_bounded_bytes(
            args.private_key_ptr,
            args.private_key_len,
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
    let Some(validator) = args.validator else {
        return status_invalid("join-ticket validator callback is null");
    };
    if args.validator_context == 0 {
        return status_invalid("join-ticket validator context is null");
    }
    let lease = Arc::new(ManagedValidatorLease::new(
        validator,
        args.validator_context,
    ));
    let lease_id = register_managed_validator_lease(&lease);
    let authenticator: Arc<dyn crate::AuthHandler> = lease.clone();
    let result = with_net(|net| {
        let transport = TransportConfig::quic_server_authenticated(identity, authenticator);
        if args.host {
            net.start_host_with_and_wait(addr, transport, std::time::Duration::from_secs(1))
        } else {
            net.start_server_with_and_wait(addr, transport, std::time::Duration::from_secs(1))
        }
        .map_err(map_net_error)
    });
    match result {
        Ok(()) => {
            unsafe { *args.out_validator_lease = lease_id };
            status_ok()
        }
        Err(code) => {
            lease.revoke();
            let _ = remove_managed_validator_lease(lease_id);
            code
        }
    }
}

/// Connect with Mozilla WebPKI roots and an explicit TLS DNS name or IP.
///
/// # Safety
///
/// String pointers must be readable for their declared lengths and
/// `out_conn` must be writable.
#[cfg(feature = "quic")]
#[no_mangle]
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
    let credentials = match unsafe { copy_network_credentials(credentials_ptr, credentials_len) } {
        Ok(credentials) => credentials,
        Err(code) => return code,
    };
    connect_with_quic_trust(addr, trust, credentials, out_conn)
}

/// Connect with caller-provided DER trust anchors and an explicit TLS name.
///
/// # Safety
///
/// All input pointers must remain readable for this call and `out_conn` must
/// be writable.
#[cfg(feature = "quic")]
#[no_mangle]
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
    let credentials = match unsafe { copy_network_credentials(credentials_ptr, credentials_len) } {
        Ok(credentials) => credentials,
        Err(code) => return code,
    };
    connect_with_quic_trust(addr, trust, credentials, out_conn)
}

/// Connect with an exact DER server-certificate pin and explicit TLS name.
/// Name, validity, and signature checks remain enabled.
///
/// # Safety
///
/// Input pointers must remain readable for this call and `out_conn` must be
/// writable.
#[cfg(feature = "quic")]
#[no_mangle]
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
    let credentials = match unsafe { copy_network_credentials(credentials_ptr, credentials_len) } {
        Ok(credentials) => credentials,
        Err(code) => return code,
    };
    connect_with_quic_trust(addr, trust, credentials, out_conn)
}

#[cfg(feature = "quic")]
fn connect_with_quic_trust(
    addr: SocketAddr,
    trust: QuicClientTrust,
    credentials: NetworkCredentials,
    out_conn: *mut u64,
) -> u32 {
    if let Some(code) = reject_managed_play_service_start() {
        return code;
    }
    match with_net(|net| {
        net.connect_with(
            addr,
            TransportConfig::quic_client_authenticated(trust, credentials),
        )
        .map_err(map_net_error)
    }) {
        Ok(conn) => {
            unsafe { *out_conn = conn.0 };
            status_ok()
        }
        Err(code) => code,
    }
}

/// Generate matching local-development server credentials. Both outputs are
/// DER and can be persisted, passed to
/// `acacia_net_quic_listen_authenticated_v1`, and pinned by clients.
///
/// On insufficient capacity, required lengths are written and no bytes are
/// copied. Retrying generates a new matching certificate/key pair, so callers
/// should grow both buffers and discard any previous contents.
///
/// # Safety
///
/// All pointers must be valid for their declared capacities. Length outputs
/// must be writable.
#[cfg(feature = "quic")]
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

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

#[cfg(feature = "quic")]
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

#[cfg(feature = "quic")]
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

#[cfg(feature = "quic")]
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

#[cfg(feature = "quic")]
unsafe fn copy_network_credentials(ptr: *const u8, len: i32) -> Result<NetworkCredentials, u32> {
    let ticket = unsafe {
        copy_bounded_bytes(
            ptr,
            len,
            crate::core::join_ticket::MAX_JOIN_TICKET_BYTES,
            "join_ticket",
        )?
    };
    NetworkCredentials::join_ticket(ticket).map_err(|error| status_invalid(&error.to_string()))
}

#[cfg(feature = "quic")]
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

#[cfg(feature = "quic")]
fn map_quic_config_error(error: crate::QuicConfigError) -> u32 {
    status_invalid(&error.to_string())
}
