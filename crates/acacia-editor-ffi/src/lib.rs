use std::ptr;
use std::sync::{Arc, Mutex, PoisonError};

use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorSession;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostResponse};
use acacia_ffi_abi::{SyncHandleTable, guard, guard_or, last_error, utf8};
use acacia_scripting_core::StatusCode;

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
    pub const fn empty() -> Self {
        Self {
            id: 0,
            ptr: ptr::null(),
            len: 0,
        }
    }
}

/// Live editor hosts keyed by generational handle id.
static HOSTS: SyncHandleTable<Arc<Mutex<AcaciaEditorHostHandle>>> = SyncHandleTable::new();

/// Response bytes handed out and not yet freed, keyed by generational buffer id.
static RESPONSES: SyncHandleTable<Box<[u8]>> = SyncHandleTable::new();

/// Construct an editor host handle after ensuring an editor registry is
/// installed when none has been registered yet. Returns `0` if the handle table
/// is exhausted.
pub fn create_editor_host(register: impl FnOnce(&mut acacia_editor_protocol::EditorRegistry)) -> u64 {
    acacia_editor_protocol::ensure_editor_registry_with(register);
    let entry = Arc::new(Mutex::new(AcaciaEditorHostHandle {
        host: EditorHost::new(),
        session: EditorSession::new(),
    }));
    match HOSTS.insert(entry) {
        Some(id) => id,
        None => {
            last_error::set("editor host handle table is full");
            0
        }
    }
}

/// Reference every C ABI export defined in this crate so `cdylib` facades link
/// them into the dynamic library image.
pub fn retain_exports() {
    std::hint::black_box(acacia_editor_host_destroy as extern "C" fn(u64) -> StatusCode);
    std::hint::black_box(
        acacia_editor_host_dispatch_json as unsafe extern "C" fn(u64, *const u8, usize) -> AcaciaEditorHostBuffer,
    );
    std::hint::black_box(acacia_editor_host_free_buffer as extern "C" fn(u64) -> StatusCode);
}

/// Destroy an editor host handle created by `acacia_editor_host_create`.
///
/// Passing `0` returns `StatusCode::InvalidArgument`. Passing an unknown,
/// stale, or already-destroyed handle returns `StatusCode::InvalidHandle`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_editor_host_destroy(host: u64) -> StatusCode {
    guard(|| {
        if host == 0 {
            last_error::set("editor host handle is zero");
            return StatusCode::InvalidArgument;
        }
        if HOSTS.remove(host).is_some() {
            StatusCode::Ok
        } else {
            last_error::set(&format!("editor host handle {host} is not live"));
            StatusCode::InvalidHandle
        }
    })
}

/// Dispatch a JSON request against the editor host, returning a JSON response
/// buffer whose id the caller must pass to `acacia_editor_host_free_buffer`.
///
/// # Safety
///
/// When `request_len` is non-zero, `request_ptr` must point to at least
/// `request_len` readable, initialized bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_editor_host_dispatch_json(
    host: u64,
    request_ptr: *const u8,
    request_len: usize,
) -> AcaciaEditorHostBuffer {
    guard_or(AcaciaEditorHostBuffer::empty, || {
        if host == 0 {
            return error_buffer(EditorHostErrorKind::HostFailure, "The editor host handle was zero.");
        }
        let Some(handle) = HOSTS.with(host, Arc::clone) else {
            return error_buffer(
                EditorHostErrorKind::HostFailure,
                "The editor host handle is invalid or destroyed.",
            );
        };

        if request_ptr.is_null() {
            return error_buffer(
                EditorHostErrorKind::InvalidArguments,
                "The editor host request pointer was null.",
            );
        }

        // SAFETY: the caller guarantees `request_ptr` points to at least
        // `request_len` readable, initialized bytes; null returned above.
        let request_json = match unsafe { utf8(request_ptr, request_len) } {
            Ok(value) => value,
            Err(err) => {
                return error_buffer(
                    EditorHostErrorKind::InvalidArguments,
                    format!("Invalid editor host request UTF-8: {err}"),
                );
            }
        };

        let mut handle = handle.lock().unwrap_or_else(PoisonError::into_inner);
        let handle = &mut *handle;
        string_buffer(handle.host.dispatch_json(&mut handle.session, request_json))
    })
}

/// Release the response bytes behind `id`, a buffer id from
/// `acacia_editor_host_dispatch_json`. The buffer's `ptr` dangles afterwards.
///
/// Passing `0` returns `StatusCode::InvalidArgument`. Passing an unknown,
/// stale, forged, or already-freed id returns `StatusCode::InvalidHandle`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_editor_host_free_buffer(id: u64) -> StatusCode {
    guard(|| {
        if id == 0 {
            last_error::set("editor response buffer id is zero");
            return StatusCode::InvalidArgument;
        }
        if RESPONSES.remove(id).is_some() {
            StatusCode::Ok
        } else {
            last_error::set(&format!("editor response buffer id {id} is not live"));
            StatusCode::InvalidHandle
        }
    })
}

fn error_buffer(kind: EditorHostErrorKind, message: impl Into<String>) -> AcaciaEditorHostBuffer {
    string_buffer(acacia_editor_protocol::encode_response_or_fallback(
        &EditorHostResponse::error(kind, message),
    ))
}

fn string_buffer(value: String) -> AcaciaEditorHostBuffer {
    if value.is_empty() {
        return AcaciaEditorHostBuffer::empty();
    }

    let bytes = value.into_bytes().into_boxed_slice();
    let (ptr, len) = (bytes.as_ptr(), bytes.len());
    // Moving the box into the table leaves its heap bytes where they are, so
    // `ptr` stays valid until the id is freed.
    match RESPONSES.insert(bytes) {
        Some(id) => AcaciaEditorHostBuffer { id, ptr, len },
        None => AcaciaEditorHostBuffer::empty(),
    }
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
