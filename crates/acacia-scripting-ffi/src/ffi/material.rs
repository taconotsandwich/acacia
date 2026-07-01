use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;

use acacia_material::{LitMaterial, MaterialStore, PbrMaterial};

#[path = "material/helpers.rs"]
mod helpers;

use helpers::{
    asset_id_from_ptr, material_base_runtime_texture, material_base_texture,
    material_id_from_halves, material_offset, material_tiling, pbr_scalar_slot, pbr_texture_slot,
    set_material_base_runtime_texture, set_material_base_texture, set_material_offset,
    set_material_tiling, set_pbr_scalar_slot, set_pbr_texture_slot, set_stylized_color_slot,
    set_stylized_scalar_slot, set_stylized_texture_slot, stylized_color_slot,
    stylized_color_slot_from_u8, stylized_scalar_slot, stylized_scalar_slot_from_u8,
    stylized_texture_slot, stylized_texture_slot_from_u8, PbrScalarSlot, PbrTextureSlot,
};

#[path = "material/create.rs"]
mod create;
pub use create::{
    acacia_material_create_lit, acacia_material_create_stylized, acacia_material_create_unlit,
};

#[path = "material/core.rs"]
mod core;
pub use core::{
    acacia_material_destroy, acacia_material_exists, acacia_material_get_alpha_mode,
    acacia_material_get_color, acacia_material_get_pipeline_kind, acacia_material_set_alpha_mode,
    acacia_material_set_color,
};

#[path = "material/base_texture.rs"]
mod base_texture;
pub use base_texture::{
    acacia_material_get_base_runtime_texture, acacia_material_get_offset,
    acacia_material_get_tiling, acacia_material_set_base_runtime_texture,
    acacia_material_set_offset, acacia_material_set_tiling,
};

/// # Safety
///
/// `out_shininess` must be a valid writable pointer. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_shininess(
    id_lo: u64,
    id_hi: u64,
    out_shininess: *mut f32,
) -> StatusCode {
    if out_shininess.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(mat) = store.get::<LitMaterial>(mat_id) else {
            set_last_error("Lit material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_shininess = mat.shininess;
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

/// # Safety
///
/// World pointer must be set.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_set_shininess(
    id_lo: u64,
    id_hi: u64,
    shininess: f32,
) -> StatusCode {
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(mat) = store.get_mut::<LitMaterial>(mat_id) else {
            set_last_error("Lit material not found in store");
            return StatusCode::InternalError;
        };
        mat.shininess = shininess;
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[path = "material/pbr.rs"]
mod pbr;
pub use pbr::*;

#[path = "material/stylized.rs"]
mod stylized;
pub use stylized::*;

/// # Safety
///
/// All output pointers must be valid and writable. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_emissive(
    id_lo: u64,
    id_hi: u64,
    out_r: *mut f32,
    out_g: *mut f32,
    out_b: *mut f32,
) -> StatusCode {
    if out_r.is_null() || out_g.is_null() || out_b.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(mat) = store.get::<PbrMaterial>(mat_id) else {
            set_last_error("PBR material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_r = mat.emissive_color[0];
            *out_g = mat.emissive_color[1];
            *out_b = mat.emissive_color[2];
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

/// # Safety
///
/// World pointer must be set.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_set_emissive(
    id_lo: u64,
    id_hi: u64,
    r: f32,
    g: f32,
    b: f32,
) -> StatusCode {
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(mat) = store.get_mut::<PbrMaterial>(mat_id) else {
            set_last_error("PBR material not found in store");
            return StatusCode::InternalError;
        };
        mat.emissive_color = [r, g, b];
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
#[path = "material/tests.rs"]
mod tests;
