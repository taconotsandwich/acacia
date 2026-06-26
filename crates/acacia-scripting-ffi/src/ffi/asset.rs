use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};

use dashmap::DashMap;

#[cfg(feature = "engine-package-animation-3d")]
use acacia_animation::AnimationClip3D;
#[cfg(feature = "engine-package-audio")]
use acacia_audio::{AudioClip, AudioClipLoadType};
use acacia_core::AssetId;
#[cfg(feature = "engine-package-rendering")]
use acacia_image::Image;
use acacia_loader::binary_catalog::BinaryCatalog;
use acacia_loader::catalog::GroupId;
use acacia_loader::group_handle::GroupHandle;
use acacia_loader::handle::{HandleState, UntypedHandle};
use acacia_loader::{AssetServer, BinaryAsset, TextAsset};
#[cfg(feature = "engine-package-rendering")]
use acacia_material::{LitMaterial, PbrMaterial, UnlitMaterial};
#[cfg(feature = "engine-package-rendering")]
use acacia_mesh::Mesh;
#[cfg(feature = "engine-package-rendering")]
use acacia_shader::Shader;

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

#[cfg(feature = "engine-package-audio")]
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

/// Get the byte length of a loaded `BinaryAsset`.
#[no_mangle]
pub extern "C" fn acacia_binary_asset_len(handle: u64) -> i32 {
    loaded_asset::<BinaryAsset>(handle)
        .map(|asset| asset.bytes.len() as i32)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded BinaryAsset");
            -1
        })
}

/// Copy loaded `BinaryAsset` bytes.
///
/// Returns the required byte length, or -1 if the handle is not a loaded
/// BinaryAsset.
///
/// # Safety
///
/// `out_ptr` must point to at least `out_len` writable bytes when non-null.
#[no_mangle]
pub unsafe extern "C" fn acacia_binary_asset_bytes(
    handle: u64,
    out_ptr: *mut u8,
    out_len: i32,
) -> i32 {
    if out_len < 0 {
        set_last_error("invalid output buffer length");
        return -1;
    }

    let Some(asset) = loaded_asset::<BinaryAsset>(handle) else {
        set_last_error("handle is not a loaded BinaryAsset");
        return -1;
    };

    if out_ptr.is_null() || out_len == 0 {
        return asset.bytes.len() as i32;
    }

    let copy_len = asset.bytes.len().min(out_len as usize);
    unsafe {
        std::ptr::copy_nonoverlapping(asset.bytes.as_ptr(), out_ptr, copy_len);
    }
    asset.bytes.len() as i32
}

/// Copy loaded `TextAsset` UTF-8 text.
#[no_mangle]
pub unsafe extern "C" fn acacia_text_asset_text(
    handle: u64,
    out_ptr: *mut u8,
    out_len: i32,
) -> i32 {
    let Some(asset) = loaded_asset::<TextAsset>(handle) else {
        set_last_error("handle is not a loaded TextAsset");
        return -1;
    };

    unsafe { copy_utf8(&asset.text, out_ptr, out_len) }
}

/// Width of a loaded `TextureAsset`.
#[cfg(feature = "engine-package-rendering")]
#[no_mangle]
pub extern "C" fn acacia_texture_asset_width(handle: u64) -> i32 {
    loaded_asset::<Image>(handle)
        .map(|asset| asset.width as i32)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded TextureAsset");
            -1
        })
}

/// Height of a loaded `TextureAsset`.
#[cfg(feature = "engine-package-rendering")]
#[no_mangle]
pub extern "C" fn acacia_texture_asset_height(handle: u64) -> i32 {
    loaded_asset::<Image>(handle)
        .map(|asset| asset.height as i32)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded TextureAsset");
            -1
        })
}

/// Format of a loaded `TextureAsset`: 0=Rgba8, 1=Bc7, 2=Astc4x4, 3=Etc2.
#[cfg(feature = "engine-package-rendering")]
#[no_mangle]
pub extern "C" fn acacia_texture_asset_format(handle: u64) -> i32 {
    loaded_asset::<Image>(handle)
        .map(|asset| match asset.format {
            acacia_image::ImageFormat::Rgba8 => 0,
            acacia_image::ImageFormat::Bc7 => 1,
            acacia_image::ImageFormat::Astc4x4 => 2,
            acacia_image::ImageFormat::Etc2 => 3,
        })
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded TextureAsset");
            -1
        })
}

