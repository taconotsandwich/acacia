use acacia_material::{MaterialStore, PbrMaterial};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource_optional, write_resource_optional};
use acacia_scripting_core::StatusCode;

use super::helpers::material_id_from_halves;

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
    match read_resource_optional::<MaterialStore, _>(|store| {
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
        Some(Some(status)) => status,
        Some(None) => {
            set_last_error("MaterialStore resource not found");
            StatusCode::InternalError
        }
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
    match write_resource_optional::<MaterialStore, _>(|store| {
        let Some(mat) = store.get_mut::<PbrMaterial>(mat_id) else {
            set_last_error("PBR material not found in store");
            return StatusCode::InternalError;
        };
        mat.emissive_color = [r, g, b];
        StatusCode::Ok
    }) {
        Some(Some(status)) => status,
        Some(None) => {
            set_last_error("MaterialStore resource not found");
            StatusCode::InternalError
        }
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
