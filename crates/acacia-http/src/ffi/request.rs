use bytes::Bytes;
use http::StatusCode;

use crate::wire::decode_response_headers;
use crate::{HttpError, HttpResponse};

use super::support::{invalid, map_error, ok, read_bytes_u64, with_server};
use super::{FfiHttpRequestAborted, FfiHttpRequestProbe};

#[unsafe(no_mangle)]
/// # Safety
///
/// `out_probe` must point to writable `FfiHttpRequestProbe` storage.
pub unsafe extern "C" fn acacia_http_server_request_probe(
    out_probe: *mut FfiHttpRequestProbe,
) -> u32 {
    if out_probe.is_null() {
        return invalid("out_probe is null");
    }
    match with_server(|server| server.request_probe()?.ok_or(HttpError::NoRequest)) {
        Ok(probe) => {
            unsafe {
                *out_probe = FfiHttpRequestProbe {
                    generation: probe.generation,
                    request_id: probe.request_id,
                    required_bytes: probe.required_bytes as u64,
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
/// `output_ptr` must point to a writable region of `output_capacity` bytes and
/// `out_written` must point to writable `u64` storage.
pub unsafe extern "C" fn acacia_http_server_request_copy(
    generation: u64,
    request_id: u64,
    output_ptr: *mut u8,
    output_capacity: u64,
    out_written: *mut u64,
) -> u32 {
    if output_ptr.is_null() || out_written.is_null() {
        return invalid("output_ptr and out_written must be non-null");
    }
    let capacity = match usize::try_from(output_capacity) {
        Ok(capacity) if capacity <= isize::MAX as usize => capacity,
        _ => return invalid("output_capacity does not fit the current platform"),
    };
    let output = unsafe { std::slice::from_raw_parts_mut(output_ptr, capacity) };
    match with_server(|server| server.copy_next_request(generation, request_id, output)) {
        Ok(written) => {
            unsafe { *out_written = written as u64 };
            ok()
        }
        Err(code) => code,
    }
}

#[unsafe(no_mangle)]
/// Drains up to `output_capacity` claimed-request cancellation records.
///
/// # Safety
///
/// `out_written` must point to writable `u64` storage. When
/// `output_capacity` is non-zero, `output_ptr` must point to a writable,
/// properly aligned region containing that many `FfiHttpRequestAborted`
/// elements.
pub unsafe extern "C" fn acacia_http_server_aborted_drain(
    output_ptr: *mut FfiHttpRequestAborted,
    output_capacity: u64,
    out_written: *mut u64,
) -> u32 {
    if out_written.is_null() {
        return invalid("out_written is null");
    }
    let capacity = match usize::try_from(output_capacity) {
        Ok(capacity)
            if capacity <= (isize::MAX as usize) / std::mem::size_of::<FfiHttpRequestAborted>() =>
        {
            capacity
        }
        _ => return invalid("output_capacity does not fit the current platform"),
    };
    if capacity != 0 && output_ptr.is_null() {
        return invalid("output_ptr is null with non-zero capacity");
    }
    let output = if capacity == 0 {
        &mut []
    } else {
        unsafe { std::slice::from_raw_parts_mut(output_ptr, capacity) }
    };
    match with_server(|server| server.drain_aborted_requests(output)) {
        Ok(written) => {
            unsafe { *out_written = written as u64 };
            ok()
        }
        Err(code) => code,
    }
}

#[unsafe(no_mangle)]
/// # Safety
///
/// Header and body pointers must remain readable for their declared lengths.
pub unsafe extern "C" fn acacia_http_server_complete(
    generation: u64,
    request_id: u64,
    status: u16,
    header_frame_ptr: *const u8,
    header_frame_len: u64,
    body_ptr: *const u8,
    body_len: u64,
) -> u32 {
    let status = match StatusCode::from_u16(status) {
        Ok(status) => status,
        Err(error) => return invalid(&format!("invalid HTTP response status: {error}")),
    };
    let (max_header_frame_bytes, max_headers, max_body_bytes) =
        match with_server(|server| server.completion_wire_limits(generation, request_id)) {
            Ok(limits) => limits,
            Err(code) => return code,
        };
    // SAFETY: the caller guarantees `header_frame_ptr` is readable for
    // `header_frame_len` bytes.
    let header_frame = unsafe {
        read_bytes_u64(
            header_frame_ptr,
            header_frame_len,
            max_header_frame_bytes,
            "header_frame",
        )
    };
    let header_frame = match header_frame {
        Ok(frame) => frame,
        Err(message) => return invalid(&message),
    };
    // SAFETY: the caller guarantees `body_ptr` is readable for `body_len`
    // bytes.
    let body = unsafe { read_bytes_u64(body_ptr, body_len, max_body_bytes, "body") };
    let body = match body {
        Ok(body) => body,
        Err(message) => return invalid(&message),
    };
    let headers = match decode_response_headers(header_frame, max_headers) {
        Ok(headers) => headers,
        Err(error) => return map_error(error),
    };
    let response = HttpResponse {
        status,
        headers,
        body: Bytes::copy_from_slice(body),
    };
    match with_server(|server| server.complete(generation, request_id, response)) {
        Ok(()) => ok(),
        Err(code) => code,
    }
}
