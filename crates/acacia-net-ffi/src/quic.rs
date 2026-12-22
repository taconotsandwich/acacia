use std::net::SocketAddr;

use acacia_ffi_abi::{self as abi, ArgError, Len, Out};
use acacia_net::core::transport::quic::{
    MAX_CERTIFICATE_CHAIN_LENGTH, MAX_CERTIFICATE_DER_BYTES, MAX_PRIVATE_KEY_DER_BYTES, MAX_SERVER_NAME_BYTES,
};
use acacia_net::engine::quic_server_transport_with_auth;
use acacia_net::{NetworkServerIdentity, QuicLocalDevelopmentIdentity};

use super::authority::start_authority;
use super::support::{bad_arg, reject_managed_play_service_start, status_invalid, status_ok};
use super::{FfiByteSlice, FfiJoinTicketValidator};

mod client;

pub use client::{
    acacia_net_quic_connect_custom_roots_authenticated, acacia_net_quic_connect_pinned_certificate_authenticated,
    acacia_net_quic_connect_webpki_authenticated,
};

/// Start a QUIC server with a leaf-first DER certificate chain and DER
/// private key. The identity is copied into the restartable session factory.
///
/// # Safety
///
/// Each input follows `quic_server_from_ffi`: the address, the certificate
/// records with their certificate bytes, and the private key must be readable
/// for their declared lengths during the call. None of them is retained.
///
/// `validator` must be a callable function and `validator_context` must
/// designate its live context. Both are retained and must remain live for
/// every native invocation until the returned validator lease is revoked after
/// network stop.
#[cfg(feature = "quic")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_quic_listen_authenticated(
    addr_ptr: *const u8,
    addr_len: i32,
    certificates: *const FfiByteSlice,
    certificate_count: i32,
    private_key_ptr: *const u8,
    private_key_len: i32,
    validator: Option<FfiJoinTicketValidator>,
    validator_context: usize,
    out_validator_lease: Out<'_, u64>,
) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            start_quic_authority(false, validator, validator_context, out_validator_lease, || {
                // SAFETY: C# passes the address, certificate records, certificate
                // bytes and private key readable during the call.
                unsafe {
                    quic_server_from_ffi(
                        addr_ptr,
                        addr_len,
                        certificates,
                        certificate_count,
                        private_key_ptr,
                        private_key_len,
                    )
                }
            })
        },
    )
}

/// Start a QUIC listen-host with a local gameplay participant and no
/// transport self-connection.
///
/// # Safety
///
/// Each input follows `quic_server_from_ffi`: the address, the certificate
/// records with their certificate bytes, and the private key must be readable
/// for their declared lengths during the call. None of them is retained.
///
/// `validator` must be a callable function and `validator_context` must
/// designate its live context. Both are retained and must remain live for
/// every native invocation until the returned validator lease is revoked after
/// network stop.
#[cfg(feature = "quic")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_quic_host_authenticated(
    addr_ptr: *const u8,
    addr_len: i32,
    certificates: *const FfiByteSlice,
    certificate_count: i32,
    private_key_ptr: *const u8,
    private_key_len: i32,
    validator: Option<FfiJoinTicketValidator>,
    validator_context: usize,
    out_validator_lease: Out<'_, u64>,
) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            start_quic_authority(true, validator, validator_context, out_validator_lease, || {
                // SAFETY: C# passes the address, certificate records, certificate
                // bytes and private key readable during the call.
                unsafe {
                    quic_server_from_ffi(
                        addr_ptr,
                        addr_len,
                        certificates,
                        certificate_count,
                        private_key_ptr,
                        private_key_len,
                    )
                }
            })
        },
    )
}

