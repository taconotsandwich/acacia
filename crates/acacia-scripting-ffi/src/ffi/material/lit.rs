use acacia_material::{LitMaterial, MaterialStore};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource_optional, write_resource_optional};
use acacia_scripting_core::StatusCode;

use super::helpers::material_id_from_halves;

/// # Safety
///
/// `out_shininess` must be a valid writable pointer. Must not be null.
#[unsafe(no_mangle)]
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
    match read_resource_optional::<MaterialStore, _>(|store| {
        let Some(mat) = store.get::<LitMaterial>(mat_id) else {
            set_last_error("Lit material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_shininess = mat.shininess;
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
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_material_set_shininess(
    id_lo: u64,
    id_hi: u64,
    shininess: f32,
) -> StatusCode {
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match write_resource_optional::<MaterialStore, _>(|store| {
        let Some(mat) = store.get_mut::<LitMaterial>(mat_id) else {
            set_last_error("Lit material not found in store");
            return StatusCode::InternalError;
        };
        mat.shininess = shininess;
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
