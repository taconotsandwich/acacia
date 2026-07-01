use acacia_material::StylizedMaterial;

use super::*;

/// # Safety
///
/// `out_asset_id` must point to 16 writable bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_stylized_texture(
    id_lo: u64,
    id_hi: u64,
    slot: u8,
    out_asset_id: *mut u8,
) -> StatusCode {
    if out_asset_id.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let Some(slot) = stylized_texture_slot_from_u8(slot) else {
        set_last_error("invalid stylized texture slot");
        return StatusCode::InvalidArgument;
    };

    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if store.get::<StylizedMaterial>(mat_id).is_none() {
            set_last_error("Stylized material not found in store");
            return StatusCode::InternalError;
        }
        let bytes = stylized_texture_slot(store, mat_id, slot)
            .map(|id| *id.uuid().as_bytes())
            .unwrap_or([0u8; 16]);
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_asset_id, 16);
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
/// `asset_id_ptr` must point to 16 bytes. All-zero clears the texture.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_set_stylized_texture(
    id_lo: u64,
    id_hi: u64,
    slot: u8,
    asset_id_ptr: *const u8,
) -> StatusCode {
    let Some(slot) = stylized_texture_slot_from_u8(slot) else {
        set_last_error("invalid stylized texture slot");
        return StatusCode::InvalidArgument;
    };
    let texture = match unsafe { asset_id_from_ptr(asset_id_ptr) } {
        Ok(texture) => texture,
        Err(status) => {
            set_last_error("null asset id pointer");
            return status;
        }
    };

    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if !set_stylized_texture_slot(store, mat_id, slot, texture) {
            set_last_error("Stylized material not found in store");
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
/// All output pointers must be valid and writable. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_stylized_color(
    id_lo: u64,
    id_hi: u64,
    slot: u8,
    out_r: *mut f32,
    out_g: *mut f32,
    out_b: *mut f32,
    out_a: *mut f32,
) -> StatusCode {
    if out_r.is_null() || out_g.is_null() || out_b.is_null() || out_a.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let Some(slot) = stylized_color_slot_from_u8(slot) else {
        set_last_error("invalid stylized color slot");
        return StatusCode::InvalidArgument;
    };

    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(color) = stylized_color_slot(store, mat_id, slot) else {
            set_last_error("Stylized material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_r = color[0];
            *out_g = color[1];
            *out_b = color[2];
            *out_a = color[3];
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
pub extern "C" fn acacia_material_set_stylized_color(
    id_lo: u64,
    id_hi: u64,
    slot: u8,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> StatusCode {
    let Some(slot) = stylized_color_slot_from_u8(slot) else {
        set_last_error("invalid stylized color slot");
        return StatusCode::InvalidArgument;
    };

    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if !set_stylized_color_slot(store, mat_id, slot, [r, g, b, a]) {
            set_last_error("Stylized material not found in store");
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
/// `out_value` must be a valid writable pointer. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_stylized_scalar(
    id_lo: u64,
    id_hi: u64,
    slot: u8,
    out_value: *mut f32,
) -> StatusCode {
    if out_value.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let Some(slot) = stylized_scalar_slot_from_u8(slot) else {
        set_last_error("invalid stylized scalar slot");
        return StatusCode::InvalidArgument;
    };

    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(value) = stylized_scalar_slot(store, mat_id, slot) else {
            set_last_error("Stylized material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_value = value;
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
pub extern "C" fn acacia_material_set_stylized_scalar(
    id_lo: u64,
    id_hi: u64,
    slot: u8,
    value: f32,
) -> StatusCode {
    let Some(slot) = stylized_scalar_slot_from_u8(slot) else {
        set_last_error("invalid stylized scalar slot");
        return StatusCode::InvalidArgument;
    };

    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        if !set_stylized_scalar_slot(store, mat_id, slot, value) {
            set_last_error("Stylized material not found in store");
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
/// `out_value` must be a valid writable pointer. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_material_get_stylized_double_sided(
    id_lo: u64,
    id_hi: u64,
    out_value: *mut u8,
) -> StatusCode {
    if out_value.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world(|world| {
        let Some(store) = world.get_resource::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(mat) = store.get::<StylizedMaterial>(mat_id) else {
            set_last_error("Stylized material not found in store");
            return StatusCode::InternalError;
        };
        unsafe {
            *out_value = u8::from(mat.double_sided);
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
pub extern "C" fn acacia_material_set_stylized_double_sided(
    id_lo: u64,
    id_hi: u64,
    value: u8,
) -> StatusCode {
    let mat_id = material_id_from_halves(id_lo, id_hi);
    match with_world_mut(|world| {
        let Some(store) = world.get_resource_mut::<MaterialStore>() else {
            set_last_error("MaterialStore resource not found");
            return StatusCode::InternalError;
        };
        let Some(mat) = store.get_mut::<StylizedMaterial>(mat_id) else {
            set_last_error("Stylized material not found in store");
            return StatusCode::InternalError;
        };
        mat.double_sided = value != 0;
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