/// Generate matching local-development server credentials. Both outputs are
/// DER and can be persisted, passed to
/// `acacia_net_quic_listen_authenticated`, and pinned by clients.
///
/// On insufficient capacity, required lengths are written and no bytes are
/// copied. Retrying generates a new matching certificate/key pair, so callers
/// should grow both buffers and discard any previous contents.
///
/// # Safety
///
/// `server_name_ptr` follows `server_name_from_ffi`. Each non-null byte
/// output must be writable for its declared capacity during the call; it may
/// be uninitialized. If either is null, neither byte buffer is accessed and the
/// call reports insufficient output space after writing the required lengths.
/// No pointer is retained.
#[cfg(feature = "quic")]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_quic_generate_local_development_identity(
    server_name_ptr: *const u8,
    server_name_len: i32,
    certificate_out: *mut u8,
    certificate_capacity: i32,
    out_certificate_len: Out<'_, i32>,
    private_key_out: *mut u8,
    private_key_capacity: i32,
    out_private_key_len: Out<'_, i32>,
) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if out_certificate_len.is_null() {
                return bad_arg("out_certificate_len", ArgError::Null { len: None });
            }
            if out_private_key_len.is_null() {
                return bad_arg("out_private_key_len", ArgError::Null { len: None });
            }
            let certificate_capacity = match certificate_capacity.to_usize() {
                Ok(capacity) => capacity,
                Err(err) => return bad_arg("certificate_capacity", err),
            };
            let private_key_capacity = match private_key_capacity.to_usize() {
                Ok(capacity) => capacity,
                Err(err) => return bad_arg("private_key_capacity", err),
            };
            // SAFETY: C# passes the server-name bytes readable during the call.
            let server_name = match unsafe { server_name_from_ffi(server_name_ptr, server_name_len) } {
                Ok(server_name) => server_name,
                Err(code) => return code,
            };
            let identity = match QuicLocalDevelopmentIdentity::generate(server_name) {
                Ok(identity) => identity,
                Err(error) => return map_quic_config_error(error),
            };
            let certificate = identity.certificate_der();
            let private_key = identity.private_key_der();
            out_certificate_len.write(certificate.len() as i32);
            out_private_key_len.write(private_key.len() as i32);
            if certificate_out.is_null()
                || private_key_out.is_null()
                || certificate_capacity < certificate.len()
                || private_key_capacity < private_key.len()
            {
                return status_invalid("local-development identity output buffer is too small");
            }
            // SAFETY: C# passes `certificate_out` writable for `certificate_capacity`
            // bytes during the call.
            let certificate_out = match unsafe { abi::out_slice(certificate_out, certificate_capacity) } {
                Ok(out) => out,
                Err(err) => return bad_arg("certificate_out", err),
            };
            // SAFETY: C# passes `private_key_out` writable for `private_key_capacity`
            // bytes during the call.
            let private_key_out = match unsafe { abi::out_slice(private_key_out, private_key_capacity) } {
                Ok(out) => out,
                Err(err) => return bad_arg("private_key_out", err),
            };
            certificate_out[..certificate.len()].write_copy_of_slice(certificate);
            private_key_out[..private_key.len()].write_copy_of_slice(private_key);
            status_ok()
        },
    )
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

#[cfg(feature = "quic")]
fn start_quic_authority(
    host: bool,
    validator: Option<FfiJoinTicketValidator>,
    validator_context: usize,
    out_validator_lease: Out<'_, u64>,
    server: impl FnOnce() -> Result<(SocketAddr, NetworkServerIdentity), u32>,
) -> u32 {
    if out_validator_lease.is_null() {
        return bad_arg("out_validator_lease", ArgError::Null { len: None });
    }
    let mut out_validator_lease = out_validator_lease;
    out_validator_lease.reborrow().write(0);
    if let Some(code) = reject_managed_play_service_start() {
        return code;
    }
    let (addr, identity) = match server() {
        Ok(server) => server,
        Err(code) => return code,
    };
    start_authority(
        addr,
        host,
        validator,
        validator_context,
        out_validator_lease,
        |authenticator| quic_server_transport_with_auth(identity, authenticator),
    )
}

/// Reads a QUIC server's listen address and identity.
///
/// # Safety
///
/// The address follows `socket_addr_from_ffi` and the certificates
/// `certificate_chain_from_ffi`. When `private_key_ptr` is non-null and
/// `private_key_len` is a positive length within the private-key cap,
/// `private_key_ptr` must point to that many initialized bytes readable during
/// the call.
#[cfg(feature = "quic")]
unsafe fn quic_server_from_ffi(
    addr_ptr: *const u8,
    addr_len: i32,
    certificates: *const FfiByteSlice,
    certificate_count: i32,
    private_key_ptr: *const u8,
    private_key_len: i32,
) -> Result<(SocketAddr, NetworkServerIdentity), u32> {
    // SAFETY: `addr_ptr`/`addr_len` are this function's address argument, which its
    // contract requires to meet `socket_addr_from_ffi`.
    let addr = unsafe { socket_addr_from_ffi(addr_ptr, addr_len) }?;
    // SAFETY: `certificates`/`certificate_count` are this function's chain argument, which its
    // contract requires to meet `certificate_chain_from_ffi`.
    let certificates = unsafe { certificate_chain_from_ffi(certificates, certificate_count) }?;
    // SAFETY: when `private_key_ptr` is non-null and `private_key_len` is in
    // `1..=MAX_PRIVATE_KEY_DER_BYTES`, this function's contract makes it point to that many
    // readable bytes, which is what `bounded_bytes_from_ffi` asks.
    let private_key = unsafe {
        bounded_bytes_from_ffi(
            private_key_ptr,
            private_key_len,
            MAX_PRIVATE_KEY_DER_BYTES,
            "private_key",
        )
    }?;
    let identity = NetworkServerIdentity::from_der(certificates, private_key).map_err(map_quic_config_error)?;
    Ok((addr, identity))
}