/// Mip count of a loaded `TextureAsset`.
#[cfg(feature = "engine-package-rendering")]
#[no_mangle]
pub extern "C" fn acacia_texture_asset_mip_count(handle: u64) -> i32 {
    loaded_asset::<Image>(handle)
        .map(|asset| asset.mip_count() as i32)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded TextureAsset");
            -1
        })
}

/// Vertex count of a loaded `MeshAsset`.
#[cfg(feature = "engine-package-rendering")]
#[no_mangle]
pub extern "C" fn acacia_mesh_asset_vertex_count(handle: u64) -> i32 {
    loaded_asset::<Mesh>(handle)
        .map(|asset| asset.vertex_count() as i32)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded MeshAsset");
            -1
        })
}

/// Index count of a loaded `MeshAsset`.
#[cfg(feature = "engine-package-rendering")]
#[no_mangle]
pub extern "C" fn acacia_mesh_asset_index_count(handle: u64) -> i32 {
    loaded_asset::<Mesh>(handle)
        .map(|asset| asset.index_count() as i32)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded MeshAsset");
            -1
        })
}

/// Copy loaded `MeshAsset` bounds as min xyz followed by max xyz.
///
/// # Safety
///
/// `out_ptr` must point to at least six writable f32 values.
#[cfg(feature = "engine-package-rendering")]
#[no_mangle]
pub unsafe extern "C" fn acacia_mesh_asset_bounds(handle: u64, out_ptr: *mut f32) -> StatusCode {
    if out_ptr.is_null() {
        set_last_error("null mesh bounds output");
        return StatusCode::InvalidArgument;
    }
    let Some(asset) = loaded_asset::<Mesh>(handle) else {
        set_last_error("handle is not a loaded MeshAsset");
        return StatusCode::InvalidArgument;
    };

    let values = [
        asset.bounds.min[0],
        asset.bounds.min[1],
        asset.bounds.min[2],
        asset.bounds.max[0],
        asset.bounds.max[1],
        asset.bounds.max[2],
    ];
    unsafe {
        std::ptr::copy_nonoverlapping(values.as_ptr(), out_ptr, values.len());
    }
    StatusCode::Ok
}

#[cfg(feature = "engine-package-audio")]
#[no_mangle]
pub extern "C" fn acacia_audio_clip_duration(handle: u64) -> f64 {
    loaded_asset::<AudioClip>(handle)
        .map(|asset| asset.duration)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded AudioClipAsset");
            -1.0
        })
}

#[cfg(feature = "engine-package-audio")]
#[no_mangle]
pub extern "C" fn acacia_audio_clip_channels(handle: u64) -> i32 {
    loaded_asset::<AudioClip>(handle)
        .map(|asset| asset.channels as i32)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded AudioClipAsset");
            -1
        })
}

#[cfg(feature = "engine-package-audio")]
#[no_mangle]
pub extern "C" fn acacia_audio_clip_sample_rate(handle: u64) -> i32 {
    loaded_asset::<AudioClip>(handle)
        .map(|asset| asset.sample_rate as i32)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded AudioClipAsset");
            -1
        })
}

#[cfg(feature = "engine-package-audio")]
#[no_mangle]
pub extern "C" fn acacia_audio_clip_load_type(handle: u64) -> i32 {
    loaded_asset::<AudioClip>(handle)
        .map(|asset| match asset.load_type {
            AudioClipLoadType::Buffer => 0,
            AudioClipLoadType::Streaming => 1,
        })
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded AudioClipAsset");
            -1
        })
}

#[cfg(feature = "engine-package-rendering")]
#[no_mangle]
pub unsafe extern "C" fn acacia_shader_asset_name(
    handle: u64,
    out_ptr: *mut u8,
    out_len: i32,
) -> i32 {
    let Some(asset) = loaded_asset::<Shader>(handle) else {
        set_last_error("handle is not a loaded ShaderAsset");
        return -1;
    };

    unsafe { copy_utf8(&asset.name, out_ptr, out_len) }
}

