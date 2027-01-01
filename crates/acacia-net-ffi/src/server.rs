use std::net::SocketAddr;

use acacia_ffi_abi::{self as abi, ArgError, Out};
use acacia_net::TransportConfig;
use acacia_net::core::transport::listeners::{MAX_SERVER_LISTENERS, NetworkListener};
#[cfg(feature = "websocket")]
use acacia_net::core::transport::websocket::WebSocketServerSecurity;
#[cfg(feature = "quic")]
use acacia_net::engine::quic_listener;
use acacia_net::engine::server_options_with_auth;
#[cfg(feature = "websocket")]
use acacia_net::engine::websocket_listener;

use super::authority::start_authority;
use super::support::{bad_arg, reject_managed_play_service_start, status_invalid};
use super::{FfiByteSlice, FfiJoinTicketValidator};

#[repr(C)]
pub struct FfiServerListener {
    /// 1: QUIC, 2: WebSocket.
    pub transport: u32,
    pub address: FfiByteSlice,
    pub path: FfiByteSlice,
    pub origins: *const FfiByteSlice,
    pub origin_count: i32,
    /// 0: loopback development, 1: TLS, 2: trusted TLS reverse proxy.
    pub security: u32,
    pub certificates: *const FfiByteSlice,
    pub certificate_count: i32,
    pub private_key: FfiByteSlice,
}

/// Start all listeners for the world-owned server or listen-host atomically.
///
/// # Safety
/// `listeners` points to `listener_count` initialized records. Their
/// positive-length slices and arrays point to initialized data readable without
/// mutation for this call. Empty arrays may be null. Inputs are copied, not
/// retained. The callback and nonzero context remain live until the returned
/// lease is revoked after stopping the session.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_net_server_start(
    listeners: *const FfiServerListener,
    listener_count: i32,
    host: u8,
    validator: Option<FfiJoinTicketValidator>,
    validator_context: usize,
    out_validator_lease: Out<'_, u64>,
) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
            if out_validator_lease.is_null() {
                return bad_arg("out_validator_lease", ArgError::Null { len: None });
            }
            let mut out_validator_lease = out_validator_lease;
            out_validator_lease.reborrow().write(0);
            if listeners.is_null() || listener_count <= 0 || listener_count as usize > MAX_SERVER_LISTENERS || host > 1
            {
                return status_invalid("invalid server listener array or host mode");
            }
            if let Some(code) = reject_managed_play_service_start() {
                return code;
            }
            // SAFETY: C# passes `listeners` as an array of `listener_count`
            // `NetworkListener` records that stays unmutated during the call.
            let records = match unsafe { abi::slice(listeners, listener_count) } {
                Ok(records) => records,
                Err(err) => return bad_arg("listeners", err),
            };
            let parsed = records
                .iter()
                // SAFETY: C# keeps the nested slices and arrays of every record
                // readable and unmutated during the call.
                .map(|options| unsafe { parse_listener(options) })
                .collect::<Result<Vec<_>, _>>();
            let (addresses, listeners): (Vec<_>, Vec<_>) = match parsed {
                Ok(listeners) => listeners.into_iter().unzip(),
                Err(code) => return code,
            };
            let address = addresses[0];
            start_authority(
                address,
                host != 0,
                validator,
                validator_context,
                out_validator_lease,
                |authenticator| {
                    TransportConfig::listeners(
                        server_options_with_auth(listeners, authenticator).expect("listener count validated"),
                    )
                },
            )
        },
    )
}

