use acacia_material::{AlphaMode, MaterialStore};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;

use super::helpers::{
    material_base_color, material_id_from_halves, pipeline_kind_to_u8, set_material_alpha_mode,
    set_material_base_color,
};

/// # Safety
///
/// All output pointers must be valid and writable. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_color(
    id_lo: u64,
    id_hi: u64,
    out_r: *mut f32,
    out_g: *mut f32,
    out_b: *mut f32,
    out_a: *mut f32,
) -> StatusCode {
    if out_r.is_null() || out_g.is_null() || out_b.is_null() || out_a.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(base_color) = material_base_color(store, mat_id) else {
            set_last_error("material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_r = base_color[0];
            *out_g = base_color[1];
            *out_b = base_color[2];
            *out_a = base_color[3];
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
pub unsafe extern "C" fn acacia_material_set_color(
    id_lo: u64,
    id_hi: u64,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> StatusCode {
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if !set_material_base_color(store, mat_id, [r, g, b, a]) {
            set_last_error("material not found in store");
            return StatusCode::InternalError;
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
/// `out_mode` and `out_cutoff` must be valid writable pointers. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_alpha_mode(
    id_lo: u64,
    id_hi: u64,
    out_mode: *mut u8,
    out_cutoff: *mut f32,
) -> StatusCode {
    if out_mode.is_null() || out_cutoff.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(info) = store.pass_info(mat_id) else {
            set_last_error("material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            match info.alpha_mode {
                AlphaMode::Opaque => {
                    *out_mode = 0;
                    *out_cutoff = 0.0;
                }
                AlphaMode::Cutoff(c) => {
                    *out_mode = 1;
                    *out_cutoff = c;
                }
                AlphaMode::Blend => {
                    *out_mode = 2;
                    *out_cutoff = 0.0;
                }
            }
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
pub unsafe extern "C" fn acacia_material_set_alpha_mode(
    id_lo: u64,
    id_hi: u64,
    mode: u8,
    cutoff: f32,
) -> StatusCode {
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
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if !set_material_alpha_mode(store, mat_id, alpha_mode) {
            set_last_error("material not found in store");
            return StatusCode::InternalError;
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

#[no_mangle]
pub extern "C" fn acacia_material_exists(id_lo: u64, id_hi: u64) -> u8 {
    let mat_id = material_id_from_halves(id_lo, id_hi);
    with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            return 0u8;
        };
        if store.contains(mat_id) {
            1u8
        } else {
            0u8
        }
    })
    .unwrap_or_default()
}

/// # Safety
///
/// `out_kind` must be a valid writable pointer. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_pipeline_kind(
    id_lo: u64,
    id_hi: u64,
    out_kind: *mut u8,
) -> StatusCode {
    if out_kind.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(info) = store.pass_info(mat_id) else {
            set_last_error("material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_kind = pipeline_kind_to_u8(info.pipeline);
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
pub unsafe extern "C" fn acacia_material_destroy(id_lo: u64, id_hi: u64) -> StatusCode {
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if store.remove(mat_id) {
            StatusCode::Ok
        } else {
            set_last_error("material not found in store");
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
