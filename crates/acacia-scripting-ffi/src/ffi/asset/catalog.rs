use acacia_loader::binary_catalog::BinaryCatalog;
use acacia_loader::AssetServer;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;

use super::{asset_id_from_ptr, copy_utf8};

const FFI_CATALOG_NOT_FOUND: i32 = -1;
const FFI_ERROR_I32: i32 = i32::MIN;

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

pub(super) fn catalog_type_matches_request(catalog_type: &str, requested_type: &str) -> bool {
    requested_catalog_type_names(requested_type)
        .iter()
        .any(|name| *name == catalog_type)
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
