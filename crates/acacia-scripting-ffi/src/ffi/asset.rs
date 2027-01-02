use acacia_core::AssetId;
use acacia_ecs::World;

use acacia_ffi_abi::{IdIn, required};
use acacia_scripting_core::assets::AssetOpError;
use acacia_scripting_core::error_buffer::{set_last_error, set_refusal};
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::{StatusCode, report};

/// A catalog read that found no such asset id.
const FFI_CATALOG_NOT_FOUND: i32 = -1;
/// The number of `AssetError` among the typed errors: `RefusalKind` in C#.
pub(super) const ASSET_REFUSAL: u8 = 9;
/// The value of `AssetError.InvalidCatalog` in C#.
pub(super) const INVALID_CATALOG: u8 = 8;
/// A call that could not be carried out at all.
pub(super) const FFI_ERROR_I32: i32 = i32::MIN;

/// Why a C asset entry point could not answer.
///
/// Either the operation itself refused, or there is no world installed on this
/// thread to run it against. The second is the FFI's own failure: the
/// thread-local world pointer belongs to the managed dispatch window, and the
/// operations in `acacia_scripting_core::assets` neither read it nor know it
/// exists.
pub(super) enum AssetCallError {
    NoWorld,
    Op(AssetOpError),
}

impl From<AssetOpError> for AssetCallError {
    fn from(error: AssetOpError) -> Self {
        AssetCallError::Op(error)
    }
}

/// The value of the C# `AssetError` member `error` is reported as.
fn refusal_code(error: &AssetOpError) -> u8 {
    match error {
        AssetOpError::NoAssetServer => 1,
        AssetOpError::InvalidHandle
        | AssetOpError::InvalidAssetOrGroupHandle
        | AssetOpError::InvalidGroupHandle
        | AssetOpError::InvalidDependencyIndex
        | AssetOpError::InvalidDependentIndex
        | AssetOpError::InvalidGroupErrorIndex => 2,
        AssetOpError::HandleReleased => 3,
        AssetOpError::AssetIdNotFound(_) | AssetOpError::AssetKeyNotFound(_) => 4,
        AssetOpError::NotLoaded(_) => 5,
        AssetOpError::Asset(_) => 6,
    }
}

/// Record a failure in the buffer managed code reads it back from.
fn record_asset_error(error: &AssetCallError) {
    match error {
        AssetCallError::NoWorld => set_last_error("no world pointer set"),
        AssetCallError::Op(error) => set_refusal(ASSET_REFUSAL, refusal_code(error), &error.to_string()),
    }
}

/// The status code a failed asset entry point answers with.
pub(super) fn asset_status(error: AssetCallError) -> StatusCode {
    record_asset_error(&error);
    match error {
        AssetCallError::NoWorld => StatusCode::InternalError,
        AssetCallError::Op(AssetOpError::NoAssetServer | AssetOpError::HandleReleased | AssetOpError::Asset(_)) => {
            StatusCode::InternalError
        }
        AssetCallError::Op(_) => StatusCode::InvalidArgument,
    }
}

/// The `i32` sentinel a failed asset entry point answers with.
///
/// A catalog read tells "no such asset id" (-1) apart from "the call itself
/// failed" (`i32::MIN`); an entry point with a single failure sentinel passes
/// that same value as `failure` and gets it back either way.
pub(super) fn asset_sentinel(error: AssetCallError, failure: i32) -> i32 {
    record_asset_error(&error);
    match error {
        AssetCallError::Op(AssetOpError::AssetIdNotFound(_)) => FFI_CATALOG_NOT_FOUND,
        _ => failure,
    }
}

/// Record a failure whose entry point answers with a sentinel of its own type.
pub(super) fn asset_failed(error: AssetCallError) {
    record_asset_error(&error);
}