#[cfg(feature = "engine-package-rendering")]
#[no_mangle]
pub extern "C" fn acacia_shader_asset_entry_point_count(handle: u64) -> i32 {
    loaded_asset::<Shader>(handle)
        .map(|asset| asset.entry_points.len() as i32)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded ShaderAsset");
            -1
        })
}

/// Copy loaded material base color as rgba floats.
///
/// # Safety
///
/// `out_ptr` must point to at least four writable f32 values.
#[cfg(feature = "engine-package-rendering")]
#[no_mangle]
pub unsafe extern "C" fn acacia_material_asset_base_color(
    handle: u64,
    out_ptr: *mut f32,
) -> StatusCode {
    if out_ptr.is_null() {
        set_last_error("null material color output");
        return StatusCode::InvalidArgument;
    }

    let color = if let Some(asset) = loaded_asset::<UnlitMaterial>(handle) {
        asset.base_color
    } else if let Some(asset) = loaded_asset::<LitMaterial>(handle) {
        asset.base_color
    } else if let Some(asset) = loaded_asset::<PbrMaterial>(handle) {
        asset.base_color
    } else {
        set_last_error("handle is not a loaded MaterialAsset");
        return StatusCode::InvalidArgument;
    };

    unsafe {
        std::ptr::copy_nonoverlapping(color.as_ptr(), out_ptr, color.len());
    }
    StatusCode::Ok
}

#[cfg(feature = "engine-package-rendering")]
#[no_mangle]
pub extern "C" fn acacia_material_asset_metallic(handle: u64) -> f32 {
    if let Some(asset) = loaded_asset::<PbrMaterial>(handle) {
        asset.metallic
    } else if loaded_asset::<UnlitMaterial>(handle).is_some()
        || loaded_asset::<LitMaterial>(handle).is_some()
    {
        0.0
    } else {
        set_last_error("handle is not a loaded MaterialAsset");
        -1.0
    }
}

#[cfg(feature = "engine-package-rendering")]
#[no_mangle]
pub extern "C" fn acacia_material_asset_roughness(handle: u64) -> f32 {
    if let Some(asset) = loaded_asset::<PbrMaterial>(handle) {
        asset.roughness
    } else if loaded_asset::<UnlitMaterial>(handle).is_some()
        || loaded_asset::<LitMaterial>(handle).is_some()
    {
        0.0
    } else {
        set_last_error("handle is not a loaded MaterialAsset");
        -1.0
    }
}

#[cfg(feature = "engine-package-animation-3d")]
#[no_mangle]
pub extern "C" fn acacia_animation_clip_duration(handle: u64) -> f32 {
    loaded_asset::<AnimationClip3D>(handle)
        .map(|asset| asset.duration)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded AnimationClip3D");
            -1.0
        })
}

#[cfg(feature = "engine-package-animation-3d")]
#[no_mangle]
pub extern "C" fn acacia_animation_clip_sample_rate(handle: u64) -> f32 {
    loaded_asset::<AnimationClip3D>(handle)
        .map(|asset| asset.sample_rate)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded AnimationClip3D");
            -1.0
        })
}

#[cfg(feature = "engine-package-animation-3d")]
#[no_mangle]
pub extern "C" fn acacia_animation_clip_track_count(handle: u64) -> i32 {
    loaded_asset::<AnimationClip3D>(handle)
        .map(|asset| (asset.tracks.len() + asset.morph_tracks.len()) as i32)
        .unwrap_or_else(|| {
            set_last_error("handle is not a loaded AnimationClip3D");
            -1
        })
}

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
mod tests {
    use super::*;
    use acacia_ecs::World;
    use acacia_loader::handle::{Handle, UntypedHandle};
    use acacia_loader::{HandleState, TextAsset, TextAssetLoader, TomlCatalog};
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use std::sync::{Mutex, MutexGuard};

    static WORLD_PTR_LOCK: Mutex<()> = Mutex::new(());

    struct WorldPtrTestGuard {
        _lock: MutexGuard<'static, ()>,
    }

    impl WorldPtrTestGuard {
        fn new(world: &mut World) -> Self {
            let lock = WORLD_PTR_LOCK.lock().unwrap();
            assert!(set_world_ptr(world as *mut World));
            Self { _lock: lock }
        }
    }

    impl Drop for WorldPtrTestGuard {
        fn drop(&mut self) {
            assert!(clear_world_ptr());
        }
    }

