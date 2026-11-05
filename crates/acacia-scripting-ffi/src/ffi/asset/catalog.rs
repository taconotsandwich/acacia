#[cfg(feature = "acacia-rendering3d")]
use acacia_core::Asset;
use acacia_loader::binary_catalog::BinaryCatalog;
#[cfg(feature = "acacia-rendering3d")]
use acacia_material::{PbrMaterial, StylizedMaterial, UnlitMaterial};
use acacia_scripting_core::assets::{
    add_catalog, asset_path, dependency_at, dependency_count, dependent_at, dependent_count,
    id_for_key, resident_count, type_name_for_id, unload_label,
};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::StatusCode;

use super::{
    asset_id_from_ptr, asset_op, asset_op_mut, asset_sentinel, asset_status, copy_utf8,
    required_str, FFI_ERROR_I32,
};

/// The one request that is not a catalog id.
///
/// Every other managed asset class stands for exactly one engine asset type and
/// asks for it by its catalog id. A `MaterialAsset` stands for the material
/// concept, which several concrete engine types implement, so it has no id of
/// its own and is matched against each of them instead.
const MATERIAL_REQUEST: &str = "Material";

/// Every asset type the managed side may ask for, by catalog id.
///
/// Ungated on purpose: a request is recognised in every build, whether or not
/// the package that could satisfy it is compiled in.
const REQUESTED_TYPE_NAMES: &[&str] = &[
    "acacia.loader.bytes",
    "acacia.loader.text",
    "acacia.uitext.font",
    "acacia.node.nodeasset",
    "acacia.mesh.mesh",
    "acacia.light3d.probevolumedata",
    "acacia.light3d.reflectionprobedata",
    "acacia.image.texture",
    MATERIAL_REQUEST,
    "acacia.shader.shader",
    "acacia.audio.audioclip",
    "acacia.audio.audioevent",
    "acacia.audio.audiosnapshot",
    "acacia.video.videoclip",
    "acacia.animation3d.animationclip3d",
    "acacia.animation3d.montage",
    "acacia.render2d.textureatlas",
    "acacia.render2d.sprite",
    "acacia.animation2d.animationclip2d",
    "acacia.material.diffusionprofile",
];

/// Whether the managed side is allowed to ask for this type name at all.
pub(super) fn is_known_requested_type(requested_type: &str) -> bool {
    REQUESTED_TYPE_NAMES.contains(&requested_type)
}

/// Whether a catalog type name satisfies a requested type name.
///
/// Managed sends the engine's own catalog ids, so a request is answered by
/// plain equality. `MATERIAL_REQUEST` is the single exception, for the reason
/// given on that constant.
///
/// A request this build cannot satisfy - an unrecognised name, or a material
/// request with the 3D rendering package compiled out - answers `false` rather
/// than raising an error.
pub(super) fn catalog_type_matches_request(catalog_type: &str, requested_type: &str) -> bool {
    if requested_type == MATERIAL_REQUEST {
        return material_request_matches(catalog_type);
    }
    is_known_requested_type(requested_type) && catalog_type == requested_type
}

#[cfg(feature = "acacia-rendering3d")]
fn material_request_matches(catalog_type: &str) -> bool {
    catalog_type == UnlitMaterial::TYPE_NAME
        || catalog_type == PbrMaterial::TYPE_NAME
        || catalog_type == StylizedMaterial::TYPE_NAME
}

/// Without the 3D rendering package no catalog entry in this build can be a
/// material, so a material request is simply unsatisfied.
#[cfg(not(feature = "acacia-rendering3d"))]
fn material_request_matches(_catalog_type: &str) -> bool {
    false
}

