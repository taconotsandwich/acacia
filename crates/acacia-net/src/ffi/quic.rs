use std::net::SocketAddr;
use std::sync::Arc;

use crate::{
    NetworkCredentials, QuicClientTrust, QuicLocalDevelopmentIdentity, QuicServerIdentity,
    TransportConfig,
};

use super::common::{
    map_net_error, reject_managed_play_service_start, slice_arg, status_invalid, status_ok,
    str_arg, with_net, write_out, write_out_slice,
};
use super::validator::{
    register_managed_validator_lease, remove_managed_validator_lease, ManagedValidatorLease,
};
use super::{FfiByteSlice, FfiJoinTicketValidator};

macro_rules! socket_addr_from_ffi {
    ($ptr:expr, $len:expr) => {{
        let len = match socket_addr_arg_len($ptr, $len) {
            Ok(len) => len,
            Err(code) => return code,
        };
        let addr = match str_arg($ptr, len) {
            Ok(addr) => addr,
            Err(_) => return status_invalid("addr is not valid UTF-8"),
        };
        match addr.parse::<SocketAddr>() {
            Ok(addr) => addr,
            Err(error) => return status_invalid(&format!("addr parse: {error}")),
        }
    }};
}

macro_rules! bounded_bytes_from_ffi {
    ($ptr:expr, $len:expr, $max_len:expr, $label:expr) => {{
        let len = match bounded_arg_len($ptr, $len, $max_len, $label) {
            Ok(len) => len,
            Err(code) => return code,
        };
        slice_arg($ptr, len).to_vec()
    }};
}

macro_rules! certificate_chain_from_ffi {
    ($certificates:expr, $certificate_count:expr) => {{
        if $certificates.is_null() || $certificate_count <= 0 {
            return status_invalid("certificate chain pointer/count is invalid");
        }
        let certificate_count = $certificate_count as usize;
        if certificate_count > crate::core::transport::quic::MAX_CERTIFICATE_CHAIN_LENGTH {
            return status_invalid("certificate chain exceeds 16-entry cap");
        }
        let slices = slice_arg($certificates, certificate_count);
        let mut copied = Vec::with_capacity(certificate_count);
        for (index, certificate) in slices.iter().enumerate() {
            copied.push(bounded_bytes_from_ffi!(
                certificate.ptr,
                certificate.len,
                crate::core::transport::quic::MAX_CERTIFICATE_DER_BYTES,
                &format!("certificate[{index}]")
            ));
        }
        copied
    }};
}

macro_rules! start_quic_authority_from_ffi {
    (
        $host:expr,
        $addr_ptr:expr,
        $addr_len:expr,
        $certificates:expr,
        $certificate_count:expr,
        $private_key_ptr:expr,
        $private_key_len:expr,
        $validator:expr,
        $validator_context:expr,
        $out_validator_lease:expr
    ) => {{
        if $out_validator_lease.is_null() {
            return status_invalid("out_validator_lease is null");
        }
        write_out($out_validator_lease, 0);
        if let Some(code) = reject_managed_play_service_start() {
            return code;
        }
        let addr = socket_addr_from_ffi!($addr_ptr, $addr_len);
        let certificates = certificate_chain_from_ffi!($certificates, $certificate_count);
        let private_key = bounded_bytes_from_ffi!(
            $private_key_ptr,
            $private_key_len,
            crate::core::transport::quic::MAX_PRIVATE_KEY_DER_BYTES,
            "private_key"
        );
        let identity = match QuicServerIdentity::from_der(certificates, private_key) {
            Ok(identity) => identity,
            Err(error) => return map_quic_config_error(error),
        };
        let Some(validator) = $validator else {
            return status_invalid("join-ticket validator callback is null");
        };
        if $validator_context == 0 {
            return status_invalid("join-ticket validator context is null");
        }
        let lease = Arc::new(ManagedValidatorLease::new(validator, $validator_context));
        let lease_id = register_managed_validator_lease(&lease);
        let authenticator: Arc<dyn crate::AuthHandler> = lease.clone();
        let result = with_net(|net| {
            let transport = TransportConfig::quic_server_authenticated(identity, authenticator);
            if $host {
                net.start_host_with_and_wait(addr, transport, std::time::Duration::from_secs(1))
            } else {
                net.start_server_with_and_wait(addr, transport, std::time::Duration::from_secs(1))
            }
            .map_err(map_net_error)
        });
        match result {
            Ok(()) => {
                write_out($out_validator_lease, lease_id);
                status_ok()
            }
            Err(code) => {
                lease.revoke();
                let _ = remove_managed_validator_lease(lease_id);
                code
            }
        }
    }};
}