    #[test]
    fn material_request_matches_concrete_material_catalog_types_only() {
        assert!(catalog_type_matches_request(
            "acacia.material.unlit",
            "Material"
        ));
        assert!(catalog_type_matches_request(
            "acacia.material.pbr",
            "Material"
        ));
        assert!(catalog_type_matches_request(
            "acacia.material.stylized",
            "Material"
        ));
        assert!(catalog_type_matches_request("UnlitMaterial", "Material"));
        assert!(catalog_type_matches_request("LitMaterial", "Material"));
        assert!(catalog_type_matches_request("PbrMaterial", "Material"));
        assert!(catalog_type_matches_request("StylizedMaterial", "Material"));
        assert!(!catalog_type_matches_request("Material", "Material"));
        assert!(!catalog_type_matches_request("Texture", "Material"));
    }

    #[cfg(feature = "engine-package-audio")]
    fn make_loaded_audio_clip_handle(clip: AudioClip) -> u64 {
        let handle = Handle::<AudioClip>::new(AssetId::new());
        handle.set_loading();
        assert!(handle.set_loaded(clip));
        alloc_asset_handle(UntypedHandle::from_typed(&handle))
    }

    #[cfg(feature = "engine-package-rendering")]
    fn make_loaded_image_handle(image: Image) -> u64 {
        let handle = Handle::<Image>::new(AssetId::new());
        handle.set_loading();
        assert!(handle.set_loaded(image));
        alloc_asset_handle(UntypedHandle::from_typed(&handle))
    }

