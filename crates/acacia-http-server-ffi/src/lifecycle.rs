use std::net::SocketAddr;
use std::time::Duration;

use acacia_ffi_abi::{self as abi, ArgError, In, Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use http::Method;

use crate::HttpPumpCallback;
use acacia_http_server::{ExecutionKind, HttpLimits, HttpServer, HttpServerError, HttpServerOptions, HttpServerState};

use super::support::{bad_arg, invalid, launch_address, ok, text_len, with_server, world_unavailable, write_address};
use super::{FfiHttpServerConfig, FfiHttpServerStatus, FfiHttpStartInfo, FfiHttpStats, http_status};

/// Register or clear the per-frame managed HTTP world-request pump.
///
/// The callback runs once from the managed exclusive `EarlyUpdate`
/// system with the current World available to Acacia FFI. It returns zero on
/// success. A non-zero result is logged and reported as a script fatal.
///
/// The callback stays registered until it is replaced or cleared, or the
/// owning World is destroyed, so it must stay callable that long. It must not
/// unwind: foreign callbacks contain language-level exceptions and report them
/// through the returned status code, and a panic in a Rust callback aborts the
/// process.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_http_server_register_pump_callback(callback: Option<HttpPumpCallback>) -> u32 {
    acacia_ffi_abi::guard_or(
        || http_status::Runtime,
        || {
            if let Err(code) = with_server(|_| Ok(())) {
                return code;
            }
            if acacia_scripting_core::ffi::access::write_world(|world| {
                world.insert_resource(crate::pump::ManagedHttpPump(callback));
            })
            .is_some()
            {
                ok()
            } else {
                world_unavailable()
            }
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
/// # Safety
///
/// When their lengths are above zero, `method_ptr` and `template_ptr` must
/// point to that many readable bytes.
pub unsafe extern "C" fn acacia_http_server_register_route(
    method_ptr: *const u8,
    method_len: i32,
    template_ptr: *const u8,
    template_len: i32,
    execution: u8,
    out_route_id: Out<'_, u64>,
) -> u32 {
    acacia_ffi_abi::guard_or(
        || crate::http_status::Runtime,
        || {
            if out_route_id.is_null() {
                return bad_arg("out_route_id", ArgError::Null { len: None });
            }
            let method_len = match text_len("method", method_len, 32) {
                Ok(len) => len,
                Err(code) => return code,
            };
            // SAFETY: C# passes `method_ptr` as `method_len` readable UTF-8 bytes.
            let method = match unsafe { abi::utf8(method_ptr, method_len) } {
                Ok(method) => method,
                Err(err) => return bad_arg("method", err),
            };
            let method = match Method::from_bytes(method.as_bytes()) {
                Ok(method) => method,
                Err(error) => return invalid(&format!("invalid HTTP method: {error}")),
            };
            let template_len = match text_len("template", template_len, 8 * 1024) {
                Ok(len) => len,
                Err(code) => return code,
            };
            // SAFETY: C# passes `template_ptr` as `template_len` readable UTF-8 bytes.
            let template = match unsafe { abi::utf8(template_ptr, template_len) } {
                Ok(template) => template.to_owned(),
                Err(err) => return bad_arg("template", err),
            };
            let execution = match execution {
                0 => ExecutionKind::Service,
                1 => ExecutionKind::World,
                _ => return invalid("execution must be Service (0) or World (1)"),
            };
            match with_server(|server| server.register_route(method, template, execution)) {
                Ok(route_id) => {
                    out_route_id.write(route_id.0);
                    ok()
                }
                Err(code) => code,
            }
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_http_server_clear_routes() -> u32 {
    acacia_ffi_abi::guard_or(
        || crate::http_status::Runtime,
        || match with_server(HttpServer::clear_routes) {
            Ok(()) => ok(),
            Err(code) => code,
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
/// # Safety
///
/// When `bind_addr_len` is above zero, `bind_addr_ptr` must point to that many
/// readable bytes.
pub unsafe extern "C" fn acacia_http_server_start(
    bind_addr_ptr: *const u8,
    bind_addr_len: i32,
    config: In<'_, FfiHttpServerConfig>,
    out_info: Out<'_, FfiHttpStartInfo>,
) -> u32 {
    acacia_ffi_abi::guard_or(
        || crate::http_status::Runtime,
        || {
            if acacia_scripting_core::dispatch::managed_play_service_starts_blocked() {
                set_last_error("HTTP service starts are blocked during managed play administration");
                return http_status::Runtime;
            }
            let config = match required(config) {
                Ok(config) => config,
                Err(err) => return bad_arg("config", err),
            };
            if out_info.is_null() {
                return bad_arg("out_info", ArgError::Null { len: None });
            }
            let bind_addr_len = match text_len("bind_addr", bind_addr_len, 128) {
                Ok(len) => len,
                Err(code) => return code,
            };
            // SAFETY: C# passes `bind_addr_ptr` as `bind_addr_len` readable UTF-8
            // bytes.
            let bind_addr = match unsafe { abi::utf8(bind_addr_ptr, bind_addr_len) } {
                Ok(bind_addr) => bind_addr,
                Err(err) => return bad_arg("bind_addr", err),
            };
            let bind_addr = match bind_addr.parse::<SocketAddr>() {
                Ok(bind_addr) => bind_addr,
                Err(error) => return invalid(&format!("invalid socket address: {error}")),
            };
            let config = match ffi_config(config, bind_addr) {
                Ok(config) => config,
                Err(message) => return invalid(&message),
            };
            match with_server(|server| server.start(config)) {
                Ok(info) => {
                    out_info.write(FfiHttpStartInfo {
                        generation: info.generation,
                    });
                    ok()
                }
                Err(code) => code,
            }
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_http_server_stop() -> u32 {
    acacia_ffi_abi::guard_or(
        || crate::http_status::Runtime,
        || match with_server(HttpServer::stop) {
            Ok(()) => ok(),
            Err(code) => code,
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_http_server_begin_stop() -> u32 {
    acacia_ffi_abi::guard_or(
        || crate::http_status::Runtime,
        || match with_server(HttpServer::begin_stop) {
            Ok(()) => ok(),
            Err(code) => code,
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
/// # Safety
///
/// When `message_len` is above zero, `message_ptr` must point to that many
/// readable bytes.
pub unsafe extern "C" fn acacia_http_server_report_fatal_error(message_ptr: *const u8, message_len: i32) -> u32 {
    acacia_ffi_abi::guard_or(
        || crate::http_status::Runtime,
        || {
            let message_len = match text_len("message", message_len, 8 * 1024) {
                Ok(len) => len,
                Err(code) => return code,
            };
            // SAFETY: C# passes `message_ptr` as `message_len` readable UTF-8 bytes.
            let message = match unsafe { abi::utf8(message_ptr, message_len) } {
                Ok(message) => message.to_owned(),
                Err(err) => return bad_arg("message", err),
            };
            match with_server(|server| {
                server.report_fatal_error(message);
                Ok(())
            }) {
                Ok(()) => ok(),
                Err(code) => code,
            }
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_http_server_set_ready(ready: u8) -> u32 {
    acacia_ffi_abi::guard_or(
        || crate::http_status::Runtime,
        || {
            let ready = match ready {
                0 => false,
                1 => true,
                _ => return invalid("ready must be 0 or 1"),
            };
            match with_server(|server| server.set_ready(ready)) {
                Ok(()) => ok(),
                Err(code) => code,
            }
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_http_server_status(out_status: Out<'_, FfiHttpServerStatus>) -> u32 {
    acacia_ffi_abi::guard_or(
        || crate::http_status::Runtime,
        || {
            if out_status.is_null() {
                return bad_arg("out_status", ArgError::Null { len: None });
            }
            match with_server(|server| Ok(server.status())) {
                Ok(status) => {
                    out_status.write(FfiHttpServerStatus {
                        state: match status.state {
                            HttpServerState::Stopped => 0,
                            HttpServerState::Running => 1,
                            HttpServerState::Stopping => 2,
                        },
                        ready: u8::from(status.ready),
                        has_bound_addr: u8::from(status.bound_addr.is_some()),
                        reserved: [0; 5],
                        generation: status.generation,
                    });
                    ok()
                }
                Err(code) => code,
            }
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
/// # Safety
///
/// When `output_capacity` is above zero, `output_ptr` must point to that many
/// writable bytes.
pub unsafe extern "C" fn acacia_http_server_bound_address(
    output_ptr: *mut u8,
    output_capacity: u64,
    out_required: Out<'_, u64>,
) -> u32 {
    acacia_ffi_abi::guard_or(
        || crate::http_status::Runtime,
        || {
            if out_required.is_null() {
                return bad_arg("out_required", ArgError::Null { len: None });
            }
            match with_server(|server| server.status().bound_addr.ok_or(HttpServerError::NotRunning)) {
                // SAFETY: C# passes `output_ptr` as `output_capacity` writable bytes.
                Ok(address) => unsafe { write_address(Some(address), output_ptr, output_capacity, out_required) },
                Err(code) => code,
            }
        },
    )
}

/// Copy out the address the launch value `http.listen` holds, as
/// `<ip>:<port>` text in Rust's canonical form.
///
/// `out_required` receives the text's byte count, or 0 when the key is not
/// set or the World has no `LaunchValues`. An empty output asks for that count
/// alone. Returns `InvalidArgument` for a value that is not one address; the
/// last error names the key and not the value, because a launch value can be
/// a secret. Reads the World only, so it needs no `HttpServer`.
///
/// # Safety
///
/// When `output_capacity` is above zero, `output_ptr` must point to that many
/// writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_http_server_launch_address(
    output_ptr: *mut u8,
    output_capacity: u64,
    out_required: Out<'_, u64>,
) -> u32 {
    acacia_ffi_abi::guard_or(
        || crate::http_status::Runtime,
        || {
            if out_required.is_null() {
                return bad_arg("out_required", ArgError::Null { len: None });
            }
            match launch_address() {
                // SAFETY: C# passes `output_ptr` as `output_capacity` writable bytes.
                Ok(address) => unsafe { write_address(address, output_ptr, output_capacity, out_required) },
                Err(code) => code,
            }
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_http_server_stats(out_stats: Out<'_, FfiHttpStats>) -> u32 {
    acacia_ffi_abi::guard_or(
        || crate::http_status::Runtime,
        || {
            if out_stats.is_null() {
                return bad_arg("out_stats", ArgError::Null { len: None });
            }
            match with_server(|server| Ok(server.stats())) {
                Ok(stats) => {
                    out_stats.write(stats.into());
                    ok()
                }
                Err(code) => code,
            }
        },
    )
}

fn ffi_config(config: &FfiHttpServerConfig, bind_addr: SocketAddr) -> Result<HttpServerOptions, String> {
    let value = |name: &str, value: u64| {
        usize::try_from(value).map_err(|_| format!("{name} does not fit the current platform"))
    };
    Ok(HttpServerOptions {
        bind_addr,
        limits: HttpLimits {
            max_request_target_bytes: value("max_request_target_bytes", config.limits.max_request_target_bytes)?,
            max_request_headers: value("max_request_headers", config.limits.max_request_headers)?,
            max_request_header_bytes: value("max_request_header_bytes", config.limits.max_request_header_bytes)?,
            max_request_body_bytes: value("max_request_body_bytes", config.limits.max_request_body_bytes)?,
            max_response_headers: value("max_response_headers", config.limits.max_response_headers)?,
            max_response_header_bytes: value("max_response_header_bytes", config.limits.max_response_header_bytes)?,
            max_response_body_bytes: value("max_response_body_bytes", config.limits.max_response_body_bytes)?,
            max_pending_requests: value("max_pending_requests", config.limits.max_pending_requests)?,
            max_pending_bytes: value("max_pending_bytes", config.limits.max_pending_bytes)?,
            max_connections: value("max_connections", config.limits.max_connections)?,
            max_concurrent_requests: value("max_concurrent_requests", config.limits.max_concurrent_requests)?,
            request_timeout: Duration::from_millis(config.limits.request_timeout_ms),
        },
        shutdown_grace: Duration::from_millis(config.shutdown_grace_ms),
    })
}