/// Resolve a catalog key to an asset ID without loading its payload.
///
/// # Safety
///
/// `key_ptr` must point to `key_len` valid UTF-8 bytes.
/// `out_asset_id_ptr` must point to 16 writable UUID bytes in RFC 4122 order.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_resolve_key(
    key_ptr: *const u8,
    key_len: i32,
    out_asset_id_ptr: *mut u8,
) -> StatusCode {
    if key_ptr.is_null() || key_len < 0 || out_asset_id_ptr.is_null() {
        set_last_error("invalid asset key lookup arguments");
        return StatusCode::InvalidArgument;
    }
    let Some(key) = (unsafe { required_str(key_ptr, key_len, "asset key") }) else {
        return StatusCode::InvalidArgument;
    };
    match asset_op(|world| id_for_key(world, key)) {
        Ok(id) => {
            unsafe {
                std::ptr::copy_nonoverlapping(id.uuid().as_bytes().as_ptr(), out_asset_id_ptr, 16);
            }
            StatusCode::Ok
        }
        Err(error) => asset_status(error),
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
#[unsafe(no_mangle)]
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

    match asset_op(|world| type_name_for_id(world, id)) {
        Ok(type_name) => unsafe { copy_utf8(&type_name, out_ptr, out_len) },
        Err(error) => asset_sentinel(error, FFI_ERROR_I32),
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
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_type_compatible_ref(
    asset_id_ptr: *const u8,
    type_name_ptr: *const u8,
    type_name_len: i32,
) -> i32 {
    if type_name_ptr.is_null() || type_name_len < 0 {
        set_last_error("invalid arguments");
        return -1;
    }

    let Some(requested_type) =
        (unsafe { required_str(type_name_ptr, type_name_len, "requested asset type") })
    else {
        return -1;
    };
    if !is_known_requested_type(requested_type) {
        set_last_error(&format!("unknown requested asset type: {requested_type}"));
        return -1;
    }

    let Some(id) = (unsafe { asset_id_from_ptr(asset_id_ptr) }) else {
        return FFI_ERROR_I32;
    };

    match asset_op(|world| type_name_for_id(world, id)) {
        Ok(type_name) => i32::from(catalog_type_matches_request(&type_name, requested_type)),
        Err(error) => asset_sentinel(error, -1),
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
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_resident_count(
    type_name_ptr: *const u8,
    type_name_len: i32,
) -> i32 {
    if type_name_ptr.is_null() || type_name_len < 0 {
        set_last_error("invalid arguments");
        return -1;
    }

    let Some(requested_type) =
        (unsafe { required_str(type_name_ptr, type_name_len, "requested asset type") })
    else {
        return -1;
    };

    match asset_op(|world| resident_count(world, requested_type)) {
        Ok(count) => count as i32,
        Err(error) => asset_sentinel(error, -1),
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
#[unsafe(no_mangle)]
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

    match asset_op(|world| asset_path(world, id)) {
        Ok(path) => unsafe { copy_utf8(&path, out_ptr, out_len) },
        Err(error) => asset_sentinel(error, FFI_ERROR_I32),
    }
}

/// Return the number of catalog dependencies declared for an asset ID.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_dependency_count_ref(asset_id_ptr: *const u8) -> i32 {
    let Some(id) = (unsafe { asset_id_from_ptr(asset_id_ptr) }) else {
        return FFI_ERROR_I32;
    };

    match asset_op(|world| dependency_count(world, id)) {
        Ok(count) => count as i32,
        Err(error) => asset_sentinel(error, FFI_ERROR_I32),
    }
}

/// Copy one catalog dependency asset ID into a 16-byte UUID buffer.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
/// `out_asset_id_ptr` must point to at least 16 writable bytes.
#[unsafe(no_mangle)]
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

    match asset_op(|world| dependency_at(world, id, index as usize)) {
        Ok(dependency) => {
            unsafe {
                std::ptr::copy_nonoverlapping(
                    dependency.uuid().as_bytes().as_ptr(),
                    out_asset_id_ptr,
                    16,
                );
            }
            StatusCode::Ok
        }
        Err(error) => asset_status(error),
    }
}

/// Return the number of catalog assets that depend on an asset ID.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_dependent_count_ref(asset_id_ptr: *const u8) -> i32 {
    let Some(id) = (unsafe { asset_id_from_ptr(asset_id_ptr) }) else {
        return FFI_ERROR_I32;
    };

    match asset_op(|world| dependent_count(world, id)) {
        Ok(count) => count as i32,
        Err(error) => asset_sentinel(error, FFI_ERROR_I32),
    }
}

/// Copy one dependent asset ID into a 16-byte UUID buffer.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
/// `out_asset_id_ptr` must point to at least 16 writable bytes.
#[unsafe(no_mangle)]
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

    match asset_op(|world| dependent_at(world, id, index as usize)) {
        Ok(dependent) => {
            unsafe {
                std::ptr::copy_nonoverlapping(
                    dependent.uuid().as_bytes().as_ptr(),
                    out_asset_id_ptr,
                    16,
                );
            }
            StatusCode::Ok
        }
        Err(error) => asset_status(error),
    }
}

/// Add a DLC catalog from binary data to the asset server.
///
/// # Safety
///
/// `data_ptr` must point to valid bytes of length `data_len`.
/// `data_len` must be non-negative.
#[unsafe(no_mangle)]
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

    match asset_op_mut(|world| add_catalog(world, catalog)) {
        Ok(()) => StatusCode::Ok,
        Err(error) => asset_status(error),
    }
}

/// Unload all cached assets matching a label. Returns the number of assets
/// unloaded, or -1 on error.
///
/// # Safety
///
/// `label_ptr` must point to valid UTF-8 bytes of length `label_len`.
/// `label_len` must be non-negative.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_unload_label(label_ptr: *const u8, label_len: i32) -> i32 {
    if label_ptr.is_null() || label_len < 0 {
        set_last_error("invalid arguments");
        return -1;
    }

    let Some(label) = (unsafe { required_str(label_ptr, label_len, "label") }) else {
        return -1;
    };

    match asset_op(|world| unload_label(world, label)) {
        Ok(count) => count as i32,
        Err(error) => asset_sentinel(error, -1),
    }
}
