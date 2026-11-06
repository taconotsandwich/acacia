use super::super::TerrainError;
use super::access::{mutate, read};
use super::types::invalid;
use acacia_core::AssetId;
use acacia_loader::Handle;
use acacia_scripting_core::{
    StatusCode,
    types::{FfiColor, FfiEntity},
};

/// # Safety
/// `out_value` must be writable for one u8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_get_is_open_ended(
    entity: FfiEntity,
    out_value: *mut u8,
) -> StatusCode {
    if out_value.is_null() {
        return invalid("shape property needs writable storage");
    }
    let terrain = match read(entity) {
        Ok(terrain) => terrain,
        Err(status) => return status,
    };
    unsafe {
        out_value.write(u8::from(terrain.is_open_ended));
    }
    StatusCode::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_is_open_ended(entity: FfiEntity, value: u8) -> StatusCode {
    if value > 1 {
        return invalid("shape flag must be zero or one");
    }
    mutate(entity, move |terrain| {
        terrain.is_open_ended = value != 0;
        Ok(())
    })
}

/// # Safety
/// `out_value` must be writable for one i32.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_get_spline_detail(
    entity: FfiEntity,
    out_value: *mut i32,
) -> StatusCode {
    if out_value.is_null() {
        return invalid("shape property needs writable storage");
    }
    let terrain = match read(entity) {
        Ok(terrain) => terrain,
        Err(status) => return status,
    };
    unsafe {
        out_value.write(terrain.spline_detail as i32);
    }
    StatusCode::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_spline_detail(entity: FfiEntity, value: i32) -> StatusCode {
    mutate(entity, move |terrain| {
        terrain.spline_detail = u32::try_from(value).map_err(|_| TerrainError::Detail)?;
        Ok(())
    })
}

/// # Safety
/// `out_value` must be writable for one f32.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_get_corner_angle_threshold(
    entity: FfiEntity,
    out_value: *mut f32,
) -> StatusCode {
    if out_value.is_null() {
        return invalid("shape property needs writable storage");
    }
    let terrain = match read(entity) {
        Ok(terrain) => terrain,
        Err(status) => return status,
    };
    unsafe {
        out_value.write(terrain.corner_angle_threshold);
    }
    StatusCode::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_corner_angle_threshold(
    entity: FfiEntity,
    value: f32,
) -> StatusCode {
    mutate(entity, move |terrain| {
        terrain.corner_angle_threshold = value;
        Ok(())
    })
}

/// # Safety
/// `out_value` must be writable for one f32.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_get_fill_pixels_per_unit(
    entity: FfiEntity,
    out_value: *mut f32,
) -> StatusCode {
    if out_value.is_null() {
        return invalid("shape property needs writable storage");
    }
    let terrain = match read(entity) {
        Ok(terrain) => terrain,
        Err(status) => return status,
    };
    unsafe {
        out_value.write(terrain.fill_pixels_per_unit);
    }
    StatusCode::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_fill_pixels_per_unit(
    entity: FfiEntity,
    value: f32,
) -> StatusCode {
    mutate(entity, move |terrain| {
        terrain.fill_pixels_per_unit = value;
        Ok(())
    })
}

/// # Safety
/// `out_value` must be writable for one u8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_get_world_space_uv(
    entity: FfiEntity,
    out_value: *mut u8,
) -> StatusCode {
    if out_value.is_null() {
        return invalid("shape property needs writable storage");
    }
    let terrain = match read(entity) {
        Ok(terrain) => terrain,
        Err(status) => return status,
    };
    unsafe {
        out_value.write(u8::from(terrain.world_space_uv));
    }
    StatusCode::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_world_space_uv(entity: FfiEntity, value: u8) -> StatusCode {
    if value > 1 {
        return invalid("shape flag must be zero or one");
    }
    mutate(entity, move |terrain| {
        terrain.world_space_uv = value != 0;
        Ok(())
    })
}

/// # Safety
/// `out_value` must be writable for one u8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_get_stretch_uv(
    entity: FfiEntity,
    out_value: *mut u8,
) -> StatusCode {
    if out_value.is_null() {
        return invalid("shape property needs writable storage");
    }
    let terrain = match read(entity) {
        Ok(terrain) => terrain,
        Err(status) => return status,
    };
    unsafe {
        out_value.write(u8::from(terrain.stretch_uv));
    }
    StatusCode::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_stretch_uv(entity: FfiEntity, value: u8) -> StatusCode {
    if value > 1 {
        return invalid("shape flag must be zero or one");
    }
    mutate(entity, move |terrain| {
        terrain.stretch_uv = value != 0;
        Ok(())
    })
}

/// # Safety
/// `out_value` must be writable for one u8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_get_sort_layer(
    entity: FfiEntity,
    out_value: *mut u8,
) -> StatusCode {
    if out_value.is_null() {
        return invalid("shape property needs writable storage");
    }
    let terrain = match read(entity) {
        Ok(terrain) => terrain,
        Err(status) => return status,
    };
    unsafe {
        out_value.write(terrain.sort_layer);
    }
    StatusCode::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_sort_layer(entity: FfiEntity, value: u8) -> StatusCode {
    mutate(entity, move |terrain| {
        terrain.sort_layer = value;
        Ok(())
    })
}

/// # Safety
/// `out_value` must be writable for one i32.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_get_sort_order(
    entity: FfiEntity,
    out_value: *mut i32,
) -> StatusCode {
    if out_value.is_null() {
        return invalid("shape property needs writable storage");
    }
    let terrain = match read(entity) {
        Ok(terrain) => terrain,
        Err(status) => return status,
    };
    unsafe {
        out_value.write(i32::from(terrain.sort_order));
    }
    StatusCode::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_sort_order(entity: FfiEntity, value: i32) -> StatusCode {
    let Ok(value) = i16::try_from(value) else {
        return invalid("shape sort order must fit a signed 16-bit value");
    };
    mutate(entity, move |terrain| {
        terrain.sort_order = value;
        Ok(())
    })
}

/// # Safety
/// `out_value` must be writable for one u8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_get_update_collider(
    entity: FfiEntity,
    out_value: *mut u8,
) -> StatusCode {
    if out_value.is_null() {
        return invalid("shape property needs writable storage");
    }
    let terrain = match read(entity) {
        Ok(terrain) => terrain,
        Err(status) => return status,
    };
    unsafe {
        out_value.write(u8::from(terrain.update_collider));
    }
    StatusCode::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_update_collider(entity: FfiEntity, value: u8) -> StatusCode {
    if value > 1 {
        return invalid("shape flag must be zero or one");
    }
    mutate(entity, move |terrain| {
        terrain.update_collider = value != 0;
        Ok(())
    })
}

/// # Safety
/// `out_value` must be writable for one i32.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_get_collider_detail(
    entity: FfiEntity,
    out_value: *mut i32,
) -> StatusCode {
    if out_value.is_null() {
        return invalid("shape property needs writable storage");
    }
    let terrain = match read(entity) {
        Ok(terrain) => terrain,
        Err(status) => return status,
    };
    unsafe {
        out_value.write(terrain.collider_detail as i32);
    }
    StatusCode::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_collider_detail(
    entity: FfiEntity,
    value: i32,
) -> StatusCode {
    mutate(entity, move |terrain| {
        terrain.collider_detail = u32::try_from(value).map_err(|_| TerrainError::Detail)?;
        Ok(())
    })
}

/// # Safety
/// `out_value` must be writable for one f32.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_get_collider_offset(
    entity: FfiEntity,
    out_value: *mut f32,
) -> StatusCode {
    if out_value.is_null() {
        return invalid("shape property needs writable storage");
    }
    let terrain = match read(entity) {
        Ok(terrain) => terrain,
        Err(status) => return status,
    };
    unsafe {
        out_value.write(terrain.collider_offset);
    }
    StatusCode::Ok
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_collider_offset(
    entity: FfiEntity,
    value: f32,
) -> StatusCode {
    mutate(entity, move |terrain| {
        terrain.collider_offset = value;
        Ok(())
    })
}

/// # Safety
/// `out_value` must be writable for 16 UUID bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_get_profile(
    entity: FfiEntity,
    out_value: *mut u8,
) -> StatusCode {
    if out_value.is_null() {
        return invalid("shape profile needs writable UUID storage");
    }
    let terrain = match read(entity) {
        Ok(terrain) => terrain,
        Err(status) => return status,
    };
    unsafe {
        std::ptr::copy_nonoverlapping(
            terrain.profile.id().uuid().as_bytes().as_ptr(),
            out_value,
            16,
        );
    }
    StatusCode::Ok
}

