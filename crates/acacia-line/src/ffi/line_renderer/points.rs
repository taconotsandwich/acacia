use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode};

use crate::LineRendererData;

use super::{require_finite_vec3, with_line_renderer_mut};

const LINE_POINTS_KEY: &str = "acacia.render3d.line_renderer.points";

fn encode_vec3_list(points: &[glam::Vec3]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(points.len() * 3 * std::mem::size_of::<f32>());
    for point in points {
        bytes.extend_from_slice(&point.x.to_ne_bytes());
        bytes.extend_from_slice(&point.y.to_ne_bytes());
        bytes.extend_from_slice(&point.z.to_ne_bytes());
    }
    bytes
}

fn decode_vec3_list(bytes: &[u8]) -> Vec<glam::Vec3> {
    bytes
        .as_chunks::<{ 3 * std::mem::size_of::<f32>() }>()
        .0
        .iter()
        .map(|chunk| {
            let x = f32::from_ne_bytes(chunk[0..4].try_into().unwrap_or([0; 4]));
            let y = f32::from_ne_bytes(chunk[4..8].try_into().unwrap_or([0; 4]));
            let z = f32::from_ne_bytes(chunk[8..12].try_into().unwrap_or([0; 4]));
            glam::Vec3::new(x, y, z)
        })
        .collect()
}

fn overlay_points(entity: acacia_core::Entity) -> Option<Vec<glam::Vec3>> {
    script_commands::overlay_get_bytes(entity, LINE_POINTS_KEY)
        .map(|bytes| decode_vec3_list(&bytes))
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer3d_set_point_count(
    entity: FfiEntity,
    count: i32,
) -> StatusCode {
    if count < 0 {
        set_last_error("point count cannot be negative");
        return StatusCode::InvalidArgument;
    }
    let count = count as usize;
    if script_commands::is_deferred() {
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let Some(lr) = world.get_component::<LineRendererData>(e) else {
                set_last_error("entity has no LineRendererData");
                return StatusCode::ComponentNotFound;
            };
            let mut points = overlay_points(e).unwrap_or_else(|| lr.points.clone());
            points.resize(count, glam::Vec3::ZERO);
            script_commands::overlay_record_bytes(e, LINE_POINTS_KEY, encode_vec3_list(&points));
            script_commands::push_world_command(move |world| {
                if let Some(lr) = world.get_component_mut::<LineRendererData>(e) {
                    lr.set_point_count(count);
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

    with_line_renderer_mut(entity, move |lr| {
        lr.set_point_count(count);
        StatusCode::Ok
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer3d_set_position(
    entity: FfiEntity,
    index: i32,
    x: f32,
    y: f32,
    z: f32,
) -> StatusCode {
    let position = match require_finite_vec3(glam::Vec3::new(x, y, z), "position") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if script_commands::is_deferred() {
        if index < 0 {
            set_last_error("index out of bounds");
            return StatusCode::InvalidArgument;
        }
        return match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            let Some(lr) = world.get_component::<LineRendererData>(e) else {
                set_last_error("entity has no LineRendererData");
                return StatusCode::ComponentNotFound;
            };
            let mut points = overlay_points(e).unwrap_or_else(|| lr.points.clone());
            let index = index as usize;
            if index >= points.len() {
                set_last_error("index out of bounds");
                return StatusCode::InvalidArgument;
            }
            points[index] = position;
            script_commands::overlay_record_bytes(e, LINE_POINTS_KEY, encode_vec3_list(&points));
            script_commands::push_world_command(move |world| {
                if let Some(lr) = world.get_component_mut::<LineRendererData>(e) {
                    let _ = lr.set_position(index, position);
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

    with_line_renderer_mut(entity, move |lr| {
        if index < 0 || (index as usize) >= lr.points.len() {
            set_last_error("index out of bounds");
            return StatusCode::InvalidArgument;
        }
        lr.set_position(index as usize, position);
        StatusCode::Ok
    })
}

/// # Safety
///
/// `out_x`, `out_y`, `out_z` must each point to valid writable `f32`. Must not be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_line_renderer3d_get_position(
    entity: FfiEntity,
    index: i32,
    out_x: *mut f32,
    out_y: *mut f32,
    out_z: *mut f32,
) -> StatusCode {
    if out_x.is_null() || out_y.is_null() || out_z.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }

    if index < 0 {
        set_last_error("index out of bounds");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        if let Some(points) = overlay_points(e) {
            match points.get(index as usize).copied() {
                Some(pos) => {
                    unsafe {
                        *out_x = pos.x;
                        *out_y = pos.y;
                        *out_z = pos.z;
                    }
                    return StatusCode::Ok;
                }
                None => {
                    set_last_error("index out of bounds");
                    return StatusCode::InvalidArgument;
                }
            }
        }
        match world.get_component::<LineRendererData>(e) {
            Some(lr) => match lr.get_position(index as usize) {
                Some(pos) => {
                    unsafe {
                        *out_x = pos.x;
                        *out_y = pos.y;
                        *out_z = pos.z;
                    }
                    StatusCode::Ok
                }
                None => {
                    set_last_error("index out of bounds");
                    StatusCode::InvalidArgument
                }
            },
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
/// `ptr` must point to a contiguous array of at least `count * 3` floats.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_line_renderer3d_set_positions(
    entity: FfiEntity,
    ptr: *const f32,
    count: i32,
) -> StatusCode {
    if count < 0 {
        set_last_error("position count cannot be negative");
        return StatusCode::InvalidArgument;
    }
    if ptr.is_null() && count > 0 {
        set_last_error("null pointer argument");
        return StatusCode::InvalidArgument;
    }
    let count = count as usize;
    let slice = if count == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(ptr, count * 3) }
    };
    let positions: Vec<glam::Vec3> = slice
        .as_chunks::<3>()
        .0
        .iter()
        .map(|c| glam::Vec3::new(c[0], c[1], c[2]))
        .collect();
    for (index, position) in positions.iter().copied().enumerate() {
        if let Err(status) = require_finite_vec3(position, &format!("positions[{index}]")) {
            return status;
        }
    }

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
            script_commands::overlay_record_bytes(e, LINE_POINTS_KEY, encode_vec3_list(&positions));
            script_commands::push_world_command(move |world| {
                if let Some(lr) = world.get_component_mut::<LineRendererData>(e) {
                    lr.set_positions(&positions);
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

    with_line_renderer_mut(entity, move |lr| {
        lr.set_positions(&positions);
        StatusCode::Ok
    })
}
