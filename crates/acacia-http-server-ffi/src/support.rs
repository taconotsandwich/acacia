use std::net::SocketAddr;

use acacia_app::LaunchValues;
use acacia_ffi_abi::{self as abi, ArgError, Out};
use acacia_scripting_core::StatusCode as EngineStatusCode;
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::read_world;

use acacia_http_server::{HttpServer, HttpServerError, engine};

use super::http_status;

pub(super) fn with_server<R>(operation: impl FnOnce(&HttpServer) -> Result<R, HttpServerError>) -> Result<R, u32> {
    match read_world(|world| world.get_resource::<HttpServer>().map(|server| operation(&server))) {
        Some(Some(Ok(value))) => Ok(value),
        Some(Some(Err(error))) => Err(map_error(error)),
        Some(None) => {
            set_last_error("HttpServer resource is not installed on the World");
            Err(http_status::HttpMissing)
        }
        None => Err(world_unavailable()),
    }
}

/// The address the World's `http.listen` launch value holds, or `None` when
/// the key is not set or the World has no `LaunchValues`.
pub(super) fn launch_address() -> Result<Option<SocketAddr>, u32> {
    match read_world(|world| {
        world
            .get_resource::<LaunchValues>()
            .map(|values| engine::launch_address(&values))
    }) {
        Some(Some(address)) => address.map_err(map_error),
        Some(None) => Ok(None),
        None => Err(world_unavailable()),
    }
}

pub(super) fn world_unavailable() -> u32 {
    set_last_error("world pointer is unavailable or already borrowed");
    http_status::WorldUnavailable
}

/// Copies `address` out as text once `out_required` holds its byte count. No
/// address is a count of 0. An empty output asks for the count alone.
///
/// # Safety
///
/// When `output_capacity` is above zero, `output_ptr` must point to that many
/// writable bytes.
pub(super) unsafe fn write_address(
    address: Option<SocketAddr>,
    output_ptr: *mut u8,
    output_capacity: u64,
    out_required: Out<'_, u64>,
) -> u32 {
    let text = address.map_or_else(String::new, |address| address.to_string());
    out_required.write(text.len() as u64);
    // SAFETY: the caller passes `output_ptr` as `output_capacity` writable bytes.
    let output = match unsafe { abi::out_slice(output_ptr, output_capacity) } {
        Ok(output) => output,
        Err(err) => return bad_arg("output_ptr", err),
    };
    if output.is_empty() {
        return ok();
    }
    if !abi::copy_exact(output, text.as_bytes()).is_complete() {
        set_last_error("address output buffer is too small");
        return http_status::BufferTooSmall;
    }
    ok()
}

pub(super) fn map_error(error: HttpServerError) -> u32 {
    let code = match &error {
        HttpServerError::AlreadyRunning => http_status::AlreadyRunning,
        HttpServerError::NotRunning => http_status::NotRunning,
        HttpServerError::InvalidConfig(_) | HttpServerError::InvalidRoute(_) => {
            EngineStatusCode::InvalidArgument as u32
        }
        HttpServerError::DuplicateRoute | HttpServerError::ReservedRoute => http_status::RouteConflict,
        HttpServerError::Bind(_) => http_status::BindFailed,
        HttpServerError::Runtime(_) => http_status::Runtime,
        HttpServerError::Backpressure => http_status::Backpressure,
        HttpServerError::NoRequest => http_status::NoRequest,
        HttpServerError::RequestChanged => http_status::RequestChanged,
        HttpServerError::BufferTooSmall { .. } => http_status::BufferTooSmall,
        HttpServerError::InvalidResponse(_) => http_status::InvalidResponse,
        HttpServerError::StaleCompletion => http_status::StaleCompletion,
    };
    set_last_error(&error.to_string());
    code
}

/// The element count of a buffer argument once it is within `max_len`.
///
/// It runs before the buffer is read, so an oversized length is rejected
/// without its pointer being touched.
pub(super) fn bounded_len(name: &str, len: u64, max_len: usize) -> Result<usize, u32> {
    let len = usize::try_from(len).map_err(|_| invalid(&format!("{name} length does not fit the current platform")))?;
    if len > max_len {
        return Err(invalid(&format!("{name} length exceeds its bound")));
    }
    Ok(len)
}

/// The byte count of a text argument: above zero and within `max_len`.
pub(super) fn text_len(name: &str, len: i32, max_len: usize) -> Result<usize, u32> {
    match u64::try_from(len) {
        Ok(len) if len > 0 => bounded_len(name, len, max_len),
        _ => Err(invalid(&format!("{name} length must be positive"))),
    }
}

/// Reports a rejected pointer argument with the HTTP status width.
pub(super) fn bad_arg(arg: &'static str, err: ArgError) -> u32 {
    report(arg, err) as u32
}

pub(super) fn invalid(message: &str) -> u32 {
    set_last_error(message);
    EngineStatusCode::InvalidArgument as u32
}

pub(super) fn ok() -> u32 {
    EngineStatusCode::Ok as u32
}
