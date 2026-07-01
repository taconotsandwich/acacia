use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

use dashmap::DashMap;

use acacia_core::AssetId;
use acacia_loader::binary_catalog::BinaryCatalog;
use acacia_loader::catalog::GroupId;
use acacia_loader::group_handle::GroupHandle;
use acacia_loader::handle::{HandleState, UntypedHandle};
use acacia_loader::AssetServer;

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;

pub(crate) struct FfiAssetHandle {
    handle: UntypedHandle,
    refs: AtomicU32,
}

impl FfiAssetHandle {
    pub(crate) fn new(handle: UntypedHandle) -> Self {
        handle.add_ref();
        Self {
            handle,
            refs: AtomicU32::new(1),
        }
    }

    pub(crate) fn handle(&self) -> &UntypedHandle {
        &self.handle
    }

    fn error_message(&self) -> Option<String> {
        self.handle.error().map(|error| error.to_string())
    }

    pub(crate) fn add_ref(&self) -> bool {
        if self
            .refs
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                if count == 0 {
                    None
                } else {
                    count.checked_add(1)
                }
            })
            .is_ok()
        {
            self.handle.add_ref();
            true
        } else {
            false
        }
    }

    pub(crate) fn release_ref(&self) -> Option<u32> {
        let previous = self
            .refs
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                count.checked_sub(1)
            })
            .ok()?;
        self.handle.remove_ref();
        Some(previous - 1)
    }
}

static ASSET_HANDLES: OnceLock<DashMap<u64, Arc<FfiAssetHandle>>> = OnceLock::new();
static GROUP_HANDLES: OnceLock<DashMap<u64, GroupHandle>> = OnceLock::new();
const FFI_CATALOG_NOT_FOUND: i32 = -1;
const FFI_ERROR_I32: i32 = i32::MIN;

pub(crate) fn asset_handles() -> &'static DashMap<u64, Arc<FfiAssetHandle>> {
    ASSET_HANDLES.get_or_init(DashMap::new)
}

pub(crate) fn alloc_asset_handle(handle: UntypedHandle) -> u64 {
    let ffi_handle = acacia_scripting_core::ffi::async_ops::alloc_handle();
    asset_handles().insert(ffi_handle, Arc::new(FfiAssetHandle::new(handle)));
    ffi_handle
}

pub(crate) fn release_asset_handle(handle: u64) -> StatusCode {
    let Some(entry) = asset_handles().get(&handle) else {
        set_last_error("invalid asset handle");
        return StatusCode::InvalidArgument;
    };

    let remaining = match entry.release_ref() {
        Some(count) => count,
        None => {
            set_last_error("invalid asset handle");
            return StatusCode::InvalidArgument;
        }
    };
    drop(entry);

    if remaining == 0 {
        asset_handles().remove(&handle);
    }
    StatusCode::Ok
}

fn group_handles() -> &'static DashMap<u64, GroupHandle> {
    GROUP_HANDLES.get_or_init(DashMap::new)
}

fn group_error_at(handle: u64, index: i32) -> Option<(AssetId, String)> {
    if index < 0 {
        return None;
    }

    let group = group_handles().get(&handle)?;
    group.errors().into_iter().nth(index as usize)
}

pub(crate) fn loaded_asset<T: acacia_core::Asset>(handle: u64) -> Option<Arc<T>> {
    let asset = asset_handles().get(&handle)?;
    let typed = asset.handle().typed::<T>()?;
    typed.get()
}

#[cfg(feature = "acacia-audio")]
pub(crate) fn typed_asset_handle<T: acacia_core::Asset>(
    handle: u64,
) -> Option<acacia_loader::Handle<T>> {
    let asset = asset_handles().get(&handle)?;
    asset.handle().typed::<T>()
}

