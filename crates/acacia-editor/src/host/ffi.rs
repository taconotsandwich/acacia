use std::sync::{Mutex, PoisonError};
use std::{ptr, slice, str};

use crate::session::EditorSession;

use super::EditorHost;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostResponse};
use acacia_scripting_core::abi::HandleTable;

#[repr(C)]
pub struct AcaciaEditorHostHandle {
    host: EditorHost,
    session: EditorSession,
}

/// A response from `acacia_editor_host_dispatch_json`. Rust owns the bytes
/// under `id`: `ptr` stays readable for `len` bytes until the caller passes
/// `id` to `acacia_editor_host_free_buffer`. An empty response has id `0` and
/// a null `ptr`.
#[repr(C)]
pub struct AcaciaEditorHostBuffer {
    pub id: u64,
    pub ptr: *const u8,
    pub len: usize,
}

impl AcaciaEditorHostBuffer {
    fn empty() -> Self {
        Self {
            id: 0,
            ptr: ptr::null(),
            len: 0,
        }
    }
}

/// The response bytes handed out and not yet freed, by buffer id.
static RESPONSES: Mutex<HandleTable<Box<[u8]>>> = Mutex::new(HandleTable::new());

/// Construct an editor host handle after ensuring an editor registry is
/// installed when none has been registered yet.
pub fn create_editor_host(
    register: impl FnOnce(&mut acacia_editor_protocol::EditorRegistry),
) -> *mut AcaciaEditorHostHandle {
    acacia_editor_protocol::ensure_editor_registry_with(register);
    Box::into_raw(Box::new(AcaciaEditorHostHandle {
        host: EditorHost::new(),
        session: EditorSession::new(),
    }))
}

#[cfg(test)]
pub extern "C" fn acacia_editor_host_create() -> *mut AcaciaEditorHostHandle {
    create_editor_host(crate::host::tests::package_routes::register)
}

/// Destroy an editor host handle created by `acacia_editor_host_create`.
///
/// # Safety
///
/// `host` must be a pointer returned by `acacia_editor_host_create` that has
/// not already been destroyed. Passing null is a no-op; any other invalid
/// pointer is undefined behaviour. The pointer is dangling after this call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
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
/// buffer whose id the caller must pass to `acacia_editor_host_free_buffer`.
///
/// # Safety
///
/// `host` must be a live pointer from `acacia_editor_host_create`. When
/// `request_len` is non-zero, `request_ptr` must point to at least
/// `request_len` readable, initialized bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_editor_host_dispatch_json(
    host: *mut AcaciaEditorHostHandle,
    request_ptr: *const u8,
    request_len: usize,
) -> AcaciaEditorHostBuffer {
    if host.is_null() {
        return string_buffer(acacia_editor_protocol::encode_response_or_fallback(
            &EditorHostResponse::error(EditorHostErrorKind::HostFailure, "The editor host pointer was null."),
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

/// Release the response bytes behind `id`, a buffer id from
/// `acacia_editor_host_dispatch_json`. The buffer's `ptr` dangles afterwards.
/// An id that is not live, `0` or one already freed included, is a no-op.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_editor_host_free_buffer(id: u64) {
    let freed = RESPONSES.lock().unwrap_or_else(PoisonError::into_inner).remove(id);
    drop(freed);
}

fn string_buffer(value: String) -> AcaciaEditorHostBuffer {
    if value.is_empty() {
        return AcaciaEditorHostBuffer::empty();
    }

    let bytes = value.into_bytes().into_boxed_slice();
    let (ptr, len) = (bytes.as_ptr(), bytes.len());
    // Moving the box into the table leaves its heap bytes where they are, so
    // `ptr` stays valid until the id is freed.
    match RESPONSES.lock().unwrap_or_else(PoisonError::into_inner).insert(bytes) {
        Some(id) => AcaciaEditorHostBuffer { id, ptr, len },
        None => AcaciaEditorHostBuffer::empty(),
    }
}