/// Start a QUIC server with a leaf-first DER certificate chain and DER
/// private key. The identity is copied into the restartable session factory.
///
/// # Safety
///
/// `addr_ptr` must be non-null and aligned for `u8`, even when `addr_len` is
/// zero; `addr_len` is a non-negative count of initialized address bytes.
/// `certificates` must be non-null, aligned for [`FfiByteSlice`], and point to
/// `certificate_count`
/// initialized slice records, where `certificate_count` is a positive element
/// count. Every certificate record must contain a non-null, `u8`-aligned
/// pointer to its positive `len` byte count of initialized certificate data.
/// `private_key_ptr` must be non-null and aligned for `u8`, and
/// `private_key_len` must be a positive byte count of initialized key data.
/// These input records and byte ranges must remain available for shared read
/// access without mutation until copied during this call; they are not
/// retained.
///
/// `out_validator_lease` must be non-null, aligned for `u64`, and exclusively
/// writable for one `u64` for this call. It is out-only and may be
/// uninitialized; the pointer is not retained.
///
/// `validator` must be a non-null callable function and `validator_context`
/// must be non-zero and designate its live context. Both are retained and must
/// remain live for every native invocation until the returned validator lease
/// is revoked after network stop.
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
    // SAFETY: The macro checks that `out_validator_lease`, the address pointer,
    // the certificate-array pointer, every certificate byte pointer, and the
    // private-key pointer are non-null, and bounds their signed lengths. The
    // managed caller guarantees the output is aligned and writable for one
    // `u64` without concurrent access for this call; it need not be initialized.
    // `addr_len`, every `FfiByteSlice::len`, and `private_key_len` are byte
    // lengths, while `certificate_count` counts initialized, aligned
    // `FfiByteSlice` elements that remain readable without mutation until
    // copied. Every positive input byte range must likewise remain readable
    // without mutation until copied during this call. The callback and its
    // non-zero context must remain live for every native invocation until the
    // returned validator lease is revoked after network stop.
    unsafe {
        start_quic_authority_from_ffi!(
            false,
            addr_ptr,
            addr_len,
            certificates,
            certificate_count,
            private_key_ptr,
            private_key_len,
            validator,
            validator_context,
            out_validator_lease
        )
    }
}