unsafe fn copy_utf8(text: &str, out_ptr: *mut u8, out_len: i32) -> i32 {
    if out_len < 0 {
        set_last_error("invalid output buffer length");
        return -1;
    }

    let bytes = text.as_bytes();
    if out_ptr.is_null() || out_len == 0 {
        return bytes.len() as i32;
    }

    let copy_len = bytes.len().min(out_len as usize);
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr, copy_len);
    }
    bytes.len() as i32
}

fn requested_catalog_type_names(type_name: &str) -> &'static [&'static str] {
    match type_name {
        "BinaryAsset" => &["BinaryAsset"],
        "TextAsset" => &["TextAsset"],
        "Mesh" => &["Mesh"],
        "Texture" => &["Texture"],
        "Shader" => &["Shader"],
        "Material" => &[
            "UnlitMaterial",
            "LitMaterial",
            "PbrMaterial",
            "StylizedMaterial",
            "acacia.material.unlit",
            "acacia.material.pbr",
            "acacia.material.stylized",
        ],
        "AudioClip" => &["AudioClip"],
        "AnimationClip3D" => &["AnimationClip3D"],
        "Montage" => &["Montage"],
        "TextureAtlas" => &["TextureAtlas"],
        "Sprite" => &["Sprite"],
        "AnimationClip2D" => &["AnimationClip2D"],
        _ => &[],
    }
}

fn catalog_type_matches_request(catalog_type: &str, requested_type: &str) -> bool {
    requested_catalog_type_names(requested_type)
        .iter()
        .any(|name| *name == catalog_type)
}

unsafe fn asset_id_from_ptr(asset_id_ptr: *const u8) -> Option<AssetId> {
    if asset_id_ptr.is_null() {
        set_last_error("null asset id pointer");
        return None;
    }

    let bytes = unsafe { std::slice::from_raw_parts(asset_id_ptr, 16) };
    let uuid = uuid::Uuid::from_bytes(bytes.try_into().unwrap());
    if uuid.is_nil() {
        set_last_error("asset id cannot be empty");
        return None;
    }

    Some(AssetId::from_uuid(uuid))
}

