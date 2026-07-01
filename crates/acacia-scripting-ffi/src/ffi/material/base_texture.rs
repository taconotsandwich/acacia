use super::*;

/// # Safety
///
/// `out_x` and `out_y` must be valid writable pointers. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_tiling(
    id_lo: u64,
    id_hi: u64,
    out_x: *mut f32,
    out_y: *mut f32,
) -> StatusCode {
    if out_x.is_null() || out_y.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(tiling) = material_tiling(store, mat_id) else {
            set_last_error("material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_x = tiling[0];
            *out_y = tiling[1];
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
pub unsafe extern "C" fn acacia_material_set_tiling(
    id_lo: u64,
    id_hi: u64,
    x: f32,
    y: f32,
) -> StatusCode {
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if !set_material_tiling(store, mat_id, [x, y]) {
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
/// `out_x` and `out_y` must be valid writable pointers. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_offset(
    id_lo: u64,
    id_hi: u64,
    out_x: *mut f32,
    out_y: *mut f32,
) -> StatusCode {
    if out_x.is_null() || out_y.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(offset) = material_offset(store, mat_id) else {
            set_last_error("material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_x = offset[0];
            *out_y = offset[1];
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
pub unsafe extern "C" fn acacia_material_set_offset(
    id_lo: u64,
    id_hi: u64,
    x: f32,
    y: f32,
) -> StatusCode {
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if !set_material_offset(store, mat_id, [x, y]) {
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
/// `out_handle` must be a valid writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_base_runtime_texture(
    id_lo: u64,
    id_hi: u64,
    out_handle: *mut u64,
) -> StatusCode {
    if out_handle.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(texture) = material_base_runtime_texture(store, mat_id) else {
            set_last_error("material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_handle = texture.unwrap_or(0);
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
/// World pointer must be set. Passing zero clears the runtime texture.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_set_base_runtime_texture(
    id_lo: u64,
    id_hi: u64,
    handle: u64,
) -> StatusCode {
    let texture = (handle != 0).then_some(handle);
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if !set_material_base_runtime_texture(store, mat_id, texture) {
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
