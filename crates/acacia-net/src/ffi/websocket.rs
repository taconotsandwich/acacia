use crate::core::transport::websocket::WebSocketServerConfig;
use crate::TransportConfig;

use super::authority::start_authority;
use super::common::{reject_managed_play_service_start, slice_arg, status_invalid, write_out};
use super::{FfiByteSlice, FfiJoinTicketValidator};

#[repr(C)]
pub struct FfiWebSocketServerOptions {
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

/// Start the world-owned WebSocket server or listen-host.
///
/// # Safety
/// `options` points to one aligned, initialized record. Its positive-length
/// slices and arrays point to initialized data readable without mutation for
/// this call. Empty arrays may be null. All inputs are copied, not retained.
/// `out_validator_lease` points to one aligned, exclusively writable u64.
/// The callback and nonzero context remain live until the returned lease is
/// revoked after stopping the session.
#[no_mangle]
pub unsafe extern "C" fn acacia_net_websocket_start(
    options: *const FfiWebSocketServerOptions,
    host: u8,
    validator: Option<FfiJoinTicketValidator>,
    validator_context: usize,
    out_validator_lease: *mut u64,
) -> u32 {
    if options.is_null() || out_validator_lease.is_null() || host > 1 {
        return status_invalid("invalid WebSocket server options/output/host mode");
    }
    // SAFETY: non-null checked above; the caller supplies aligned readable
    // options and an exclusively writable output. Helpers check all lengths
    // and pointers before reading the caller-owned initialized input ranges.
    unsafe {
        write_out(out_validator_lease, 0);
        if let Some(code) = reject_managed_play_service_start() {
            return code;
        }
        let options = &*options;
        let parsed = (|| {
            let address = text(&options.address, 256)?
                .parse()
                .map_err(|_| status_invalid("invalid WebSocket socket address"))?;
            let path = text(&options.path, 2048)?;
            let config = match options.security {
                0 => WebSocketServerConfig::local_development(path),
                1 => WebSocketServerConfig::tls(
                    path,
                    slices(options.certificates, options.certificate_count, 16)?
                        .iter()
                        .map(|certificate| bytes(certificate, 1024 * 1024))
                        .collect::<Result<Vec<_>, _>>()?,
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
            Ok((address, config))
        })();
        match parsed {
            Ok((address, config)) => start_authority(
                address,
                host != 0,
                validator,
                validator_context,
                out_validator_lease,
                |authenticator| TransportConfig::WebSocket {
                    config,
                    authenticator,
                },
            ),
            Err(code) => code,
        }
    }
}

unsafe fn bytes(value: &FfiByteSlice, limit: usize) -> Result<Vec<u8>, u32> {
    if value.ptr.is_null() || value.len <= 0 || value.len as usize > limit {
        return Err(status_invalid(
            "invalid bounded WebSocket configuration bytes",
        ));
    }
    // SAFETY: bounds and null checked above; caller guarantees initialized bytes.
    Ok(unsafe { slice_arg(value.ptr, value.len as usize) }.to_vec())
}

unsafe fn text(value: &FfiByteSlice, limit: usize) -> Result<String, u32> {
    // SAFETY: bytes validates the input range under the entry point's contract.
    String::from_utf8(unsafe { bytes(value, limit)? })
        .map_err(|_| status_invalid("WebSocket configuration is not UTF-8"))
}

unsafe fn slices<'a>(
    ptr: *const FfiByteSlice,
    count: i32,
    limit: i32,
) -> Result<&'a [FfiByteSlice], u32> {
    if count < 0 || count > limit || (count != 0 && ptr.is_null()) {
        return Err(status_invalid("invalid WebSocket configuration array"));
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
        let mut options = FfiWebSocketServerOptions {
            address: slice(b"127.0.0.1:7777"),
            path: slice(b"/game"),
            origins: std::ptr::null(),
            origin_count: 65,
            security: 0,
            certificates: std::ptr::null(),
            certificate_count: 0,
            private_key: slice(b""),
        };
        let check = |options: &FfiWebSocketServerOptions| {
            let mut lease = u64::MAX;
            // SAFETY: all records and byte slices are live; invalid null/count
            // combinations are explicitly tested before any dereference.
            let result = unsafe { acacia_net_websocket_start(options, 0, None, 0, &mut lease) };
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