/// # Safety
/// `value` must be readable for 16 UUID bytes; a nil UUID removes the profile.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_set_profile(
    entity: FfiEntity,
    value: *const u8,
) -> StatusCode {
    if value.is_null() {
        return invalid("shape profile needs readable UUID storage");
    }
    let mut bytes = [0; 16];
    unsafe {
        std::ptr::copy_nonoverlapping(value, bytes.as_mut_ptr(), 16);
    }
    let id = AssetId::from_uuid(uuid::Uuid::from_bytes(bytes));
    mutate(entity, move |terrain| {
        terrain.profile = Handle::new(id);
        Ok(())
    })
}

/// # Safety
/// `out_value` must be writable for one FfiColor.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_get_color(
    entity: FfiEntity,
    out_value: *mut FfiColor,
) -> StatusCode {
    if out_value.is_null() {
        return invalid("shape color needs writable storage");
    }
    let terrain = match read(entity) {
        Ok(terrain) => terrain,
        Err(status) => return status,
    };
    let [r, g, b, a] = terrain.color;
    unsafe {
        out_value.write(FfiColor { r, g, b, a });
    }
    StatusCode::Ok
}

/// # Safety
/// `value` must be readable for one FfiColor.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_terrain2d_set_color(
    entity: FfiEntity,
    value: *const FfiColor,
) -> StatusCode {
    if value.is_null() {
        return invalid("shape color needs readable storage");
    }
    let value = unsafe { *value };
    let color = [value.r, value.g, value.b, value.a];
    mutate(entity, move |terrain| {
        terrain.color = color;
        Ok(())
    })
}