/// Start a QUIC listen-host with a local gameplay participant and no
/// transport self-connection.
///
/// # Safety
///
/// `addr_ptr` must be non-null and aligned for `u8`, even when `addr_len` is
/// zero; `addr_len` is a non-negative count of initialized address bytes.
/// `certificates` must be non-null, aligned for [`FfiByteSlice`], and point to
/// `certificate_count`
/// initialized slice records, where `certificate_count` is a positive element
/// count. Every certificate record must contain a non-null, `u8`-aligned
/// pointer to its positive `len` byte count of initialized certificate data.
/// `private_key_ptr` must be non-null and aligned for `u8`, and
/// `private_key_len` must be a positive byte count of initialized key data.
/// These input records and byte ranges must remain available for shared read
/// access without mutation until copied during this call; they are not
/// retained.
///
/// `out_validator_lease` must be non-null, aligned for `u64`, and exclusively
/// writable for one `u64` for this call. It is out-only and may be
/// uninitialized; the pointer is not retained.
///
/// `validator` must be a non-null callable function and `validator_context`
/// must be non-zero and designate its live context. Both are retained and must
/// remain live for every native invocation until the returned validator lease
/// is revoked after network stop.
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
    // SAFETY: The macro checks that `out_validator_lease`, the address pointer,
    // the certificate-array pointer, every certificate byte pointer, and the
    // private-key pointer are non-null, and bounds their signed lengths. The
    // managed caller guarantees the output is aligned and writable for one
    // `u64` without concurrent access for this call; it need not be initialized.
    // `addr_len`, every `FfiByteSlice::len`, and `private_key_len` are byte
    // lengths, while `certificate_count` counts initialized, aligned
    // `FfiByteSlice` elements that remain readable without mutation until
    // copied. Every positive input byte range must likewise remain readable
    // without mutation until copied during this call. The callback and its
    // non-zero context must remain live for every native invocation until the
    // returned validator lease is revoked after network stop.
    unsafe {
        start_quic_authority_from_ffi!(
            true,
            addr_ptr,
            addr_len,
            certificates,
            certificate_count,
            private_key_ptr,
            private_key_len,
            validator,
            validator_context,
            out_validator_lease
        )
    }
}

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
/// `server_name_ptr` must be non-null and aligned for `u8`, and
/// `server_name_len` must be a positive byte count of initialized data. The
/// range must remain available for shared read access without mutation until
/// copied during this call and is not retained.
///
/// `out_certificate_len` and `out_private_key_len` must each be non-null,
/// aligned for `i32`, and exclusively writable for one `i32` for this call.
/// They are out-only and may be uninitialized.
///
/// `certificate_capacity` and `private_key_capacity` are non-negative byte
/// counts. Each byte-output pointer may be null only when its corresponding
/// capacity is zero. If either is null, neither byte buffer is accessed and the
/// call reports insufficient output space after writing the required lengths.
/// Each non-null output pointer must be aligned for `u8` and exclusively
/// writable for its declared capacity for this call. The byte buffers are
/// out-only and may be uninitialized. No output pointer is retained.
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
    // SAFETY: The checks above enforce non-null length outputs and non-negative
    // byte capacities; the input helper enforces a non-null, positive-length
    // server-name pointer and bounds its signed byte length. The managed caller
    // guarantees the server-name range contains initialized bytes, is aligned
    // for `u8`, and remains readable without mutation until copied. Each length
    // output is aligned and writable for one `i32` without concurrent access for
    // this call and need not be initialized. Each non-null byte-output pointer
    // addresses its declared capacity of bytes and is exclusively writable for
    // the call; those bytes need not be initialized. Null or insufficient output
    // buffers are rejected before either byte range is written.
    unsafe {
        let server_name = match server_name_from_bytes(bounded_bytes_from_ffi!(
            server_name_ptr,
            server_name_len,
            crate::core::transport::quic::MAX_SERVER_NAME_BYTES,
            "server_name"
        )) {
            Ok(server_name) => server_name,
            Err(code) => return code,
        };
        let identity = match QuicLocalDevelopmentIdentity::generate(server_name) {
            Ok(identity) => identity,
            Err(error) => return map_quic_config_error(error),
        };
        let certificate = identity.certificate_der();
        let private_key = identity.private_key_der();
        write_out(out_certificate_len, certificate.len() as i32);
        write_out(out_private_key_len, private_key.len() as i32);
        if certificate_out.is_null()
            || private_key_out.is_null()
            || (certificate_capacity as usize) < certificate.len()
            || (private_key_capacity as usize) < private_key.len()
        {
            return status_invalid("local-development identity output buffer is too small");
        }
        write_out_slice(
            certificate_out,
            certificate_capacity as usize,
            0,
            certificate,
        );
        write_out_slice(
            private_key_out,
            private_key_capacity as usize,
            0,
            private_key,
        );
        status_ok()
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

#[cfg(feature = "quic")]
fn socket_addr_arg_len(ptr: *const u8, len: i32) -> Result<usize, u32> {
    if ptr.is_null() || len < 0 {
        return Err(status_invalid("invalid addr pointer/length"));
    }
    const MAX_SOCKET_ADDRESS_BYTES: i32 = 256;
    if len > MAX_SOCKET_ADDRESS_BYTES {
        return Err(status_invalid("addr_len exceeds 256-byte cap"));
    }
    Ok(len as usize)
}

#[cfg(feature = "quic")]
fn bounded_arg_len(ptr: *const u8, len: i32, max_len: usize, label: &str) -> Result<usize, u32> {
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
    Ok(len)
}

#[cfg(feature = "quic")]
fn server_name_from_bytes(bytes: Vec<u8>) -> Result<String, u32> {
    String::from_utf8(bytes).map_err(|_| status_invalid("server_name is not valid UTF-8"))
}

#[cfg(feature = "quic")]
fn network_credentials_from_bytes(ticket: Vec<u8>) -> Result<NetworkCredentials, u32> {
    NetworkCredentials::join_ticket(ticket).map_err(|error| status_invalid(&error.to_string()))
}

#[cfg(feature = "quic")]
fn map_quic_config_error(error: crate::QuicConfigError) -> u32 {
    status_invalid(&error.to_string())
}
