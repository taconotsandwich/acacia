use acacia_ffi_abi::{self as abi, ArgError, Out};
use http::StatusCode;

use crate::response::decode_response_headers;
use acacia_http_server::{HttpResponse, HttpServerError, RequestAborted, engine};

use super::FfiHttpRequestProbe;
use super::support::{bad_arg, bounded_len, invalid, map_error, ok, with_server};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_http_server_request_probe(out_probe: Out<'_, FfiHttpRequestProbe>) -> u32 {
    acacia_ffi_abi::guard_or(
        || crate::http_status::Runtime,
        || {
            if out_probe.is_null() {
                return bad_arg("out_probe", ArgError::Null { len: None });
            }
            match with_server(|server| engine::request_probe(server)?.ok_or(HttpServerError::NoRequest)) {
                Ok(probe) => {
                    out_probe.write(FfiHttpRequestProbe {
                        generation: probe.generation,
                        request_id: probe.request_id,
                        required_bytes: probe.required_bytes as u64,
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
/// A non-null `output_ptr` must point to `output_capacity` initialized,
/// writable bytes.
pub unsafe extern "C" fn acacia_http_server_request_copy(
    generation: u64,
    request_id: u64,
    output_ptr: *mut u8,
    output_capacity: u64,
    out_written: Out<'_, u64>,
) -> u32 {
    acacia_ffi_abi::guard_or(
        || crate::http_status::Runtime,
        || {
            // A request frame is never empty, so the output is required even when
            // its capacity is zero.
            if output_ptr.is_null() {
                return bad_arg("output_ptr", ArgError::Null { len: None });
            }
            if out_written.is_null() {
                return bad_arg("out_written", ArgError::Null { len: None });
            }
            // SAFETY: C# passes `output_ptr` as a managed byte array of
            // `output_capacity` elements, so the bytes are initialized and nothing
            // else touches them during the call.
            let output = match unsafe { abi::slice_mut(output_ptr, output_capacity) } {
                Ok(output) => output,
                Err(err) => return bad_arg("output_ptr", err),
            };
            match with_server(|server| engine::copy_next_request(server, generation, request_id, output)) {
                Ok(written) => {
                    out_written.write(written as u64);
                    ok()
                }
                Err(code) => code,
            }
        },
    )
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
/// Drains up to `output_capacity` claimed-request cancellation records.
///
/// # Safety
///
/// When `output_capacity` is above zero, `output_ptr` must point to that many
/// initialized, writable `RequestAborted` elements.
pub unsafe extern "C" fn acacia_http_server_aborted_drain(
    output_ptr: *mut RequestAborted,
    output_capacity: u64,
    out_written: Out<'_, u64>,
) -> u32 {
    acacia_ffi_abi::guard_or(
        || crate::http_status::Runtime,
        || {
            if out_written.is_null() {
                return bad_arg("out_written", ArgError::Null { len: None });
            }
            // SAFETY: C# passes `output_ptr` as a managed array of `output_capacity`
            // records, so they are initialized and nothing else touches them during
            // the call.
            let output = match unsafe { abi::slice_mut(output_ptr, output_capacity) } {
                Ok(output) => output,
                Err(err) => return bad_arg("output_ptr", err),
            };
            match with_server(|server| engine::drain_aborted_requests(server, output)) {
                Ok(written) => {
                    out_written.write(written as u64);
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
/// When their lengths are above zero, `header_frame_ptr` and `body_ptr` must
/// point to that many readable bytes.
pub unsafe extern "C" fn acacia_http_server_complete(
    generation: u64,
    request_id: u64,
    status: u16,
    header_frame_ptr: *const u8,
    header_frame_len: u64,
    body_ptr: *const u8,
    body_len: u64,
) -> u32 {
    acacia_ffi_abi::guard_or(
        || crate::http_status::Runtime,
        || {
            let status = match StatusCode::from_u16(status) {
                Ok(status) => status,
                Err(error) => return invalid(&format!("invalid HTTP response status: {error}")),
            };
            let (max_header_frame_bytes, max_headers, max_body_bytes) =
                match with_server(|server| engine::completion_wire_limits(server, generation, request_id)) {
                    Ok(limits) => limits,
                    Err(code) => return code,
                };
            let header_frame_len = match bounded_len("header_frame", header_frame_len, max_header_frame_bytes) {
                Ok(len) => len,
                Err(code) => return code,
            };
            // SAFETY: C# passes `header_frame_ptr` as `header_frame_len` readable bytes.
            let header_frame = match unsafe { abi::slice(header_frame_ptr, header_frame_len) } {
                Ok(frame) => frame,
                Err(err) => return bad_arg("header_frame", err),
            };
            let body_len = match bounded_len("body", body_len, max_body_bytes) {
                Ok(len) => len,
                Err(code) => return code,
            };
            // SAFETY: C# passes `body_ptr` as `body_len` readable bytes.
            let body = match unsafe { abi::slice(body_ptr, body_len) } {
                Ok(body) => body,
                Err(err) => return bad_arg("body", err),
            };
            let headers = match decode_response_headers(header_frame, max_headers) {
                Ok(headers) => headers,
                Err(error) => return map_error(error),
            };
            let response = HttpResponse {
                status,
                headers: engine::headers_from_map(headers),
                body: body.to_vec(),
            };
            match with_server(|server| server.complete(generation, request_id, response)) {
                Ok(()) => ok(),
                Err(code) => code,
            }
        },
    )
}