/// Load an asset by key string. Returns a handle via `out_handle`.
///
/// # Safety
///
/// `key_ptr` must point to valid UTF-8 bytes of length `key_len`.
/// `key_len` must be non-negative.
/// `out_handle` must point to a writable `u64`.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_load(
    key_ptr: *const u8,
    key_len: i32,
    out_handle: *mut u64,
) -> StatusCode {
    if key_ptr.is_null() || key_len < 0 || out_handle.is_null() {
        set_last_error("invalid arguments");
        return StatusCode::InvalidArgument;
    }

    let key_slice = unsafe { std::slice::from_raw_parts(key_ptr, key_len as usize) };
    let key_str = match std::str::from_utf8(key_slice) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("key is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };
    if key_str.trim().is_empty() {
        set_last_error("key cannot be empty");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let server = match world.get_resource::<AssetServer>() {
            Some(s) => s,
            None => {
                set_last_error("AssetServer not found");
                return StatusCode::InternalError;
            }
        };

        match server.load_by_key_untyped(key_str) {
            Ok(handle) => {
                let ffi_handle = alloc_asset_handle(handle);
                unsafe { *out_handle = ffi_handle };
                StatusCode::Ok
            }
            Err(e) => {
                set_last_error(&format!("{e}"));
                StatusCode::InternalError
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Load an asset by stable asset ID. Returns a handle via `out_handle`.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
/// `out_handle` must point to a writable `u64`.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_load_ref(
    asset_id_ptr: *const u8,
    out_handle: *mut u64,
) -> StatusCode {
    if out_handle.is_null() {
        set_last_error("invalid arguments");
        return StatusCode::InvalidArgument;
    }

    let Some(id) = (unsafe { asset_id_from_ptr(asset_id_ptr) }) else {
        return StatusCode::InvalidArgument;
    };

    match with_world(|world| {
        let server = match world.get_resource::<AssetServer>() {
            Some(s) => s,
            None => {
                set_last_error("AssetServer not found");
                return StatusCode::InternalError;
            }
        };

        match server.load_by_id_untyped(id) {
            Ok(handle) => {
                let ffi_handle = alloc_asset_handle(handle);
                unsafe { *out_handle = ffi_handle };
                StatusCode::Ok
            }
            Err(e) => {
                set_last_error(&format!("{e}"));
                StatusCode::InternalError
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Get the catalog type name for an asset ID.
///
/// Returns the required UTF-8 byte length. If `out_ptr` is null or `out_len`
/// is zero, no bytes are written. Returns -1 when the asset ID is not in the
/// catalog, or `i32::MIN` when the call itself fails.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_type_name_ref(
    asset_id_ptr: *const u8,
    out_ptr: *mut u8,
    out_len: i32,
) -> i32 {
    if out_len < 0 {
        set_last_error("invalid output buffer length");
        return FFI_ERROR_I32;
    }

    let Some(id) = (unsafe { asset_id_from_ptr(asset_id_ptr) }) else {
        return FFI_ERROR_I32;
    };

    match with_world(|world| {
        let server = match world.get_resource::<AssetServer>() {
            Some(s) => s,
            None => {
                set_last_error("AssetServer not found");
                return FFI_ERROR_I32;
            }
        };

        let Some(type_name) = server.type_name_for_id(id) else {
            set_last_error(&format!("asset id not found: {id}"));
            return FFI_CATALOG_NOT_FOUND;
        };

        let bytes = type_name.as_bytes();
        if out_ptr.is_null() || out_len <= 0 {
            return bytes.len() as i32;
        }

        unsafe { copy_utf8(&type_name, out_ptr, out_len) }
    }) {
        Some(len) => len,
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR_I32
        }
    }
}

/// Check whether an asset ID's catalog type is compatible with a C# asset wrapper type.
///
/// Returns 1 for compatible, 0 for incompatible, and -1 when the asset ID,
/// requested type, or runtime context cannot be resolved.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
/// `type_name_ptr` must point to valid UTF-8 bytes of length `type_name_len`.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_type_compatible_ref(
    asset_id_ptr: *const u8,
    type_name_ptr: *const u8,
    type_name_len: i32,
) -> i32 {
    if type_name_ptr.is_null() || type_name_len < 0 {
        set_last_error("invalid arguments");
        return -1;
    }

    let type_bytes = unsafe { std::slice::from_raw_parts(type_name_ptr, type_name_len as usize) };
    let requested_type = match std::str::from_utf8(type_bytes) {
        Ok(value) => value,
        Err(_) => {
            set_last_error("requested asset type is not valid UTF-8");
            return -1;
        }
    };
    if requested_type.trim().is_empty() {
        set_last_error("requested asset type cannot be empty");
        return -1;
    }
    if requested_catalog_type_names(requested_type).is_empty() {
        set_last_error(&format!("unknown requested asset type: {requested_type}"));
        return -1;
    }

    let Some(id) = (unsafe { asset_id_from_ptr(asset_id_ptr) }) else {
        return FFI_ERROR_I32;
    };

    match with_world(|world| {
        let server = match world.get_resource::<AssetServer>() {
            Some(s) => s,
            None => {
                set_last_error("AssetServer not found");
                return -1;
            }
        };

        let Some(type_name) = server.type_name_for_id(id) else {
            set_last_error(&format!("asset id not found: {id}"));
            return -1;
        };

        if catalog_type_matches_request(&type_name, requested_type) {
            1
        } else {
            0
        }
    }) {
        Some(result) => result,
        None => {
            set_last_error("no world pointer set");
            -1
        }
    }
}

/// Count resident (tracked) assets of a given catalog type name.
///
/// Backs the script-facing `Assets.ResidentCount<T>()` diagnostic. Counts every
/// resident asset of the type — authored assets loaded from the catalog AND
/// anonymous assets minted by scripts (e.g. `Mesh.Create`) — so it can be used
/// to detect leaks of runtime-created assets (e.g. a chunk mesh never released).
///
/// Returns the count (>= 0), or -1 when the type name is null/empty/not valid
/// UTF-8 or the runtime world is unavailable. An unknown but well-formed type
/// name is not an error: it simply has zero resident assets and returns 0.
///
/// # Safety
///
/// `type_name_ptr` must point to valid UTF-8 bytes of length `type_name_len`.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_resident_count(
    type_name_ptr: *const u8,
    type_name_len: i32,
) -> i32 {
    if type_name_ptr.is_null() || type_name_len < 0 {
        set_last_error("invalid arguments");
        return -1;
    }

    let type_bytes = unsafe { std::slice::from_raw_parts(type_name_ptr, type_name_len as usize) };
    let requested_type = match std::str::from_utf8(type_bytes) {
        Ok(value) => value,
        Err(_) => {
            set_last_error("requested asset type is not valid UTF-8");
            return -1;
        }
    };
    if requested_type.trim().is_empty() {
        set_last_error("requested asset type cannot be empty");
        return -1;
    }

    match with_world(|world| {
        let Some(server) = world.get_resource::<AssetServer>() else {
            set_last_error("AssetServer not found");
            return -1;
        };
        server.resident_count_by_type_name(requested_type) as i32
    }) {
        Some(result) => result,
        None => {
            set_last_error("no world pointer set");
            -1
        }
    }
}

/// Get the first catalog path/key for an asset ID.
///
/// Returns the required UTF-8 byte length. If `out_ptr` is null or `out_len`
/// is zero, no bytes are written. Returns -1 when the asset ID is not in the
/// catalog, or `i32::MIN` when the call itself fails.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_path_ref(
    asset_id_ptr: *const u8,
    out_ptr: *mut u8,
    out_len: i32,
) -> i32 {
    let Some(id) = (unsafe { asset_id_from_ptr(asset_id_ptr) }) else {
        return FFI_ERROR_I32;
    };
    if out_len < 0 {
        set_last_error("invalid output buffer length");
        return FFI_ERROR_I32;
    }

    match with_world(|world| {
        let server = match world.get_resource::<AssetServer>() {
            Some(s) => s,
            None => {
                set_last_error("AssetServer not found");
                return FFI_ERROR_I32;
            }
        };

        let Some(path) = server.id_to_path(id) else {
            set_last_error(&format!("asset id not found: {id}"));
            return FFI_CATALOG_NOT_FOUND;
        };

        unsafe { copy_utf8(&path, out_ptr, out_len) }
    }) {
        Some(len) => len,
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR_I32
        }
    }
}

/// Return the number of catalog dependencies declared for an asset ID.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_dependency_count_ref(asset_id_ptr: *const u8) -> i32 {
    let Some(id) = (unsafe { asset_id_from_ptr(asset_id_ptr) }) else {
        return FFI_ERROR_I32;
    };

    match with_world(|world| {
        let server = match world.get_resource::<AssetServer>() {
            Some(s) => s,
            None => {
                set_last_error("AssetServer not found");
                return FFI_ERROR_I32;
            }
        };

        server.dependencies_of(id).len() as i32
    }) {
        Some(count) => count,
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR_I32
        }
    }
}

/// Copy one catalog dependency asset ID into a 16-byte UUID buffer.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
/// `out_asset_id_ptr` must point to at least 16 writable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_dependency_ref(
    asset_id_ptr: *const u8,
    index: i32,
    out_asset_id_ptr: *mut u8,
) -> StatusCode {
    if out_asset_id_ptr.is_null() || index < 0 {
        set_last_error("invalid arguments");
        return StatusCode::InvalidArgument;
    }
    let Some(id) = (unsafe { asset_id_from_ptr(asset_id_ptr) }) else {
        return StatusCode::InvalidArgument;
    };

    match with_world(|world| {
        let server = match world.get_resource::<AssetServer>() {
            Some(s) => s,
            None => {
                set_last_error("AssetServer not found");
                return StatusCode::InternalError;
            }
        };

        let dependencies = server.dependencies_of(id);
        let Some(dependency) = dependencies.get(index as usize) else {
            set_last_error("invalid dependency index");
            return StatusCode::InvalidArgument;
        };

        unsafe {
            std::ptr::copy_nonoverlapping(
                dependency.uuid().as_bytes().as_ptr(),
                out_asset_id_ptr,
                16,
            );
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Return the number of catalog assets that depend on an asset ID.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_dependent_count_ref(asset_id_ptr: *const u8) -> i32 {
    let Some(id) = (unsafe { asset_id_from_ptr(asset_id_ptr) }) else {
        return FFI_ERROR_I32;
    };

    match with_world(|world| {
        let server = match world.get_resource::<AssetServer>() {
            Some(s) => s,
            None => {
                set_last_error("AssetServer not found");
                return FFI_ERROR_I32;
            }
        };

        server.dependents_of(id).len() as i32
    }) {
        Some(count) => count,
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR_I32
        }
    }
}

/// Copy one dependent asset ID into a 16-byte UUID buffer.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
/// `out_asset_id_ptr` must point to at least 16 writable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_dependent_ref(
    asset_id_ptr: *const u8,
    index: i32,
    out_asset_id_ptr: *mut u8,
) -> StatusCode {
    if out_asset_id_ptr.is_null() || index < 0 {
        set_last_error("invalid arguments");
        return StatusCode::InvalidArgument;
    }
    let Some(id) = (unsafe { asset_id_from_ptr(asset_id_ptr) }) else {
        return StatusCode::InvalidArgument;
    };

    match with_world(|world| {
        let server = match world.get_resource::<AssetServer>() {
            Some(s) => s,
            None => {
                set_last_error("AssetServer not found");
                return StatusCode::InternalError;
            }
        };

        let dependents = server.dependents_of(id);
        let Some(dependent) = dependents.get(index as usize) else {
            set_last_error("invalid dependent index");
            return StatusCode::InvalidArgument;
        };

        unsafe {
            std::ptr::copy_nonoverlapping(
                dependent.uuid().as_bytes().as_ptr(),
                out_asset_id_ptr,
                16,
            );
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Reload an already tracked asset from raw bytes using its registered loader.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
/// `data_ptr` must point to `data_len` readable bytes when `data_len` is positive.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_reload_ref(
    asset_id_ptr: *const u8,
    data_ptr: *const u8,
    data_len: i32,
) -> StatusCode {
    if data_len < 0 || (data_ptr.is_null() && data_len > 0) {
        set_last_error("invalid reload data");
        return StatusCode::InvalidArgument;
    }
    let Some(id) = (unsafe { asset_id_from_ptr(asset_id_ptr) }) else {
        return StatusCode::InvalidArgument;
    };
    let data = if data_len == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(data_ptr, data_len as usize) }
    };

    match with_world(|world| {
        let server = match world.get_resource::<AssetServer>() {
            Some(s) => s,
            None => {
                set_last_error("AssetServer not found");
                return StatusCode::InternalError;
            }
        };

        match server.perform_reload(id, data) {
            Ok(()) => StatusCode::Ok,
            Err(err) => {
                set_last_error(&format!("{err}"));
                StatusCode::InternalError
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Load all assets with a label. Returns a group handle via `out_handle`.
///
/// # Safety
///
/// `label_ptr` must point to valid UTF-8 bytes of length `label_len`.
/// `label_len` must be non-negative.
/// `out_handle` must point to a writable `u64`.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_load_label(
    label_ptr: *const u8,
    label_len: i32,
    out_handle: *mut u64,
) -> StatusCode {
    if label_ptr.is_null() || label_len < 0 || out_handle.is_null() {
        set_last_error("invalid arguments");
        return StatusCode::InvalidArgument;
    }

    let label_slice = unsafe { std::slice::from_raw_parts(label_ptr, label_len as usize) };
    let label_str = match std::str::from_utf8(label_slice) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("label is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };
    if label_str.trim().is_empty() {
        set_last_error("label cannot be empty");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let server = match world.get_resource::<AssetServer>() {
            Some(s) => s,
            None => {
                set_last_error("AssetServer not found");
                return StatusCode::InternalError;
            }
        };

        let group = server.load_label(label_str);
        let ffi_handle = acacia_scripting_core::ffi::async_ops::alloc_handle();
        group_handles().insert(ffi_handle, group);
        unsafe { *out_handle = ffi_handle };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Get the loading state of an asset handle.
#[no_mangle]
pub extern "C" fn acacia_handle_state(handle: u64) -> u8 {
    match asset_handles().get(&handle) {
        Some(h) => h.handle().state() as u8,
        None => {
            set_last_error("invalid asset handle");
            u8::MAX
        }
    }
}

/// Get the loading progress of an asset or group handle (0.0 to 1.0).
#[no_mangle]
pub extern "C" fn acacia_handle_progress(handle: u64) -> f32 {
    if let Some(asset) = asset_handles().get(&handle) {
        return if asset.handle().state() == HandleState::Loaded {
            1.0
        } else {
            0.0
        };
    }

    group_handles()
        .get(&handle)
        .map(|g| g.progress())
        .unwrap_or_else(|| {
            set_last_error("invalid asset or group handle");
            -1.0
        })
}

/// Get the loading error message for an asset handle.
///
/// Returns the required UTF-8 byte length. If `out_ptr` is null or `out_len`
/// is zero, no bytes are written. Returns 0 when the handle has no error and
/// -1 when the handle is invalid.
#[no_mangle]
pub unsafe extern "C" fn acacia_handle_error(handle: u64, out_ptr: *mut u8, out_len: i32) -> i32 {
    if out_len < 0 {
        set_last_error("invalid output buffer length");
        return -1;
    }

    let Some(asset) = asset_handles().get(&handle) else {
        set_last_error("invalid asset handle");
        return -1;
    };

    let Some(message) = asset.error_message() else {
        return 0;
    };
    let bytes = message.as_bytes();
    if out_ptr.is_null() || out_len == 0 {
        return bytes.len() as i32;
    }

    let copy_len = bytes.len().min(out_len as usize);
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr, copy_len);
    }
    bytes.len() as i32
}

mod loaded;
pub use loaded::*;

/// Release an asset handle, decrementing its reference count.
#[no_mangle]
pub extern "C" fn acacia_handle_release(handle: u64) -> StatusCode {
    release_asset_handle(handle)
}

/// Add a reference to an asset handle.
#[no_mangle]
pub extern "C" fn acacia_handle_add_ref(handle: u64) -> StatusCode {
    let Some(entry) = asset_handles().get(&handle) else {
        set_last_error("invalid asset handle");
        return StatusCode::InvalidArgument;
    };

    if !entry.add_ref() {
        set_last_error("asset handle is released or reference count overflowed");
        return StatusCode::InternalError;
    }
    StatusCode::Ok
}

/// Check if all assets in a group are loaded. Returns 1 if complete.
#[no_mangle]
pub extern "C" fn acacia_group_is_complete(handle: u64) -> i32 {
    group_handles()
        .get(&handle)
        .map(|g| if g.is_complete() { 1 } else { 0 })
        .unwrap_or_else(|| {
            set_last_error("invalid asset group handle");
            -1
        })
}

/// Check if any asset in a group has failed. Returns 1 if failed.
#[no_mangle]
pub extern "C" fn acacia_group_has_failed(handle: u64) -> i32 {
    group_handles()
        .get(&handle)
        .map(|g| if g.has_failed() { 1 } else { 0 })
        .unwrap_or_else(|| {
            set_last_error("invalid asset group handle");
            -1
        })
}

/// Number of assets in a group.
#[no_mangle]
pub extern "C" fn acacia_group_total_count(handle: u64) -> i32 {
    group_handles()
        .get(&handle)
        .map(|g| g.total_count() as i32)
        .unwrap_or_else(|| {
            set_last_error("invalid asset group handle");
            -1
        })
}

/// Number of successfully loaded assets in a group.
#[no_mangle]
pub extern "C" fn acacia_group_loaded_count(handle: u64) -> i32 {
    group_handles()
        .get(&handle)
        .map(|g| g.loaded_count() as i32)
        .unwrap_or_else(|| {
            set_last_error("invalid asset group handle");
            -1
        })
}

/// Number of failed assets in a group.
#[no_mangle]
pub extern "C" fn acacia_group_failed_count(handle: u64) -> i32 {
    group_handles()
        .get(&handle)
        .map(|g| g.failed_count() as i32)
        .unwrap_or_else(|| {
            set_last_error("invalid asset group handle");
            -1
        })
}

/// Number of detailed errors currently available for a group.
#[no_mangle]
pub extern "C" fn acacia_group_error_count(handle: u64) -> i32 {
    group_handles()
        .get(&handle)
        .map(|g| g.errors().len() as i32)
        .unwrap_or_else(|| {
            set_last_error("invalid asset group handle");
            -1
        })
}

/// Copy the failed asset ID for a group error into a 16-byte UUID buffer.
///
/// # Safety
///
/// `out_asset_id_ptr` must point to at least 16 writable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_group_error_id(
    handle: u64,
    index: i32,
    out_asset_id_ptr: *mut u8,
) -> StatusCode {
    if out_asset_id_ptr.is_null() {
        set_last_error("null group error asset id output");
        return StatusCode::InvalidArgument;
    }

    let Some((id, _)) = group_error_at(handle, index) else {
        set_last_error("invalid group error index");
        return StatusCode::InvalidArgument;
    };

    unsafe {
        std::ptr::copy_nonoverlapping(id.uuid().as_bytes().as_ptr(), out_asset_id_ptr, 16);
    }
    StatusCode::Ok
}

/// Get the loading error message for a failed asset in a group.
///
/// Returns the required UTF-8 byte length. If `out_ptr` is null or `out_len`
/// is zero, no bytes are written. Returns -1 when the handle or index is
/// invalid.
#[no_mangle]
pub unsafe extern "C" fn acacia_group_error_message(
    handle: u64,
    index: i32,
    out_ptr: *mut u8,
    out_len: i32,
) -> i32 {
    if out_len < 0 {
        set_last_error("invalid output buffer length");
        return -1;
    }

    let Some((_, message)) = group_error_at(handle, index) else {
        set_last_error("invalid group error index");
        return -1;
    };

    let bytes = message.as_bytes();
    if out_ptr.is_null() || out_len == 0 {
        return bytes.len() as i32;
    }

    let copy_len = bytes.len().min(out_len as usize);
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr, copy_len);
    }
    bytes.len() as i32
}

/// Dispose a group handle, releasing all asset references.
#[no_mangle]
pub extern "C" fn acacia_group_dispose(handle: u64) -> StatusCode {
    match group_handles().remove(&handle) {
        Some(_) => StatusCode::Ok,
        None => {
            set_last_error("invalid asset group handle");
            StatusCode::InvalidArgument
        }
    }
}

/// Preload all assets matching a label at critical priority.
/// Returns a group handle via `out_handle`.
///
/// # Safety
///
/// `label_ptr` must point to valid UTF-8 bytes of length `label_len`.
/// `label_len` must be non-negative.
/// `out_handle` must point to a writable `u64`.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_preload(
    label_ptr: *const u8,
    label_len: i32,
    out_handle: *mut u64,
) -> StatusCode {
    if label_ptr.is_null() || label_len < 0 || out_handle.is_null() {
        set_last_error("invalid arguments");
        return StatusCode::InvalidArgument;
    }

    let label_slice = unsafe { std::slice::from_raw_parts(label_ptr, label_len as usize) };
    let label_str = match std::str::from_utf8(label_slice) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("label is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };
    if label_str.trim().is_empty() {
        set_last_error("label cannot be empty");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let server = match world.get_resource::<AssetServer>() {
            Some(s) => s,
            None => {
                set_last_error("AssetServer not found");
                return StatusCode::InternalError;
            }
        };

        let group = server.preload(label_str);
        let ffi_handle = acacia_scripting_core::ffi::async_ops::alloc_handle();
        group_handles().insert(ffi_handle, group);
        unsafe { *out_handle = ffi_handle };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Load all assets in a content group by group ID.
/// Returns a group handle via `out_handle`.
///
/// # Safety
///
/// `out_handle` must point to a writable `u64`.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_load_group(
    group_id: u32,
    out_handle: *mut u64,
) -> StatusCode {
    if out_handle.is_null() {
        set_last_error("invalid arguments");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let server = match world.get_resource::<AssetServer>() {
            Some(s) => s,
            None => {
                set_last_error("AssetServer not found");
                return StatusCode::InternalError;
            }
        };

        let group = server.load_group(GroupId(group_id));
        let ffi_handle = acacia_scripting_core::ffi::async_ops::alloc_handle();
        group_handles().insert(ffi_handle, group);
        unsafe { *out_handle = ffi_handle };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Add a DLC catalog from binary data to the asset server.
///
/// # Safety
///
/// `data_ptr` must point to valid bytes of length `data_len`.
/// `data_len` must be non-negative.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_add_catalog(
    data_ptr: *const u8,
    data_len: i32,
) -> StatusCode {
    if data_ptr.is_null() || data_len <= 0 {
        set_last_error("invalid arguments");
        return StatusCode::InvalidArgument;
    }

    let data_slice = unsafe { std::slice::from_raw_parts(data_ptr, data_len as usize) };

    let catalog = match BinaryCatalog::from_bytes(data_slice) {
        Ok(c) => c,
        Err(e) => {
            set_last_error(&format!("failed to deserialize catalog: {e}"));
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| match world.get_resource_mut::<AssetServer>() {
        Some(server) => {
            server.add_catalog(catalog);
            StatusCode::Ok
        }
        None => {
            set_last_error("AssetServer not found");
            StatusCode::InternalError
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Unload all cached assets matching a label. Returns the number of assets
/// unloaded, or -1 on error.
///
/// # Safety
///
/// `label_ptr` must point to valid UTF-8 bytes of length `label_len`.
/// `label_len` must be non-negative.
#[no_mangle]
pub unsafe extern "C" fn acacia_asset_unload_label(label_ptr: *const u8, label_len: i32) -> i32 {
    if label_ptr.is_null() || label_len < 0 {
        set_last_error("invalid arguments");
        return -1;
    }

    let label_slice = unsafe { std::slice::from_raw_parts(label_ptr, label_len as usize) };
    let label_str = match std::str::from_utf8(label_slice) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("label is not valid UTF-8");
            return -1;
        }
    };
    if label_str.trim().is_empty() {
        set_last_error("label cannot be empty");
        return -1;
    }

    match with_world(|world| {
        let server = match world.get_resource::<AssetServer>() {
            Some(s) => s,
            None => {
                set_last_error("AssetServer not found");
                return -1;
            }
        };

        server.unload_label(label_str) as i32
    }) {
        Some(count) => count,
        None => {
            set_last_error("no world pointer set");
            -1
        }
    }
}

#[cfg(test)]
#[path = "asset/tests.rs"]
mod tests;
