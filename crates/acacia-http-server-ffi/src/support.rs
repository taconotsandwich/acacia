use acacia_ffi_abi::ArgError;
use acacia_scripting_core::StatusCode as EngineStatusCode;
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::read_world;

use acacia_http_server::{HttpServer, HttpServerError};

use super::http_status;

pub(super) fn with_server<R>(operation: impl FnOnce(&HttpServer) -> Result<R, HttpServerError>) -> Result<R, u32> {
    match read_world(|world| world.get_resource::<HttpServer>().map(|server| operation(&server))) {
        Some(Some(Ok(value))) => Ok(value),
        Some(Some(Err(error))) => Err(map_error(error)),
        Some(None) => {
            set_last_error("HttpServer resource is not installed on the World");
            Err(http_status::HttpMissing)
        }
        None => {
            set_last_error("world pointer is unavailable or already borrowed");
            Err(http_status::WorldUnavailable)
        }
    }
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
