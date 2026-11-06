use std::net::SocketAddr;
use std::time::Duration;

use acacia_scripting_core::error_buffer::set_last_error;
use http::Method;

use crate::{
    ExecutionKind, HttpError, HttpLimits, HttpPumpCallback, HttpServer, HttpServerConfig,
    HttpServerState,
};

use super::support::{invalid, ok, read_utf8, with_server};
use super::{
    FfiHttpServerConfig, FfiHttpServerStatus, FfiHttpStartInfo, FfiHttpStats, http_status,
};

/// Register or clear the per-frame managed HTTP world-request pump.
///
/// The callback runs once from the `HttpPlugin` exclusive `EarlyUpdate`
/// system with the current World available to Acacia FFI. It returns zero on
/// success. Non-zero results and unwinding panics are contained and logged by
/// the native system.
///
/// # Safety
///
/// A non-null callback must remain valid until it is replaced, cleared, or the
/// owning World is destroyed. Foreign callbacks must contain language-level
/// exceptions and report them through the returned status code.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_http_server_register_pump_callback(
    callback: Option<HttpPumpCallback>,
) -> u32 {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        with_server(|server| {
            server.register_pump_callback(callback);
            Ok(())
        })
    })) {
        Ok(Ok(())) => ok(),
        Ok(Err(code)) => code,
        Err(_) => {
            set_last_error("HTTP pump callback registration panicked");
            http_status::Runtime
        }
    }
}