/// Run an asset operation against the world the managed host installed.
pub(super) fn asset_op<T>(op: impl FnOnce(&World) -> Result<T, AssetOpError>) -> Result<T, AssetCallError> {
    match read_world(op) {
        Some(result) => result.map_err(AssetCallError::Op),
        None => Err(AssetCallError::NoWorld),
    }
}

/// Run an asset operation that changes the server itself.
pub(super) fn asset_op_mut<T>(op: impl FnOnce(&mut World) -> Result<T, AssetOpError>) -> Result<T, AssetCallError> {
    match write_world(op) {
        Some(result) => result.map_err(AssetCallError::Op),
        None => Err(AssetCallError::NoWorld),
    }
}

/// Refuse a text argument that is empty or only whitespace.
pub(super) fn non_blank<'a>(text: &'a str, subject: &str) -> Option<&'a str> {
    if text.trim().is_empty() {
        set_last_error(&format!("{subject} cannot be empty"));
        return None;
    }
    Some(text)
}

/// Read a required 16-byte asset id argument, refusing null and the nil id.
///
/// `arg` is the export's parameter name, used in the null-pointer report.
pub fn required_asset_id(asset_id: IdIn<'_>, arg: &'static str) -> Option<AssetId> {
    let bytes = match required(asset_id) {
        Ok(bytes) => bytes,
        Err(err) => {
            report(arg, err);
            return None;
        }
    };
    let uuid = uuid::Uuid::from_bytes(*bytes);
    if uuid.is_nil() {
        set_last_error("asset id cannot be empty");
        return None;
    }
    Some(AssetId::from_uuid(uuid))
}

mod catalog;
pub use catalog::{
    MATERIAL_REQUEST_TYPE_NAME, acacia_asset_add_catalog, acacia_asset_dependency_count_ref,
    acacia_asset_dependency_ref, acacia_asset_dependent_count_ref, acacia_asset_dependent_ref, acacia_asset_path_ref,
    acacia_asset_resident_count, acacia_asset_resolve_key, acacia_asset_type_compatible_ref,
    acacia_asset_type_name_ref, acacia_asset_unload_label, catalog_type_matches_type_name,
    register_material_request_matcher,
};

mod loading;
pub use loading::{acacia_asset_get_loaded_ref, acacia_asset_load, acacia_asset_load_ref, acacia_asset_reload_ref};

mod group;
pub use group::{
    acacia_asset_group_dispose, acacia_asset_group_error_count, acacia_asset_group_error_id,
    acacia_asset_group_error_message, acacia_asset_group_failed_count, acacia_asset_group_has_failed,
    acacia_asset_group_is_complete, acacia_asset_group_loaded_count, acacia_asset_group_total_count,
    acacia_asset_load_group, acacia_asset_load_label, acacia_asset_preload,
};

mod handle_ops;
pub use handle_ops::{
    acacia_asset_handle_add_ref, acacia_asset_handle_error, acacia_asset_handle_progress, acacia_asset_handle_release,
    acacia_asset_handle_state,
};

pub mod loaded;
pub use loaded::{
    acacia_animation_clip3d_duration, acacia_animation_clip3d_sample_rate, acacia_animation_clip3d_track_count,
    acacia_audio_clip_channels, acacia_audio_clip_duration, acacia_audio_clip_load_type, acacia_audio_clip_sample_rate,
    acacia_binary_asset_bytes, acacia_binary_asset_len, acacia_material_asset_base_color,
    acacia_material_asset_metallic, acacia_material_asset_roughness, acacia_material_diffusion_profile_values,
    acacia_mesh_asset_bounds, acacia_mesh_asset_index_count, acacia_mesh_asset_vertex_count, acacia_text_asset_text,
    acacia_texture_asset_format, acacia_texture_asset_height, acacia_texture_asset_mip_count,
    acacia_texture_asset_width, info, loaded_asset_info, register_loaded_asset_query,
};

#[cfg(test)]
#[path = "../tests/ffi/asset/mod.rs"]
mod tests;