    #[test]
    fn asset_load_null_key_returns_invalid() {
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_load(std::ptr::null(), 0, &mut out) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[cfg(feature = "engine-package-rendering")]
    #[test]
    fn texture_asset_metadata_reports_format_and_mips() {
        let handle = make_loaded_image_handle(Image {
            width: 4,
            height: 4,
            format: acacia_image::ImageFormat::Bc7,
            data: vec![0; 16],
            mips: vec![acacia_image::ImageMip {
                width: 2,
                height: 2,
                data: vec![0; 16],
            }],
        });

        assert_eq!(acacia_texture_asset_width(handle), 4);
        assert_eq!(acacia_texture_asset_height(handle), 4);
        assert_eq!(acacia_texture_asset_format(handle), 1);
        assert_eq!(acacia_texture_asset_mip_count(handle), 2);
        assert_eq!(release_asset_handle(handle), StatusCode::Ok);
    }

    #[test]
    fn asset_load_null_out_returns_invalid() {
        let key = "test";
        let status =
            unsafe { acacia_asset_load(key.as_ptr(), key.len() as i32, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn asset_load_negative_len_returns_invalid() {
        let key = "test";
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_load(key.as_ptr(), -1, &mut out) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn asset_load_blank_key_returns_invalid() {
        let key = " ";
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_load(key.as_ptr(), key.len() as i32, &mut out) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn asset_load_no_world_returns_error() {
        let key = "textures/hero.png";
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_load(key.as_ptr(), key.len() as i32, &mut out) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[cfg(feature = "engine-package-audio")]
    #[test]
    fn audio_clip_load_type_reports_buffer() {
        let handle = make_loaded_audio_clip_handle(AudioClip::buffered(
            Arc::from([0.0f32, 0.0].as_slice()),
            48_000,
            1,
            2,
            2.0 / 48_000.0,
        ));

        assert_eq!(acacia_audio_clip_load_type(handle), 0);
    }

    #[cfg(feature = "engine-package-audio")]
    #[test]
    fn audio_clip_load_type_reports_streaming() {
        let handle = make_loaded_audio_clip_handle(AudioClip::streaming(
            std::path::PathBuf::from("music.ogg"),
            acacia_audio::AudioCodec::Vorbis,
            48_000,
            2,
            96_000,
            2.0,
        ));

        assert_eq!(acacia_audio_clip_load_type(handle), 1);
    }

    #[test]
    fn asset_load_ref_null_id_returns_invalid() {
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_load_ref(std::ptr::null(), &mut out) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn asset_load_ref_null_out_returns_invalid() {
        let bytes = [0u8; 16];
        let status = unsafe { acacia_asset_load_ref(bytes.as_ptr(), std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn asset_load_ref_empty_id_returns_invalid() {
        let bytes = [0u8; 16];
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_load_ref(bytes.as_ptr(), &mut out) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn asset_load_ref_no_world_returns_error() {
        let id = AssetId::new();
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_load_ref(id.uuid().as_bytes().as_ptr(), &mut out) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn asset_type_name_ref_null_id_returns_negative() {
        let mut buffer = [0u8; 16];
        let len = unsafe {
            acacia_asset_type_name_ref(std::ptr::null(), buffer.as_mut_ptr(), buffer.len() as i32)
        };
        assert_eq!(len, i32::MIN);
    }

    #[test]
    fn asset_type_name_ref_no_world_returns_negative() {
        let bytes = [0u8; 16];
        let mut buffer = [0u8; 16];
        let len = unsafe {
            acacia_asset_type_name_ref(bytes.as_ptr(), buffer.as_mut_ptr(), buffer.len() as i32)
        };
        assert_eq!(len, i32::MIN);
    }

    #[test]
    fn asset_type_compatible_rejects_blank_requested_type() {
        let id = AssetId::new();
        let type_name = " ";
        let result = unsafe {
            acacia_asset_type_compatible_ref(
                id.uuid().as_bytes().as_ptr(),
                type_name.as_ptr(),
                type_name.len() as i32,
            )
        };
        assert_eq!(result, -1);
    }

    #[test]
    fn asset_catalog_inspection_returns_path_dependencies_and_dependents() {
        let id = AssetId::new();
        let dependency_id = AssetId::new();
        let toml_str = format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{id}"
type_name = "TextAsset"
content_group = 1
offset = 0
compressed_size = 3
uncompressed_size = 3
dependencies = ["{dependency_id}"]
keys = ["texts/story.txt"]

[[entries]]
asset_id = "{dependency_id}"
type_name = "TextAsset"
content_group = 1
offset = 3
compressed_size = 3
uncompressed_size = 3
keys = ["texts/dependency.txt"]
"#
        );

        let mut world = World::new();
        let mut server = AssetServer::new();
        server.add_catalog(TomlCatalog::from_toml(&toml_str).unwrap());
        world.insert_resource(server);
        let _guard = WorldPtrTestGuard::new(&mut world);

        let mut path = [0u8; 64];
        let path_len = unsafe {
            acacia_asset_path_ref(
                id.uuid().as_bytes().as_ptr(),
                path.as_mut_ptr(),
                path.len() as i32,
            )
        };
        assert_eq!(path_len, "texts/story.txt".len() as i32);
        assert_eq!(
            std::str::from_utf8(&path[..path_len as usize]).unwrap(),
            "texts/story.txt"
        );

        assert_eq!(
            unsafe { acacia_asset_dependency_count_ref(id.uuid().as_bytes().as_ptr()) },
            1
        );
        let mut dependency_bytes = [0u8; 16];
        let status = unsafe {
            acacia_asset_dependency_ref(
                id.uuid().as_bytes().as_ptr(),
                0,
                dependency_bytes.as_mut_ptr(),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(dependency_bytes, *dependency_id.uuid().as_bytes());

        assert_eq!(
            unsafe { acacia_asset_dependent_count_ref(dependency_id.uuid().as_bytes().as_ptr()) },
            1
        );
        let mut dependent_bytes = [0u8; 16];
        let status = unsafe {
            acacia_asset_dependent_ref(
                dependency_id.uuid().as_bytes().as_ptr(),
                0,
                dependent_bytes.as_mut_ptr(),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(dependent_bytes, *id.uuid().as_bytes());
    }

    #[test]
    fn asset_reload_ref_updates_loaded_asset() {
        let id = AssetId::new();
        let mut world = World::new();
        let mut server = AssetServer::new();
        server.register_loader(TextAssetLoader);
        let handle = server.load_from_bytes::<TextAsset>(id, b"before");
        assert_eq!(handle.state(), HandleState::Loaded);
        world.insert_resource(server);
        let _guard = WorldPtrTestGuard::new(&mut world);

        let bytes = b"after";
        let status = unsafe {
            acacia_asset_reload_ref(
                id.uuid().as_bytes().as_ptr(),
                bytes.as_ptr(),
                bytes.len() as i32,
            )
        };
        assert_eq!(status, StatusCode::Ok);

        let server = world.resource::<AssetServer>();
        let handle = server
            .get_handle::<TextAsset>(id)
            .expect("text handle should still exist");
        assert_eq!(handle.get().unwrap().text, "after");
    }

    /// Call the resident-count FFI for a catalog type name (lives outside any
    /// world borrow so the body can mutate the server between counts).
    fn resident_count(type_name: &str) -> i32 {
        unsafe { acacia_asset_resident_count(type_name.as_ptr(), type_name.len() as i32) }
    }

    #[test]
    fn asset_resident_count_rises_on_load_and_falls_on_release() {
        let mut world = World::new();
        let mut server = AssetServer::new();
        server.register_loader(TextAssetLoader);

        // Three resident TextAssets, created as anonymous (no catalog) assets the
        // same way Mesh.Create mints script meshes: load_from_bytes records the
        // type even without a catalog entry.
        let ids: Vec<AssetId> = (0..3).map(|_| AssetId::new()).collect();
        for id in &ids {
            let handle = server.load_from_bytes::<TextAsset>(*id, b"x");
            assert_eq!(handle.state(), HandleState::Loaded);
        }
        world.insert_resource(server);
        let _guard = WorldPtrTestGuard::new(&mut world);

        // Count rose by exactly the number created.
        assert_eq!(resident_count("TextAsset"), 3);

        // Releasing one drops the resident count by one (load_records is kept in
        // lockstep with the live handle map).
        {
            let server = world.resource::<AssetServer>();
            assert!(server.release(ids[0]));
        }
        assert_eq!(resident_count("TextAsset"), 2);

        // A type with no resident assets reports zero, not an error.
        assert_eq!(resident_count("Mesh"), 0);
    }

    #[test]
    fn asset_resident_count_no_world_returns_error() {
        // No world pointer installed -> -1 (the documented failure sentinel).
        assert_eq!(resident_count("TextAsset"), -1);
    }

    #[test]
    fn asset_resident_count_rejects_null_and_empty() {
        let mut world = World::new();
        let server = AssetServer::new();
        world.insert_resource(server);
        let _guard = WorldPtrTestGuard::new(&mut world);

        assert_eq!(
            unsafe { acacia_asset_resident_count(std::ptr::null(), 0) },
            -1
        );
        assert_eq!(resident_count("   "), -1);
    }

    #[test]
    fn asset_load_label_null_returns_invalid() {
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_load_label(std::ptr::null(), 0, &mut out) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn asset_load_label_null_out_returns_invalid() {
        let label = "level_1";
        let status = unsafe {
            acacia_asset_load_label(label.as_ptr(), label.len() as i32, std::ptr::null_mut())
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn asset_load_label_negative_len_returns_invalid() {
        let label = "level_1";
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_load_label(label.as_ptr(), -1, &mut out) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn asset_load_label_blank_returns_invalid() {
        let label = " ";
        let mut out: u64 = 0;
        let status =
            unsafe { acacia_asset_load_label(label.as_ptr(), label.len() as i32, &mut out) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn asset_load_label_no_world_returns_error() {
        let label = "level_1";
        let mut out: u64 = 0;
        let status =
            unsafe { acacia_asset_load_label(label.as_ptr(), label.len() as i32, &mut out) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn handle_state_invalid_returns_invalid_sentinel() {
        let state = acacia_handle_state(99999);
        assert_eq!(state, u8::MAX);
    }

    #[test]
    fn handle_progress_invalid_returns_negative() {
        let progress = acacia_handle_progress(99999);
        assert_eq!(progress, -1.0);
    }

    #[test]
    fn handle_error_invalid_returns_negative() {
        let mut buffer = [0u8; 16];
        let len = unsafe { acacia_handle_error(99999, buffer.as_mut_ptr(), buffer.len() as i32) };
        assert_eq!(len, -1);
    }

    #[test]
    fn handle_error_negative_len_returns_negative() {
        let mut buffer = [0u8; 16];
        let len = unsafe { acacia_handle_error(99999, buffer.as_mut_ptr(), -1) };
        assert_eq!(len, -1);
    }

    #[test]
    fn binary_asset_bytes_negative_len_returns_negative() {
        let mut buffer = [0u8; 16];
        let len = unsafe { acacia_binary_asset_bytes(99999, buffer.as_mut_ptr(), -1) };
        assert_eq!(len, -1);
    }

    #[cfg(feature = "engine-package-rendering")]
    #[test]
    fn material_asset_scalars_invalid_handle_return_negative() {
        assert_eq!(acacia_material_asset_metallic(99999), -1.0);
        assert_eq!(acacia_material_asset_roughness(99999), -1.0);
    }

    #[test]
    fn handle_release_invalid_returns_error() {
        let status = acacia_handle_release(99999);
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn handle_add_ref_invalid_returns_error() {
        let status = acacia_handle_add_ref(99999);
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn group_is_complete_invalid_returns_negative() {
        let complete = acacia_group_is_complete(99999);
        assert_eq!(complete, -1);
    }

    #[test]
    fn group_has_failed_invalid_returns_negative() {
        let failed = acacia_group_has_failed(99999);
        assert_eq!(failed, -1);
    }

    #[test]
    fn group_counts_invalid_return_negative() {
        assert_eq!(acacia_group_total_count(99999), -1);
        assert_eq!(acacia_group_loaded_count(99999), -1);
        assert_eq!(acacia_group_failed_count(99999), -1);
        assert_eq!(acacia_group_error_count(99999), -1);
    }

    #[test]
    fn group_error_invalid_returns_error() {
        let mut bytes = [0u8; 16];
        let status = unsafe { acacia_group_error_id(99999, 0, bytes.as_mut_ptr()) };
        assert_eq!(status, StatusCode::InvalidArgument);

        let len =
            unsafe { acacia_group_error_message(99999, 0, bytes.as_mut_ptr(), bytes.len() as i32) };
        assert_eq!(len, -1);

        let len = unsafe { acacia_group_error_message(99999, 0, bytes.as_mut_ptr(), -1) };
        assert_eq!(len, -1);
    }

    #[test]
    fn group_dispose_invalid_returns_error() {
        let status = acacia_group_dispose(99999);
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn preload_null_label_returns_invalid() {
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_preload(std::ptr::null(), 0, &mut out) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn preload_null_out_returns_invalid() {
        let label = "level_1";
        let status = unsafe {
            acacia_asset_preload(label.as_ptr(), label.len() as i32, std::ptr::null_mut())
        };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn preload_negative_len_returns_invalid() {
        let label = "level_1";
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_preload(label.as_ptr(), -1, &mut out) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn preload_blank_label_returns_invalid() {
        let label = " ";
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_preload(label.as_ptr(), label.len() as i32, &mut out) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn preload_no_world_returns_error() {
        let label = "level_1";
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_preload(label.as_ptr(), label.len() as i32, &mut out) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn load_group_null_out_returns_invalid() {
        let status = unsafe { acacia_asset_load_group(1, std::ptr::null_mut()) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn load_group_no_world_returns_error() {
        let mut out: u64 = 0;
        let status = unsafe { acacia_asset_load_group(1, &mut out) };
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn add_catalog_null_data_returns_invalid() {
        let status = unsafe { acacia_asset_add_catalog(std::ptr::null(), 0) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn add_catalog_negative_len_returns_invalid() {
        let data = [0u8; 4];
        let status = unsafe { acacia_asset_add_catalog(data.as_ptr(), -1) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn add_catalog_empty_data_returns_invalid() {
        let data = [0u8; 1];
        let status = unsafe { acacia_asset_add_catalog(data.as_ptr(), 0) };
        assert_eq!(status, StatusCode::InvalidArgument);
    }

    #[test]
    fn unload_label_null_returns_negative() {
        let count = unsafe { acacia_asset_unload_label(std::ptr::null(), 0) };
        assert_eq!(count, -1);
    }

    #[test]
    fn unload_label_negative_len_returns_negative() {
        let label = "level_1";
        let count = unsafe { acacia_asset_unload_label(label.as_ptr(), -1) };
        assert_eq!(count, -1);
    }

    #[test]
    fn unload_label_blank_returns_negative() {
        let label = " ";
        let count = unsafe { acacia_asset_unload_label(label.as_ptr(), label.len() as i32) };
        assert_eq!(count, -1);
    }

    #[test]
    fn unload_label_no_world_returns_negative() {
        let label = "level_1";
        let count = unsafe { acacia_asset_unload_label(label.as_ptr(), label.len() as i32) };
        assert_eq!(count, -1);
    }
}
