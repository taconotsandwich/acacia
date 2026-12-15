use acacia_material::{LitMaterial, MaterialStore};
use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource_optional, write_resource_optional};
use acacia_scripting_core::{StatusCode, report};

use super::helpers::material_id_from_halves;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_get_shininess(id_lo: u64, id_hi: u64, out_shininess: Out<'_, f32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_shininess.is_null() {
            return report("out_shininess", ArgError::Null { len: None });
        }
        let mat_id = material_id_from_halves(id_lo, id_hi);
        match read_resource_optional::<MaterialStore, _>(|store| {
            let Some(mat) = store.get::<LitMaterial>(mat_id) else {
                set_last_error("Lit material not found in store");
                return StatusCode::InternalError;
            };
            out_shininess.write(mat.shininess);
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
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_set_shininess(id_lo: u64, id_hi: u64, shininess: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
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
    })
}
