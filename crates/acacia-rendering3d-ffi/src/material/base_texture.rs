use super::*;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_get_tiling(
    id_lo: u64,
    id_hi: u64,
    out_x: Out<'_, f32>,
    out_y: Out<'_, f32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_x.is_null() {
            return report("out_x", ArgError::Null { len: None });
        }
        if out_y.is_null() {
            return report("out_y", ArgError::Null { len: None });
        }
        let mat_id = material_id_from_halves(id_lo, id_hi);
        match read_resource_optional::<MaterialStore, _>(|store| {
            let Some(tiling) = material_tiling(store, mat_id) else {
                set_last_error("material not found in store");
                return StatusCode::InternalError;
            };
            out_x.write(tiling[0]);
            out_y.write(tiling[1]);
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
pub extern "C" fn acacia_material_set_tiling(id_lo: u64, id_hi: u64, x: f32, y: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let mat_id = material_id_from_halves(id_lo, id_hi);
        match write_resource_optional::<MaterialStore, _>(|store| {
            if !set_material_tiling(store, mat_id, [x, y]) {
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
pub extern "C" fn acacia_material_get_offset(
    id_lo: u64,
    id_hi: u64,
    out_x: Out<'_, f32>,
    out_y: Out<'_, f32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_x.is_null() {
            return report("out_x", ArgError::Null { len: None });
        }
        if out_y.is_null() {
            return report("out_y", ArgError::Null { len: None });
        }
        let mat_id = material_id_from_halves(id_lo, id_hi);
        match read_resource_optional::<MaterialStore, _>(|store| {
            let Some(offset) = material_offset(store, mat_id) else {
                set_last_error("material not found in store");
                return StatusCode::InternalError;
            };
            out_x.write(offset[0]);
            out_y.write(offset[1]);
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
pub extern "C" fn acacia_material_set_offset(id_lo: u64, id_hi: u64, x: f32, y: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let mat_id = material_id_from_halves(id_lo, id_hi);
        match write_resource_optional::<MaterialStore, _>(|store| {
            if !set_material_offset(store, mat_id, [x, y]) {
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
pub extern "C" fn acacia_material_get_base_runtime_texture(
    id_lo: u64,
    id_hi: u64,
    out_handle: Out<'_, u64>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_handle.is_null() {
            return report("out_handle", ArgError::Null { len: None });
        }

        let mat_id = material_id_from_halves(id_lo, id_hi);
        match read_resource_optional::<MaterialStore, _>(|store| {
            let Some(texture) = material_base_runtime_texture(store, mat_id) else {
                set_last_error("material not found in store");
                return StatusCode::InternalError;
            };
            out_handle.write(texture.unwrap_or(0));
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

/// Passing zero clears the runtime texture.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_material_set_base_runtime_texture(id_lo: u64, id_hi: u64, handle: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let texture = (handle != 0).then_some(handle);
        let mat_id = material_id_from_halves(id_lo, id_hi);
        match write_resource_optional::<MaterialStore, _>(|store| {
            if !set_material_base_runtime_texture(store, mat_id, texture) {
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
