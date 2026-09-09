use crate::core::transport::listeners::{ServerListener, ServerListeners, MAX_SERVER_LISTENERS};
#[cfg(feature = "websocket")]
use crate::core::transport::websocket::WebSocketServerConfig;
use crate::TransportConfig;

use super::authority::start_authority;
use super::common::{reject_managed_play_service_start, slice_arg, status_invalid, write_out};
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
/// `listeners` points to `listener_count` aligned, initialized records. Their
/// positive-length slices and arrays point to initialized data readable without
/// mutation for this call. Empty arrays may be null. Inputs are copied, not
/// retained. `out_validator_lease` points to one aligned, exclusively writable
/// u64. The callback and nonzero context remain live until the returned lease
/// is revoked after stopping the session.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_server_start(
    listeners: *const FfiServerListener,
    listener_count: i32,
    host: u8,
    validator: Option<FfiJoinTicketValidator>,
    validator_context: usize,
    out_validator_lease: *mut u64,
) -> u32 {
    if out_validator_lease.is_null() {
        return status_invalid("server validator output is null");
    }
    // SAFETY: non-null checked above; caller promises an aligned writable u64.
    unsafe {
        write_out(out_validator_lease, 0);
    }
    if listeners.is_null()
        || listener_count <= 0
        || listener_count as usize > MAX_SERVER_LISTENERS
        || host > 1
    {
        return status_invalid("invalid server listener array or host mode");
    }
    if let Some(code) = reject_managed_play_service_start() {
        return code;
    }
    // SAFETY: count and pointer checked above. Caller promises live initialized
    // records; parsing validates every nested pointer/length before reading.
    unsafe {
        let parsed = slice_arg(listeners, listener_count as usize)
            .iter()
            .map(|options| parse_listener(options))
            .collect::<Result<Vec<_>, _>>();
        let listeners = match parsed {
            Ok(listeners) => listeners,
            Err(code) => return code,
        };
        let address = match &listeners[0] {
            #[cfg(feature = "quic")]
            ServerListener::Quic { address, .. } => *address,
            #[cfg(feature = "websocket")]
            ServerListener::WebSocket { address, .. } => *address,
        };
        start_authority(
            address,
            host != 0,
            validator,
            validator_context,
            out_validator_lease,
            |authenticator| {
                TransportConfig::Listeners(
                    ServerListeners::new(listeners, authenticator)
                        .expect("listener count validated"),
                )
            },
        )
    }
}

unsafe fn parse_listener(options: &FfiServerListener) -> Result<ServerListener, u32> {
    // SAFETY: entry point contract guarantees the initialized input ranges;
    // helpers reject invalid null/count combinations before dereferencing.
    unsafe {
        let address = text(&options.address, 256)?
            .parse()
            .map_err(|_| status_invalid("invalid listener socket address"))?;
        match options.transport {
            #[cfg(feature = "quic")]
            1 => {
                if options.security != 1 || options.origin_count != 0 || options.path.len != 0 {
                    return Err(status_invalid(
                        "QUIC requires TLS without WebSocket options",
                    ));
                }
                let identity = crate::QuicServerIdentity::from_der(
                    certificates(options)?,
                    bytes(&options.private_key, 64 * 1024)?,
                )
                .map_err(|error| status_invalid(&error.to_string()))?;
                Ok(ServerListener::Quic { address, identity })
            }
            #[cfg(feature = "websocket")]
            2 => {
                let path = text(&options.path, 2048)?;
                let config = match options.security {
                    0 => WebSocketServerConfig::local_development(path),
                    1 => WebSocketServerConfig::tls(
                        path,
                        certificates(options)?,
                        bytes(&options.private_key, 64 * 1024)?,
                    ),
                    2 => WebSocketServerConfig::behind_tls_proxy(path),
                    _ => return Err(status_invalid("invalid WebSocket security mode")),
                }
                .map_err(|error| status_invalid(&error.to_string()))?;
                if options.security != 1
                    && (options.certificate_count != 0 || options.private_key.len != 0)
                {
                    return Err(status_invalid("TLS credentials require WebSocket TLS mode"));
                }
                let origins = slices(options.origins, options.origin_count, 64)?
                    .iter()
                    .map(|origin| text(origin, 2048))
                    .collect::<Result<Vec<_>, _>>()?;
                let config = config
                    .with_allowed_origins(origins)
                    .map_err(|error| status_invalid(&error.to_string()))?;
                Ok(ServerListener::WebSocket { address, config })
            }
            _ => Err(status_invalid("unsupported server transport")),
        }
    }
}

unsafe fn certificates(options: &FfiServerListener) -> Result<Vec<Vec<u8>>, u32> {
    // SAFETY: same initialized-input contract as parse_listener.
    unsafe {
        slices(options.certificates, options.certificate_count, 16)?
            .iter()
            .map(|certificate| bytes(certificate, 1024 * 1024))
            .collect()
    }
}

unsafe fn bytes(value: &FfiByteSlice, limit: usize) -> Result<Vec<u8>, u32> {
    if value.ptr.is_null() || value.len <= 0 || value.len as usize > limit {
        return Err(status_invalid(
            "invalid bounded listener configuration bytes",
        ));
    }
    // SAFETY: bounds and null checked above; caller guarantees initialized bytes.
    Ok(unsafe { slice_arg(value.ptr, value.len as usize) }.to_vec())
}

unsafe fn text(value: &FfiByteSlice, limit: usize) -> Result<String, u32> {
    // SAFETY: bytes validates the input range under the entry point's contract.
    String::from_utf8(unsafe { bytes(value, limit)? })
        .map_err(|_| status_invalid("listener configuration is not UTF-8"))
}

unsafe fn slices<'a>(
    ptr: *const FfiByteSlice,
    count: i32,
    limit: i32,
) -> Result<&'a [FfiByteSlice], u32> {
    if count < 0 || count > limit || (count != 0 && ptr.is_null()) {
        return Err(status_invalid("invalid listener configuration array"));
    }
    if count == 0 {
        return Ok(&[]);
    }
    // SAFETY: bounds and null checked above; caller guarantees initialized slices.
    Ok(unsafe { slice_arg(ptr, count as usize) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slice(bytes: &[u8]) -> FfiByteSlice {
        FfiByteSlice {
            ptr: bytes.as_ptr(),
            len: bytes.len() as i32,
        }
    }

    #[test]
    fn malformed_configuration_is_rejected_before_world_access_or_callback_retention() {
        let mut options = FfiServerListener {
            transport: 2,
            address: slice(b"127.0.0.1:7777"),
            path: slice(b"/game"),
            origins: std::ptr::null(),
            origin_count: 65,
            security: 0,
            certificates: std::ptr::null(),
            certificate_count: 0,
            private_key: slice(b""),
        };
        let check = |options: &FfiServerListener| {
            let mut lease = u64::MAX;
            // SAFETY: all records and byte slices are live; invalid null/count
            // combinations are explicitly tested before any dereference.
            let result = unsafe { acacia_net_server_start(options, 1, 0, None, 0, &mut lease) };
            assert_eq!(
                result,
                acacia_scripting_core::StatusCode::InvalidArgument as u32
            );
            assert_eq!(lease, 0);
        };
        check(&options);
        options.origin_count = 1;
        check(&options);
        options.origin_count = 0;
        options.security = 3;
        check(&options);
        options.security = 0;
        options.path.len = i32::MAX;
        check(&options);
        options.path = slice(b"/game");
        options.private_key = slice(b"unused key");
        check(&options);
    }
}
