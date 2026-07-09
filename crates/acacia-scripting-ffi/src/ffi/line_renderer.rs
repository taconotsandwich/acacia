use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;

use acacia_line::{LineAlignment, LineRendererData, TextureMode};

fn bool_from_u8(value: u8, name: &str) -> Result<bool, StatusCode> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => {
            set_last_error(&format!("{name} must be 0 or 1"));
            Err(StatusCode::InvalidArgument)
        }
    }
}

pub(super) fn require_finite_vec3(value: glam::Vec3, name: &str) -> Result<glam::Vec3, StatusCode> {
    if value.is_finite() {
        Ok(value)
    } else {
        set_last_error(&format!("{name} must contain only finite values"));
        Err(StatusCode::InvalidArgument)
    }
}

fn require_finite_nonnegative(value: f32, name: &str) -> Result<f32, StatusCode> {
    if value.is_finite() && value >= 0.0 {
        Ok(value)
    } else {
        set_last_error(&format!("{name} must be finite and non-negative"));
        Err(StatusCode::InvalidArgument)
    }
}

fn require_unit(value: f32, name: &str) -> Result<f32, StatusCode> {
    if value.is_finite() && (0.0..=1.0).contains(&value) {
        Ok(value)
    } else {
        set_last_error(&format!("{name} must be finite and in [0, 1]"));
        Err(StatusCode::InvalidArgument)
    }
}

/// Helper: access the LineRendererData on a live entity, mutably.
pub(super) fn with_line_renderer_mut<F>(entity: FfiEntity, f: F) -> StatusCode
where
    F: FnOnce(&mut LineRendererData) -> StatusCode + 'static,
{
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<LineRendererData>(e).is_none() {
                set_last_error("entity has no LineRendererData");
                return StatusCode::ComponentNotFound;
            }
            script_commands::push_world_command(move |world| {
                if let Some(lr) = world.get_component_mut::<LineRendererData>(e) {
                    let _ = f(lr);
                }
            });
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        };
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component_mut::<LineRendererData>(e) {
            Some(lr) => f(lr),
            None => {
                set_last_error("entity has no LineRendererData");
                StatusCode::ComponentNotFound
            }
        }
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
/// `out` must point to a valid writable `u8`. Must not be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_line_renderer3d_get_enabled(
    entity: FfiEntity,
    out: *mut u8,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        match world.get_component::<LineRendererData>(e) {
            Some(lr) => {
                unsafe {
                    *out = if lr.enabled { 1 } else { 0 };
                }
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no LineRendererData");
                StatusCode::ComponentNotFound
            }
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_line_renderer3d_set_enabled(entity: FfiEntity, enabled: u8) -> StatusCode {
    let enabled = match bool_from_u8(enabled, "enabled") {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_line_renderer_mut(entity, move |lr| {
        lr.enabled = enabled;
        StatusCode::Ok
    })
}

mod points;
pub use points::{
    acacia_line_renderer3d_get_position, acacia_line_renderer3d_set_point_count,
    acacia_line_renderer3d_set_position, acacia_line_renderer3d_set_positions,
};

#[no_mangle]
pub extern "C" fn acacia_line_renderer3d_set_start_width(
    entity: FfiEntity,
    width: f32,
) -> StatusCode {
    let width = match require_finite_nonnegative(width, "start_width") {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_line_renderer_mut(entity, move |lr| {
        lr.start_width = width;
        lr.dirty = true;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_line_renderer3d_set_end_width(
    entity: FfiEntity,
    width: f32,
) -> StatusCode {
    let width = match require_finite_nonnegative(width, "end_width") {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_line_renderer_mut(entity, move |lr| {
        lr.end_width = width;
        lr.dirty = true;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_line_renderer3d_set_start_color(
    entity: FfiEntity,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> StatusCode {
    let r = match require_unit(r, "start_color.r") {
        Ok(value) => value,
        Err(status) => return status,
    };
    let g = match require_unit(g, "start_color.g") {
        Ok(value) => value,
        Err(status) => return status,
    };
    let b = match require_unit(b, "start_color.b") {
        Ok(value) => value,
        Err(status) => return status,
    };
    let a = match require_unit(a, "start_color.a") {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_line_renderer_mut(entity, move |lr| {
        lr.start_color = [r, g, b, a];
        lr.dirty = true;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_line_renderer3d_set_end_color(
    entity: FfiEntity,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> StatusCode {
    let r = match require_unit(r, "end_color.r") {
        Ok(value) => value,
        Err(status) => return status,
    };
    let g = match require_unit(g, "end_color.g") {
        Ok(value) => value,
        Err(status) => return status,
    };
    let b = match require_unit(b, "end_color.b") {
        Ok(value) => value,
        Err(status) => return status,
    };
    let a = match require_unit(a, "end_color.a") {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_line_renderer_mut(entity, move |lr| {
        lr.end_color = [r, g, b, a];
        lr.dirty = true;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_line_renderer3d_set_corner_vertices(
    entity: FfiEntity,
    count: i32,
) -> StatusCode {
    if count < 0 {
        set_last_error("corner vertex count cannot be negative");
        return StatusCode::InvalidArgument;
    }
    let count = count as u32;
    with_line_renderer_mut(entity, move |lr| {
        lr.corner_vertices = count;
        lr.dirty = true;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_line_renderer3d_set_end_cap_vertices(
    entity: FfiEntity,
    count: i32,
) -> StatusCode {
    if count < 0 {
        set_last_error("end cap vertex count cannot be negative");
        return StatusCode::InvalidArgument;
    }
    let count = count as u32;
    with_line_renderer_mut(entity, move |lr| {
        lr.end_cap_vertices = count;
        lr.dirty = true;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_line_renderer3d_set_use_world_space(
    entity: FfiEntity,
    use_world: u8,
) -> StatusCode {
    let use_world = match bool_from_u8(use_world, "use_world_space") {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_line_renderer_mut(entity, move |lr| {
        lr.use_world_space = use_world;
        lr.dirty = true;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_line_renderer3d_set_alignment(
    entity: FfiEntity,
    alignment: i32,
) -> StatusCode {
    let Some(alignment) = LineAlignment::from_i32(alignment) else {
        set_last_error("invalid alignment value");
        return StatusCode::InvalidArgument;
    };
    with_line_renderer_mut(entity, move |lr| {
        lr.alignment = alignment;
        lr.dirty = true;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_line_renderer3d_set_texture_mode(
    entity: FfiEntity,
    mode: i32,
) -> StatusCode {
    let Some(mode) = TextureMode::from_i32(mode) else {
        set_last_error("invalid texture mode value");
        return StatusCode::InvalidArgument;
    };
    with_line_renderer_mut(entity, move |lr| {
        lr.texture_mode = mode;
        lr.dirty = true;
        StatusCode::Ok
    })
}

#[cfg(test)]
mod tests;
