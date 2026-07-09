use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;

use acacia_line::TrailRendererData;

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

/// Helper: access the TrailRendererData on a live entity, mutably.
fn with_trail_renderer_mut<F>(entity: FfiEntity, f: F) -> StatusCode
where
    F: FnOnce(&mut TrailRendererData) -> StatusCode + 'static,
{
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<TrailRendererData>(e).is_none() {
                set_last_error("entity has no TrailRendererData");
                return StatusCode::ComponentNotFound;
            }
            script_commands::push_world_command(move |world| {
                if let Some(tr) = world.get_component_mut::<TrailRendererData>(e) {
                    let _ = f(tr);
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
        match world.get_component_mut::<TrailRendererData>(e) {
            Some(tr) => f(tr),
            None => {
                set_last_error("entity has no TrailRendererData");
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
pub unsafe extern "C" fn acacia_trail_renderer3d_get_enabled(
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
        match world.get_component::<TrailRendererData>(e) {
            Some(tr) => {
                unsafe {
                    *out = if tr.enabled { 1 } else { 0 };
                }
                StatusCode::Ok
            }
            None => {
                set_last_error("entity has no TrailRendererData");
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
pub extern "C" fn acacia_trail_renderer3d_set_enabled(
    entity: FfiEntity,
    enabled: u8,
) -> StatusCode {
    let enabled = match bool_from_u8(enabled, "enabled") {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_trail_renderer_mut(entity, move |tr| {
        tr.enabled = enabled;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_trail_renderer3d_set_time(entity: FfiEntity, time: f32) -> StatusCode {
    let time = match require_finite_nonnegative(time, "time") {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_trail_renderer_mut(entity, move |tr| {
        tr.time = time;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_trail_renderer3d_set_min_vertex_distance(
    entity: FfiEntity,
    dist: f32,
) -> StatusCode {
    let dist = match require_finite_nonnegative(dist, "min_vertex_distance") {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_trail_renderer_mut(entity, move |tr| {
        tr.min_vertex_distance = dist;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_trail_renderer3d_set_start_width(
    entity: FfiEntity,
    width: f32,
) -> StatusCode {
    let width = match require_finite_nonnegative(width, "start_width") {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_trail_renderer_mut(entity, move |tr| {
        tr.start_width = width;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_trail_renderer3d_set_end_width(
    entity: FfiEntity,
    width: f32,
) -> StatusCode {
    let width = match require_finite_nonnegative(width, "end_width") {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_trail_renderer_mut(entity, move |tr| {
        tr.end_width = width;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_trail_renderer3d_set_start_color(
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
    with_trail_renderer_mut(entity, move |tr| {
        tr.start_color = [r, g, b, a];
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_trail_renderer3d_set_end_color(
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
    with_trail_renderer_mut(entity, move |tr| {
        tr.end_color = [r, g, b, a];
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_trail_renderer3d_set_autodestruct(
    entity: FfiEntity,
    autodestruct: u8,
) -> StatusCode {
    let autodestruct = match bool_from_u8(autodestruct, "autodestruct") {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_trail_renderer_mut(entity, move |tr| {
        tr.autodestruct = autodestruct;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_trail_renderer3d_set_emitting(
    entity: FfiEntity,
    emitting: u8,
) -> StatusCode {
    let emitting = match bool_from_u8(emitting, "emitting") {
        Ok(value) => value,
        Err(status) => return status,
    };
    with_trail_renderer_mut(entity, move |tr| {
        tr.emitting = emitting;
        StatusCode::Ok
    })
}

#[cfg(test)]
mod tests;