/// Parses a socket address from UTF-8 text.
///
/// # Safety
///
/// When `ptr` is non-null and `len` is within `0..=256`, `ptr` must point to
/// `len` initialized bytes readable during the call.
#[cfg(feature = "quic")]
unsafe fn socket_addr_from_ffi(ptr: *const u8, len: i32) -> Result<SocketAddr, u32> {
    const MAX_SOCKET_ADDRESS_BYTES: i32 = 256;
    if ptr.is_null() || len < 0 {
        return Err(status_invalid("invalid addr pointer/length"));
    }
    if len > MAX_SOCKET_ADDRESS_BYTES {
        return Err(status_invalid("addr_len exceeds 256-byte cap"));
    }
    // SAFETY: `ptr` is non-null and `len` is in `0..=256`, both checked above, so this
    // function's contract makes `ptr` point to `len` initialized bytes readable for the call.
    let addr = unsafe { abi::utf8(ptr, len) }.map_err(|err| bad_arg("addr", err))?;
    addr.parse::<SocketAddr>()
        .map_err(|error| status_invalid(&format!("addr parse: {error}")))
}

/// Copies a non-empty, capped byte argument.
///
/// # Safety
///
/// When `ptr` is non-null and `len` is within `1..=max_len`, `ptr` must point
/// to `len` initialized bytes readable during the call.
#[cfg(feature = "quic")]
unsafe fn bounded_bytes_from_ffi(ptr: *const u8, len: i32, max_len: usize, label: &str) -> Result<Vec<u8>, u32> {
    let len = bounded_arg_len(ptr, len, max_len, label)?;
    // SAFETY: `bounded_arg_len` returned `len` only for a non-null `ptr` with a length in
    // `1..=max_len`, where this function's contract makes `ptr` point to `len` readable bytes.
    match unsafe { abi::slice(ptr, len) } {
        Ok(bytes) => Ok(bytes.to_vec()),
        Err(err) => Err(status_invalid(&format!("{label}: {err}"))),
    }
}

/// Reads a non-empty TLS server name.
///
/// # Safety
///
/// When `ptr` is non-null and `len` is within the server-name cap, `ptr` must
/// point to `len` initialized bytes readable during the call.
#[cfg(feature = "quic")]
unsafe fn server_name_from_ffi(ptr: *const u8, len: i32) -> Result<String, u32> {
    let len = bounded_arg_len(ptr, len, MAX_SERVER_NAME_BYTES, "server_name")?;
    // SAFETY: `bounded_arg_len` returned `len` only for a non-null `ptr` within the server-name
    // cap, where this function's contract makes `ptr` point to `len` readable bytes.
    match unsafe { abi::utf8(ptr, len) } {
        Ok(server_name) => Ok(server_name.to_owned()),
        Err(err) => Err(bad_arg("server_name", err)),
    }
}

/// Copies a leaf-first DER certificate chain.
///
/// # Safety
///
/// When `certificates` is non-null and `count` is within the chain-length
/// cap, `certificates` must point to `count` initialized records readable
/// during the call, and each record's bytes follow
/// `bounded_bytes_from_ffi`.
#[cfg(feature = "quic")]
unsafe fn certificate_chain_from_ffi(certificates: *const FfiByteSlice, count: i32) -> Result<Vec<Vec<u8>>, u32> {
    if certificates.is_null() || count <= 0 {
        return Err(status_invalid("certificate chain pointer/count is invalid"));
    }
    let count = count as usize;
    if count > MAX_CERTIFICATE_CHAIN_LENGTH {
        return Err(status_invalid("certificate chain exceeds 16-entry cap"));
    }
    // SAFETY: `certificates` is non-null and `count` is in `1..=MAX_CERTIFICATE_CHAIN_LENGTH`,
    // both checked above, so this function's contract makes it point to `count` initialized
    // `FfiByteSlice` records readable for the call.
    let records = unsafe { abi::slice(certificates, count) }.map_err(|err| bad_arg("certificates", err))?;
    let mut copied = Vec::with_capacity(count);
    for (index, certificate) in records.iter().enumerate() {
        // SAFETY: this function's contract makes every record's `ptr`/`len` meet
        // `bounded_bytes_from_ffi`; `records` borrows them for the loop.
        copied.push(unsafe {
            bounded_bytes_from_ffi(
                certificate.ptr,
                certificate.len,
                MAX_CERTIFICATE_DER_BYTES,
                &format!("certificate[{index}]"),
            )
        }?);
    }
    Ok(copied)
}

#[cfg(feature = "quic")]
fn bounded_arg_len(ptr: *const u8, len: i32, max_len: usize, label: &str) -> Result<usize, u32> {
    if ptr.is_null() || len <= 0 {
        return Err(status_invalid(&format!("{label} pointer/length is invalid")));
    }
    let len = len as usize;
    if len > max_len {
        return Err(status_invalid(&format!("{label} exceeds {max_len}-byte cap")));
    }
    Ok(len)
}

#[cfg(feature = "quic")]
fn map_quic_config_error(error: acacia_net::NetError) -> u32 {
    status_invalid(&error.to_string())
}
