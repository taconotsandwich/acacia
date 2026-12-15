use acacia_loader::binary_catalog::BinaryCatalog;
use acacia_scripting_core::abi::{ArgError, IdIn, IdOut, copy_truncating, query_out_slice, slice, utf8};
use acacia_scripting_core::assets::{
    add_catalog, asset_path, dependency_at, dependency_count, dependent_at, dependent_count, id_for_key,
    resident_count, type_name_for_id, unload_label,
};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};

use super::{FFI_ERROR_I32, asset_op, asset_op_mut, asset_sentinel, asset_status, non_blank, required_asset_id};

/// The one request that is not a catalog id.
///
/// Every other managed asset class stands for exactly one engine asset type and
/// asks for it by its catalog id. A `MaterialAsset` stands for the material
/// concept, which several concrete engine types implement, so it has no id of
/// its own and is matched against each of them instead.
const MATERIAL_REQUEST: &str = "Material";

type MaterialRequestMatcher = fn(&str) -> bool;

static MATERIAL_REQUEST_MATCHERS: crate::package_hooks::Registry<MaterialRequestMatcher> =
    crate::package_hooks::Registry::new();

/// Register the concrete catalog types a package exposes as materials.
pub fn register_material_request_matcher<Owner: 'static>(matcher: MaterialRequestMatcher) {
    MATERIAL_REQUEST_MATCHERS.register::<Owner>(matcher);
}

/// Every asset type the managed side may ask for, by catalog id.
///
/// Ungated on purpose: a request is recognised in every build, whether or not
/// the package that could satisfy it is compiled in. The managed engine tests
/// ask for every id `Assets` registers a wrapper under, so a wrapper whose id
/// is missing here fails them.
const REQUESTED_TYPE_NAMES: &[&str] = &[
    "acacia.loader.bytes",
    "acacia.loader.text",
    "acacia.uitext.font",
    "acacia.node.nodeasset",
    "acacia.mesh.mesh",
    "acacia.light3d.lightmapdata",
    "acacia.light3d.probevolumedata",
    "acacia.light3d.reflectionprobedata",
    "acacia.image.texture",
    MATERIAL_REQUEST,
    "acacia.shader.shader",
    "acacia.audio.audioclip",
    "acacia.audio.audioevent",
    "acacia.audio.audiosnapshot",
    "acacia.audio.audiosurfacematerial",
    "acacia.audio.sourcegraph",
    "acacia.audio.audiolanguagevariants",
    "acacia.video.videoclip",
    "acacia.animation3d.animationclip3d",
    "acacia.animation3d.montage",
    "acacia.animation3d.morphtargetdata",
    "acacia.render2d.textureatlas",
    "acacia.render2d.sprite",
    "acacia.animation2d.spriteanimationclip",
    "acacia.material.diffusionprofile",
    "acacia.zone.zoneprofile",
    "acacia.graphview.graphview",
    "acacia.uicore.cascadingstylesheets",
    "acacia.uicore.compileduidocument",
    "acacia.animation3d.animationgraph",
    "acacia.animation3d.skeleton",
    "acacia.animation3d.bonemask",
    "acacia.animation3d.mirrormapping",
    "acacia.animation3d.motiondatabase",
    "acacia.animation3d.parameterlayout",
    "acacia.animation3d.skin",
    "acacia.animation3d.retargetmap",
    "acacia.terrain.shapeprofile",
    "acacia.terrain.terraindata",
    "acacia.terrain.tiledata",
    "acacia.tilemap.animationclip",
    "acacia.tilemap.tiledata",
    "acacia.tilemap.tileset",
    "acacia.tilemap.tileset3d",
    "acacia.tilemap.tiledata3d",
    "acacia.vfx.particleeffect",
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
/// request without a registered package matcher - answers `false` rather than
/// raising an error.
pub(super) fn catalog_type_matches_request(catalog_type: &str, requested_type: &str) -> bool {
    if requested_type == MATERIAL_REQUEST {
        return material_request_matches(catalog_type);
    }
    is_known_requested_type(requested_type) && catalog_type == requested_type
}

fn material_request_matches(catalog_type: &str) -> bool {
    MATERIAL_REQUEST_MATCHERS
        .callbacks()
        .into_iter()
        .any(|matcher| matcher(catalog_type))
}

/// Resolve a catalog key to an asset ID without loading its payload.
///
/// # Safety
///
/// `key_ptr` points to `key_len` readable UTF-8 bytes, or `key_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_resolve_key(
    key_ptr: *const u8,
    key_len: i32,
    out_asset_id_ptr: IdOut<'_>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `key_ptr` as `key_len` readable UTF-8 bytes.
        let key = match unsafe { utf8(key_ptr, key_len) } {
            Ok(key) => key,
            Err(err) => return report("key_ptr", err),
        };
        if out_asset_id_ptr.is_null() {
            return report("out_asset_id_ptr", ArgError::Null { len: None });
        }
        let Some(key) = non_blank(key, "asset key") else {
            return StatusCode::InvalidArgument;
        };
        match asset_op(|world| id_for_key(world, key)) {
            Ok(id) => {
                out_asset_id_ptr.write(*id.uuid().as_bytes());
                StatusCode::Ok
            }
            Err(error) => asset_status(error),
        }
    })
}