/// Parses one listener record into the address it binds and its listener.
///
/// # Safety
///
/// C#'s contract for `options`: every nested slice and array with a positive
/// length points to that many initialized values that stay unmutated for this
/// call.
unsafe fn parse_listener(options: &FfiServerListener) -> Result<(SocketAddr, NetworkListener), u32> {
    // SAFETY: `options.address` is one of the nested slices this function's contract makes
    // point to its positive length of initialized, unmutated bytes, which is what `text` asks.
    let address: SocketAddr = unsafe { text(&options.address, 256) }?
        .parse()
        .map_err(|_| status_invalid("invalid listener socket address"))?;
    let listener = match options.transport {
        #[cfg(feature = "quic")]
        1 => {
            if options.security != 1 || options.origin_count != 0 || options.path.len != 0 {
                return Err(status_invalid("QUIC requires TLS without WebSocket options"));
            }
            // SAFETY: the certificate array, each certificate slice and `private_key` are nested
            // in `options`, so this function's contract gives them the readable, unmutated
            // memory that `certificates` and `bytes` ask for.
            let (certificates, private_key) =
                unsafe { (certificates(options)?, bytes(&options.private_key, 64 * 1024)?) };
            let identity = acacia_net::NetworkServerIdentity::from_der(certificates, private_key)
                .map_err(|error| status_invalid(&error.to_string()))?;
            Ok(quic_listener(address, identity))
        }
        #[cfg(feature = "websocket")]
        2 => {
            // SAFETY: `options.path` is one of the nested slices this function's contract
            // makes point to its positive length of initialized, unmutated bytes, as `text` asks.
            let path = unsafe { text(&options.path, 2048) }?;
            let security = match options.security {
                0 => Ok(WebSocketServerSecurity::local_development()),
                1 => {
                    // SAFETY: the certificate array, each certificate slice and `private_key`
                    // are nested in `options`, so this function's contract gives them the
                    // readable, unmutated memory that `certificates` and `bytes` ask for.
                    let (certificates, private_key) =
                        unsafe { (certificates(options)?, bytes(&options.private_key, 64 * 1024)?) };
                    WebSocketServerSecurity::tls(certificates, private_key)
                }
                2 => Ok(WebSocketServerSecurity::behind_tls_proxy()),
                _ => return Err(status_invalid("invalid WebSocket security mode")),
            }
            .map_err(|error| status_invalid(&error.to_string()))?;
            if options.security != 1 && (options.certificate_count != 0 || options.private_key.len != 0) {
                return Err(status_invalid("TLS credentials require WebSocket TLS mode"));
            }
            // SAFETY: `options.origins` with `origin_count` is a nested array this function's
            // contract makes point to that many initialized slices, unmutated for the call.
            let origins = unsafe { slices(options.origins, options.origin_count, 64) }?
                .iter()
                // SAFETY: each origin is a nested slice of `options`, which this function's
                // contract makes point to its positive length of readable, unmutated bytes.
                .map(|origin| unsafe { text(origin, 2048) })
                .collect::<Result<Vec<_>, _>>()?;
            websocket_listener(address, path, security)
                .and_then(|listener| listener.with_allowed_origins(origins))
                .map_err(|error| status_invalid(&error.to_string()))
        }
        _ => Err(status_invalid("unsupported server transport")),
    }?;
    Ok((address, listener))
}

/// Copies the certificate chain of one listener record.
///
/// # Safety
///
/// The contract of [`parse_listener`] for the certificate array of `options`.
unsafe fn certificates(options: &FfiServerListener) -> Result<Vec<Vec<u8>>, u32> {
    // SAFETY: `options.certificates` with `certificate_count` is the certificate array that
    // this function's contract makes point to that many initialized, unmutated slices.
    unsafe { slices(options.certificates, options.certificate_count, 16) }?
        .iter()
        // SAFETY: each certificate is a nested slice of `options`, which this function's
        // contract makes point to its positive length of readable, unmutated bytes.
        .map(|certificate| unsafe { bytes(certificate, 1024 * 1024) })
        .collect()
}

/// Copies one non-empty listener byte slice of at most `limit` bytes.
///
/// # Safety
///
/// C#'s contract for `value`: with a positive length, it points to that many
/// initialized bytes that stay unmutated for this call.
unsafe fn bytes(value: &FfiByteSlice, limit: usize) -> Result<Vec<u8>, u32> {
    if value.ptr.is_null() || value.len <= 0 || value.len as usize > limit {
        return Err(status_invalid("invalid bounded listener configuration bytes"));
    }
    // SAFETY: `value.ptr` is non-null and `value.len` is positive, both checked above, so this
    // function's contract makes it point to `value.len` initialized, unmutated bytes.
    match unsafe { abi::slice(value.ptr, value.len) } {
        Ok(bytes) => Ok(bytes.to_vec()),
        Err(err) => Err(bad_arg("listener bytes", err)),
    }
}

/// Copies one listener byte slice as UTF-8 text.
///
/// # Safety
///
/// The contract of [`bytes`] for `value`.
unsafe fn text(value: &FfiByteSlice, limit: usize) -> Result<String, u32> {
    // SAFETY: this function's contract is exactly the one `bytes` asks of `value`.
    String::from_utf8(unsafe { bytes(value, limit) }?)
        .map_err(|_| status_invalid("listener configuration is not UTF-8"))
}

/// Borrows a listener array of at most `limit` slices.
///
/// # Safety
///
/// C#'s contract for the array: with a positive `count`, `ptr` points to that
/// many initialized slices that stay unmutated for `'a`.
unsafe fn slices<'a>(ptr: *const FfiByteSlice, count: i32, limit: i32) -> Result<&'a [FfiByteSlice], u32> {
    if count < 0 || count > limit || (count != 0 && ptr.is_null()) {
        return Err(status_invalid("invalid listener configuration array"));
    }
    // SAFETY: `count` is in `0..=limit` and `ptr` is non-null when it is positive, both
    // checked above, so this function's contract makes `ptr` point to `count` initialized
    // slices that stay unmutated for `'a`.
    unsafe { abi::slice(ptr, count) }.map_err(|err| bad_arg("listener array", err))
}

#[cfg(test)]
#[path = "tests/server/mod.rs"]
mod tests;
