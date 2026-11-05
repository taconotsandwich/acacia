use acacia_scripting_core::StatusCode as EngineStatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world;

use crate::{HttpError, HttpServer};

use super::http_status;

pub(super) fn with_server<R>(
    operation: impl FnOnce(&HttpServer) -> Result<R, HttpError>,
) -> Result<R, u32> {
    match read_world(|world| {
        world
            .get_resource::<HttpServer>()
            .map(|server| operation(&server))
    }) {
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

pub(super) fn map_error(error: HttpError) -> u32 {
    let code = match &error {
        HttpError::AlreadyRunning => http_status::AlreadyRunning,
        HttpError::NotRunning => http_status::NotRunning,
        HttpError::InvalidConfig(_) | HttpError::InvalidRoute(_) => {
            EngineStatusCode::InvalidArgument as u32
        }
        HttpError::DuplicateRoute | HttpError::ReservedRoute => http_status::RouteConflict,
        HttpError::Bind(_) => http_status::BindFailed,
        HttpError::Runtime(_) => http_status::Runtime,
        HttpError::Backpressure => http_status::Backpressure,
        HttpError::NoRequest => http_status::NoRequest,
        HttpError::RequestChanged => http_status::RequestChanged,
        HttpError::BufferTooSmall { .. } => http_status::BufferTooSmall,
        HttpError::InvalidResponse(_) => http_status::InvalidResponse,
        HttpError::StaleCompletion => http_status::StaleCompletion,
    };
    set_last_error(&error.to_string());
    code
}

pub(super) unsafe fn read_utf8<'a>(
    ptr: *const u8,
    len: i32,
    max_len: usize,
    name: &str,
) -> Result<&'a str, String> {
    if len <= 0 {
        return Err(format!("{name} length must be positive"));
    }
    let bytes = unsafe { read_bytes_u64(ptr, len as u64, max_len, name)? };
    std::str::from_utf8(bytes).map_err(|error| format!("{name} is not valid UTF-8: {error}"))
}

pub(super) unsafe fn read_bytes_u64<'a>(
    ptr: *const u8,
    len: u64,
    max_len: usize,
    name: &str,
) -> Result<&'a [u8], String> {
    let len = usize::try_from(len)
        .map_err(|_| format!("{name} length does not fit the current platform"))?;
    if len > max_len || len > isize::MAX as usize {
        return Err(format!("{name} length exceeds its bound"));
    }
    if len == 0 {
        return Ok(&[]);
    }
    if ptr.is_null() {
        return Err(format!("{name} pointer is null"));
    }
    Ok(unsafe { std::slice::from_raw_parts(ptr, len) })
}

pub(super) fn invalid(message: &str) -> u32 {
    set_last_error(message);
    EngineStatusCode::InvalidArgument as u32
}

pub(super) fn ok() -> u32 {
    EngineStatusCode::Ok as u32
}
