use acacia_material::{AlphaMode, MaterialStore};
use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource, read_resource_optional, write_resource_optional};
use acacia_scripting_core::{StatusCode, report};

use super::helpers::{
    material_base_color, material_id_from_halves, pipeline_kind_to_u8, set_material_alpha_mode, set_material_base_color,
};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_get_color(
    id_lo: u64,
    id_hi: u64,
    out_r: Out<'_, f32>,
    out_g: Out<'_, f32>,
    out_b: Out<'_, f32>,
    out_a: Out<'_, f32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_r.is_null() {
            return report("out_r", ArgError::Null { len: None });
        }
        if out_g.is_null() {
            return report("out_g", ArgError::Null { len: None });
        }
        if out_b.is_null() {
            return report("out_b", ArgError::Null { len: None });
        }
        if out_a.is_null() {
            return report("out_a", ArgError::Null { len: None });
        }
        let mat_id = material_id_from_halves(id_lo, id_hi);
        match read_resource_optional::<MaterialStore, _>(|store| {
            let Some(base_color) = material_base_color(store, mat_id) else {
                set_last_error("material not found in store");
                return StatusCode::InternalError;
            };
            out_r.write(base_color[0]);
            out_g.write(base_color[1]);
            out_b.write(base_color[2]);
            out_a.write(base_color[3]);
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
pub extern "C" fn acacia_material_set_color(id_lo: u64, id_hi: u64, r: f32, g: f32, b: f32, a: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let mat_id = material_id_from_halves(id_lo, id_hi);
        match write_resource_optional::<MaterialStore, _>(|store| {
            if !set_material_base_color(store, mat_id, [r, g, b, a]) {
                set_last_error("material not found in store");
                return StatusCode::InternalError;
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
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_get_alpha_mode(
    id_lo: u64,
    id_hi: u64,
    out_mode: Out<'_, u8>,
    out_cutoff: Out<'_, f32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_mode.is_null() {
            return report("out_mode", ArgError::Null { len: None });
        }
        if out_cutoff.is_null() {
            return report("out_cutoff", ArgError::Null { len: None });
        }
        let mat_id = material_id_from_halves(id_lo, id_hi);
        match read_resource_optional::<MaterialStore, _>(|store| {
            let Some(info) = store.pass_info(mat_id) else {
                set_last_error("material not found in store");
                return StatusCode::InternalError;
            };
            let (mode, cutoff) = match info.alpha_mode {
                AlphaMode::Opaque => (0, 0.0),
                AlphaMode::Cutoff(c) => (1, c),
                AlphaMode::Blend => (2, 0.0),
            };
            out_mode.write(mode);
            out_cutoff.write(cutoff);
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
pub extern "C" fn acacia_material_set_alpha_mode(id_lo: u64, id_hi: u64, mode: u8, cutoff: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let mat_id = material_id_from_halves(id_lo, id_hi);
        let alpha_mode = match mode {
            0 => AlphaMode::Opaque,
            1 => AlphaMode::Cutoff(cutoff),
            2 => AlphaMode::Blend,
            _ => {
                set_last_error("invalid alpha mode value");
                return StatusCode::InvalidArgument;
            }
        };
        match write_resource_optional::<MaterialStore, _>(|store| {
            if !set_material_alpha_mode(store, mat_id, alpha_mode) {
                set_last_error("material not found in store");
                return StatusCode::InternalError;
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
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_exists(id_lo: u64, id_hi: u64) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        let mat_id = material_id_from_halves(id_lo, id_hi);
        read_resource::<MaterialStore, _>(|store| if store.contains(mat_id) { 1u8 } else { 0u8 }).unwrap_or_default()
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_get_pipeline_kind(id_lo: u64, id_hi: u64, out_kind: Out<'_, u8>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_kind.is_null() {
            return report("out_kind", ArgError::Null { len: None });
        }

        let mat_id = material_id_from_halves(id_lo, id_hi);
        match read_resource_optional::<MaterialStore, _>(|store| {
            let Some(info) = store.pass_info(mat_id) else {
                set_last_error("material not found in store");
                return StatusCode::InternalError;
            };
            out_kind.write(pipeline_kind_to_u8(info.pipeline));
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
pub extern "C" fn acacia_material_destroy(id_lo: u64, id_hi: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let mat_id = material_id_from_halves(id_lo, id_hi);
        match write_resource_optional::<MaterialStore, _>(|store| {
            if store.remove(mat_id) {
                StatusCode::Ok
            } else {
                set_last_error("material not found in store");
                StatusCode::InternalError
            }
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