#[unsafe(no_mangle)]
/// # Safety
///
/// Input pointers must remain readable for their declared lengths and
/// `out_route_id` must point to writable `u64` storage.
pub unsafe extern "C" fn acacia_http_server_register_route(
    method_ptr: *const u8,
    method_len: i32,
    template_ptr: *const u8,
    template_len: i32,
    execution: u8,
    out_route_id: *mut u64,
) -> u32 {
    if out_route_id.is_null() {
        return invalid("out_route_id is null");
    }
    // SAFETY: the caller guarantees both inputs are readable for their
    // declared lengths.
    let method = unsafe { read_utf8(method_ptr, method_len, 32, "method") };
    let method = match method.and_then(|value| {
        Method::from_bytes(value.as_bytes())
            .map_err(|error| format!("invalid HTTP method: {error}"))
    }) {
        Ok(method) => method,
        Err(message) => return invalid(&message),
    };
    let template = match unsafe { read_utf8(template_ptr, template_len, 8 * 1024, "template") } {
        Ok(template) => template.to_owned(),
        Err(message) => return invalid(&message),
    };
    let execution = match execution {
        0 => ExecutionKind::Service,
        1 => ExecutionKind::World,
        _ => return invalid("execution must be Service (0) or World (1)"),
    };
    match with_server(|server| server.register_route(method, template, execution)) {
        Ok(route_id) => {
            unsafe { *out_route_id = route_id.0 };
            ok()
        }
        Err(code) => code,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_http_server_clear_routes() -> u32 {
    match with_server(HttpServer::clear_routes) {
        Ok(()) => ok(),
        Err(code) => code,
    }
}

#[unsafe(no_mangle)]
/// # Safety
///
/// `bind_addr_ptr` must remain readable for `bind_addr_len` bytes. `config`
/// and `out_info` must point to initialized readable and writable storage.
pub unsafe extern "C" fn acacia_http_server_start(
    bind_addr_ptr: *const u8,
    bind_addr_len: i32,
    config: *const FfiHttpServerConfig,
    out_info: *mut FfiHttpStartInfo,
) -> u32 {
    if acacia_scripting_core::dispatch::managed_play_service_starts_blocked() {
        set_last_error("HTTP service starts are blocked during managed play administration");
        return http_status::Runtime;
    }
    if config.is_null() || out_info.is_null() {
        return invalid("config and out_info must be non-null");
    }
    // SAFETY: the caller guarantees `bind_addr_ptr` is readable for
    // `bind_addr_len` bytes.
    let bind_addr = unsafe { read_utf8(bind_addr_ptr, bind_addr_len, 128, "bind_addr") };
    let bind_addr = match bind_addr.and_then(|value| {
        value
            .parse::<SocketAddr>()
            .map_err(|error| format!("invalid socket address: {error}"))
    }) {
        Ok(bind_addr) => bind_addr,
        Err(message) => return invalid(&message),
    };
    let config = match ffi_config(unsafe { &*config }, bind_addr) {
        Ok(config) => config,
        Err(message) => return invalid(&message),
    };
    match with_server(|server| server.start(config)) {
        Ok(info) => {
            unsafe {
                *out_info = FfiHttpStartInfo {
                    generation: info.generation,
                }
            };
            ok()
        }
        Err(code) => code,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_http_server_stop() -> u32 {
    match with_server(HttpServer::stop) {
        Ok(()) => ok(),
        Err(code) => code,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_http_server_begin_stop() -> u32 {
    match with_server(HttpServer::begin_stop) {
        Ok(()) => ok(),
        Err(code) => code,
    }
}

#[unsafe(no_mangle)]
/// # Safety
///
/// `message_ptr` must remain readable for `message_len` bytes.
pub unsafe extern "C" fn acacia_http_server_report_fatal_error(
    message_ptr: *const u8,
    message_len: i32,
) -> u32 {
    let message = match unsafe { read_utf8(message_ptr, message_len, 8 * 1024, "message") } {
        Ok(message) => message.to_owned(),
        Err(detail) => return invalid(&detail),
    };
    match with_server(|server| {
        server.report_fatal_error(message);
        Ok(())
    }) {
        Ok(()) => ok(),
        Err(code) => code,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_http_server_set_ready(ready: u8) -> u32 {
    let ready = match ready {
        0 => false,
        1 => true,
        _ => return invalid("ready must be 0 or 1"),
    };
    match with_server(|server| server.set_ready(ready)) {
        Ok(()) => ok(),
        Err(code) => code,
    }
}

#[unsafe(no_mangle)]
/// # Safety
///
/// `out_status` must point to writable `FfiHttpServerStatus` storage.
pub unsafe extern "C" fn acacia_http_server_status(out_status: *mut FfiHttpServerStatus) -> u32 {
    if out_status.is_null() {
        return invalid("out_status is null");
    }
    match with_server(|server| Ok(server.status())) {
        Ok(status) => {
            unsafe {
                *out_status = FfiHttpServerStatus {
                    state: match status.state {
                        HttpServerState::Stopped => 0,
                        HttpServerState::Running => 1,
                        HttpServerState::Stopping => 2,
                    },
                    ready: u8::from(status.ready),
                    has_bound_addr: u8::from(status.bound_addr.is_some()),
                    reserved: [0; 5],
                    generation: status.generation,
                }
            };
            ok()
        }
        Err(code) => code,
    }
}

#[unsafe(no_mangle)]
/// # Safety
///
/// `out_required` must point to writable `u64` storage. When
/// `output_capacity` is non-zero, `output_ptr` must point to a writable region
/// of at least that many bytes.
pub unsafe extern "C" fn acacia_http_server_bound_address(
    output_ptr: *mut u8,
    output_capacity: u64,
    out_required: *mut u64,
) -> u32 {
    if out_required.is_null() {
        return invalid("out_required is null");
    }
    let address = match with_server(|server| {
        server
            .status()
            .bound_addr
            .map(|address| address.to_string())
            .ok_or(HttpError::NotRunning)
    }) {
        Ok(address) => address,
        Err(code) => return code,
    };
    unsafe { *out_required = address.len() as u64 };
    if output_capacity == 0 {
        return ok();
    }
    if output_ptr.is_null() {
        return invalid("output_ptr is null with non-zero capacity");
    }
    let capacity = match usize::try_from(output_capacity) {
        Ok(capacity) => capacity,
        Err(_) => return invalid("output_capacity does not fit the current platform"),
    };
    if capacity < address.len() {
        set_last_error("bound address output buffer is too small");
        return http_status::BufferTooSmall;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(address.as_ptr(), output_ptr, address.len());
    }
    ok()
}

#[unsafe(no_mangle)]
/// # Safety
///
/// `out_stats` must point to writable `FfiHttpStats` storage.
pub unsafe extern "C" fn acacia_http_server_stats(out_stats: *mut FfiHttpStats) -> u32 {
    if out_stats.is_null() {
        return invalid("out_stats is null");
    }
    match with_server(|server| Ok(server.stats())) {
        Ok(stats) => {
            unsafe { *out_stats = stats.into() };
            ok()
        }
        Err(code) => code,
    }
}

fn ffi_config(
    config: &FfiHttpServerConfig,
    bind_addr: SocketAddr,
) -> Result<HttpServerConfig, String> {
    let value = |name: &str, value: u64| {
        usize::try_from(value).map_err(|_| format!("{name} does not fit the current platform"))
    };
    Ok(HttpServerConfig {
        bind_addr,
        limits: HttpLimits {
            max_request_target_bytes: value(
                "max_request_target_bytes",
                config.limits.max_request_target_bytes,
            )?,
            max_request_headers: value("max_request_headers", config.limits.max_request_headers)?,
            max_request_header_bytes: value(
                "max_request_header_bytes",
                config.limits.max_request_header_bytes,
            )?,
            max_request_body_bytes: value(
                "max_request_body_bytes",
                config.limits.max_request_body_bytes,
            )?,
            max_response_headers: value(
                "max_response_headers",
                config.limits.max_response_headers,
            )?,
            max_response_header_bytes: value(
                "max_response_header_bytes",
                config.limits.max_response_header_bytes,
            )?,
            max_response_body_bytes: value(
                "max_response_body_bytes",
                config.limits.max_response_body_bytes,
            )?,
            max_pending_requests: value(
                "max_pending_requests",
                config.limits.max_pending_requests,
            )?,
            max_pending_bytes: value("max_pending_bytes", config.limits.max_pending_bytes)?,
            max_connections: value("max_connections", config.limits.max_connections)?,
            max_concurrent_requests: value(
                "max_concurrent_requests",
                config.limits.max_concurrent_requests,
            )?,
            request_timeout: Duration::from_millis(config.limits.request_timeout_ms),
        },
        shutdown_grace: Duration::from_millis(config.shutdown_grace_ms),
    })
}