/// Get the catalog type name for an asset ID.
///
/// Returns the required UTF-8 byte length. If `out_ptr` is null or `out_len`
/// is zero, no bytes are written. Returns -1 when the asset ID is not in the
/// catalog, or `i32::MIN` when the call itself fails.
///
/// # Safety
///
/// `out_ptr` is null or points to `out_len` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_type_name_ref(asset_id_ptr: IdIn<'_>, out_ptr: *mut u8, out_len: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out_ptr` as `out_len` writable bytes, or null to query the length.
        let out = match unsafe { query_out_slice(out_ptr, out_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_ptr", err);
                return FFI_ERROR_I32;
            }
        };

        let Some(id) = required_asset_id(asset_id_ptr, "asset_id_ptr") else {
            return FFI_ERROR_I32;
        };

        match asset_op(|world| type_name_for_id(world, id)) {
            Ok(type_name) => copy_truncating(out, type_name.as_bytes()).required as i32,
            Err(error) => asset_sentinel(error, FFI_ERROR_I32),
        }
    })
}

/// Check whether an asset ID's catalog type is compatible with a C# asset wrapper type.
///
/// Returns 1 for compatible, 0 for incompatible, and -1 when the asset ID,
/// requested type, or runtime context cannot be resolved.
///
/// # Safety
///
/// `type_name_ptr` points to `type_name_len` readable UTF-8 bytes, or
/// `type_name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_type_compatible_ref(
    asset_id_ptr: IdIn<'_>,
    type_name_ptr: *const u8,
    type_name_len: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `type_name_ptr` as `type_name_len` readable UTF-8 bytes.
        let requested_type = match unsafe { utf8(type_name_ptr, type_name_len) } {
            Ok(text) => text,
            Err(err) => {
                report("type_name_ptr", err);
                return -1;
            }
        };
        let Some(requested_type) = non_blank(requested_type, "requested asset type") else {
            return -1;
        };
        if !is_known_requested_type(requested_type) {
            set_last_error(&format!("unknown requested asset type: {requested_type}"));
            return -1;
        }

        let Some(id) = required_asset_id(asset_id_ptr, "asset_id_ptr") else {
            return FFI_ERROR_I32;
        };

        match asset_op(|world| type_name_for_id(world, id)) {
            Ok(type_name) => i32::from(catalog_type_matches_request(&type_name, requested_type)),
            Err(error) => asset_sentinel(error, -1),
        }
    })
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
/// `type_name_ptr` points to `type_name_len` readable UTF-8 bytes, or
/// `type_name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_resident_count(type_name_ptr: *const u8, type_name_len: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `type_name_ptr` as `type_name_len` readable UTF-8 bytes.
        let requested_type = match unsafe { utf8(type_name_ptr, type_name_len) } {
            Ok(text) => text,
            Err(err) => {
                report("type_name_ptr", err);
                return -1;
            }
        };
        let Some(requested_type) = non_blank(requested_type, "requested asset type") else {
            return -1;
        };

        match asset_op(|world| resident_count(world, requested_type)) {
            Ok(count) => count as i32,
            Err(error) => asset_sentinel(error, -1),
        }
    })
}

/// Get the first catalog path/key for an asset ID.
///
/// Returns the required UTF-8 byte length. If `out_ptr` is null or `out_len`
/// is zero, no bytes are written. Returns -1 when the asset ID is not in the
/// catalog, or `i32::MIN` when the call itself fails.
///
/// # Safety
///
/// `out_ptr` is null or points to `out_len` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_path_ref(asset_id_ptr: IdIn<'_>, out_ptr: *mut u8, out_len: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        let Some(id) = required_asset_id(asset_id_ptr, "asset_id_ptr") else {
            return FFI_ERROR_I32;
        };
        // SAFETY: C# passes `out_ptr` as `out_len` writable bytes, or null to query the length.
        let out = match unsafe { query_out_slice(out_ptr, out_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_ptr", err);
                return FFI_ERROR_I32;
            }
        };

        match asset_op(|world| asset_path(world, id)) {
            Ok(path) => copy_truncating(out, path.as_bytes()).required as i32,
            Err(error) => asset_sentinel(error, FFI_ERROR_I32),
        }
    })
}

