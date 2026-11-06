use std::{ptr, slice, str};

use crate::session::EditorSession;

use super::EditorHost;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostResponse};

#[repr(C)]
pub struct AcaciaEditorHostHandle {
    host: EditorHost,
    session: EditorSession,
}

#[repr(C)]
pub struct AcaciaEditorHostBuffer {
    pub ptr: *mut u8,
    pub len: usize,
}

impl AcaciaEditorHostBuffer {
    fn empty() -> Self {
        Self {
            ptr: ptr::null_mut(),
            len: 0,
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_editor_host_create() -> *mut AcaciaEditorHostHandle {
    Box::into_raw(Box::new(AcaciaEditorHostHandle {
        host: EditorHost::new(),
        session: EditorSession::new(),
    }))
}

/// Destroy an editor host handle created by `acacia_editor_host_create`.
///
/// # Safety
///
/// `host` must be a pointer returned by `acacia_editor_host_create` that has
/// not already been destroyed. Passing null is a no-op; any other invalid
/// pointer is undefined behaviour. The pointer is dangling after this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_editor_host_destroy(host: *mut AcaciaEditorHostHandle) {
    if host.is_null() {
        return;
    }

    // SAFETY: the caller passes a pointer from `acacia_editor_host_create`
    // that has not been destroyed yet; null returned above.
    drop(unsafe { Box::from_raw(host) });
}

/// Dispatch a JSON request against the editor host, returning a JSON response
/// buffer that the caller must release with `acacia_editor_host_free_buffer`.
///
/// # Safety
///
/// `host` must be a live pointer from `acacia_editor_host_create`. When
/// `request_len` is non-zero, `request_ptr` must point to at least
/// `request_len` readable, initialized bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_editor_host_dispatch_json(
    host: *mut AcaciaEditorHostHandle,
    request_ptr: *const u8,
    request_len: usize,
) -> AcaciaEditorHostBuffer {
    if host.is_null() {
        return string_buffer(acacia_editor_protocol::encode_response_or_fallback(
            &EditorHostResponse::error(
                EditorHostErrorKind::HostFailure,
                "The editor host pointer was null.",
            ),
        ));
    }

    if request_ptr.is_null() {
        return string_buffer(acacia_editor_protocol::encode_response_or_fallback(
            &EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "The editor host request pointer was null.",
            ),
        ));
    }

    // SAFETY: the caller guarantees `request_ptr` points to at least
    // `request_len` readable, initialized bytes; null returned above.
    let request_bytes = unsafe { slice::from_raw_parts(request_ptr, request_len) };
    let request_json = match str::from_utf8(request_bytes) {
        Ok(value) => value,
        Err(err) => {
            return string_buffer(acacia_editor_protocol::encode_response_or_fallback(
                &EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    format!("Invalid editor host request UTF-8: {err}"),
                ),
            ));
        }
    };

    // SAFETY: the caller guarantees `host` is a live pointer from
    // `acacia_editor_host_create`; null returned above.
    let handle = unsafe { &mut *host };
    string_buffer(handle.host.dispatch_json(&mut handle.session, request_json))
}

/// Release a buffer previously returned by `acacia_editor_host_dispatch_json`.
///
/// # Safety
///
/// `buffer` must be a buffer returned by `acacia_editor_host_dispatch_json`
/// that has not already been freed. An empty (null-pointer) buffer is a no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_editor_host_free_buffer(buffer: AcaciaEditorHostBuffer) {
    if buffer.ptr.is_null() {
        return;
    }

    let bytes = ptr::slice_from_raw_parts_mut(buffer.ptr, buffer.len);
    // SAFETY: the caller passes a buffer from
    // `acacia_editor_host_dispatch_json` that has not been freed yet, so
    // `bytes` is the boxed slice `string_buffer` leaked; null returned above.
    drop(unsafe { Box::from_raw(bytes) });
}

fn string_buffer(value: String) -> AcaciaEditorHostBuffer {
    if value.is_empty() {
        return AcaciaEditorHostBuffer::empty();
    }

    let bytes = value.into_bytes().into_boxed_slice();
    let buffer = AcaciaEditorHostBuffer {
        ptr: bytes.as_ptr() as *mut u8,
        len: bytes.len(),
    };
    std::mem::forget(bytes);
    buffer
}
