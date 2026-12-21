use acacia_material::{LitMaterial, MaterialStore, StylizedMaterial, UnlitMaterial};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_resource_optional;

use super::helpers::material_id_from_halves;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_create_unlit(id_lo: u64, id_hi: u64, r: f32, g: f32, b: f32, a: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let mat_id = material_id_from_halves(id_lo, id_hi);
        match write_resource_optional::<MaterialStore, _>(|store| {
            if store.contains(mat_id) {
                set_last_error("material already exists");
                return StatusCode::AlreadyExists;
            }
            store.insert(
                mat_id,
                UnlitMaterial::default().with_base_color(acacia_core::Color::new(r, g, b, a)),
            );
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
pub extern "C" fn acacia_material_create_lit(
    id_lo: u64,
    id_hi: u64,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
    shininess: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let mat_id = material_id_from_halves(id_lo, id_hi);
        match write_resource_optional::<MaterialStore, _>(|store| {
            if store.contains(mat_id) {
                set_last_error("material already exists");
                return StatusCode::AlreadyExists;
            }
            store.insert(
                mat_id,
                LitMaterial::default()
                    .with_base_color(acacia_core::Color::new(r, g, b, a))
                    .with_shininess(shininess),
            );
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
pub extern "C" fn acacia_material_create_stylized(
    id_lo: u64,
    id_hi: u64,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let mat_id = material_id_from_halves(id_lo, id_hi);
        match write_resource_optional::<MaterialStore, _>(|store| {
            if store.contains(mat_id) {
                set_last_error("material already exists");
                return StatusCode::AlreadyExists;
            }
            store.insert(
                mat_id,
                StylizedMaterial::default().with_base_color(acacia_core::Color::new(r, g, b, a)),
            );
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