/// Return the number of catalog dependencies declared for an asset ID.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_asset_dependency_count_ref(asset_id_ptr: IdIn<'_>) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        let Some(id) = required_asset_id(asset_id_ptr, "asset_id_ptr") else {
            return FFI_ERROR_I32;
        };

        match asset_op(|world| dependency_count(world, id)) {
            Ok(count) => count as i32,
            Err(error) => asset_sentinel(error, FFI_ERROR_I32),
        }
    })
}

/// Copy one catalog dependency asset ID into a 16-byte UUID buffer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_asset_dependency_ref(
    asset_id_ptr: IdIn<'_>,
    index: i32,
    out_asset_id_ptr: IdOut<'_>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_asset_id_ptr.is_null() {
            return report("out_asset_id_ptr", ArgError::Null { len: None });
        }
        if index < 0 {
            set_last_error("invalid arguments");
            return StatusCode::InvalidArgument;
        }
        let Some(id) = required_asset_id(asset_id_ptr, "asset_id_ptr") else {
            return StatusCode::InvalidArgument;
        };

        match asset_op(|world| dependency_at(world, id, index as usize)) {
            Ok(dependency) => {
                out_asset_id_ptr.write(*dependency.uuid().as_bytes());
                StatusCode::Ok
            }
            Err(error) => asset_status(error),
        }
    })
}

/// Return the number of catalog assets that depend on an asset ID.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_asset_dependent_count_ref(asset_id_ptr: IdIn<'_>) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        let Some(id) = required_asset_id(asset_id_ptr, "asset_id_ptr") else {
            return FFI_ERROR_I32;
        };

        match asset_op(|world| dependent_count(world, id)) {
            Ok(count) => count as i32,
            Err(error) => asset_sentinel(error, FFI_ERROR_I32),
        }
    })
}

/// Copy one dependent asset ID into a 16-byte UUID buffer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_asset_dependent_ref(
    asset_id_ptr: IdIn<'_>,
    index: i32,
    out_asset_id_ptr: IdOut<'_>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_asset_id_ptr.is_null() {
            return report("out_asset_id_ptr", ArgError::Null { len: None });
        }
        if index < 0 {
            set_last_error("invalid arguments");
            return StatusCode::InvalidArgument;
        }
        let Some(id) = required_asset_id(asset_id_ptr, "asset_id_ptr") else {
            return StatusCode::InvalidArgument;
        };

        match asset_op(|world| dependent_at(world, id, index as usize)) {
            Ok(dependent) => {
                out_asset_id_ptr.write(*dependent.uuid().as_bytes());
                StatusCode::Ok
            }
            Err(error) => asset_status(error),
        }
    })
}

/// Add a DLC catalog from binary data to the asset server.
///
/// # Safety
///
/// `data_ptr` points to `data_len` readable bytes, or `data_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_add_catalog(data_ptr: *const u8, data_len: i32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `data_ptr` as `data_len` readable catalog bytes.
        let data = match unsafe { slice(data_ptr, data_len) } {
            Ok(data) => data,
            Err(err) => return report("data_ptr", err),
        };
        if data.is_empty() {
            set_last_error("invalid arguments");
            return StatusCode::InvalidArgument;
        }

        let catalog = match BinaryCatalog::from_bytes(data) {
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
    })
}

/// Unload all cached assets matching a label. Returns the number of assets
/// unloaded, or -1 on error.
///
/// # Safety
///
/// `label_ptr` points to `label_len` readable UTF-8 bytes, or `label_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_asset_unload_label(label_ptr: *const u8, label_len: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `label_ptr` as `label_len` readable UTF-8 bytes.
        let label = match unsafe { utf8(label_ptr, label_len) } {
            Ok(label) => label,
            Err(err) => {
                report("label_ptr", err);
                return -1;
            }
        };
        let Some(label) = non_blank(label, "label") else {
            return -1;
        };

        match asset_op(|world| unload_label(world, label)) {
            Ok(count) => count as i32,
            Err(error) => asset_sentinel(error, -1),
        }
    })
}
