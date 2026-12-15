use acacia_line::LineRenderer;
use acacia_scripting_core::abi::{self, ArgError, Out};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::script_commands;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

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
    script_commands::overlay_get_bytes(entity, LINE_POINTS_KEY).map(|bytes| decode_vec3_list(&bytes))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_point_count(entity: FfiEntity, count: i32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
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
                let Some(lr) = world.get_component::<LineRenderer>(e) else {
                    set_last_error("entity has no LineRenderer");
                    return StatusCode::ComponentNotFound;
                };
                let mut points = overlay_points(e).unwrap_or_else(|| lr.points.clone());
                points.resize(count, glam::Vec3::ZERO);
                script_commands::overlay_record_bytes(e, LINE_POINTS_KEY, encode_vec3_list(&points));
                script_commands::push_world_command(move |world| {
                    if let Some(lr) = world.get_component_mut::<LineRenderer>(e) {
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
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_set_position(
    entity: FfiEntity,
    index: i32,
    x: f32,
    y: f32,
    z: f32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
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
                let Some(lr) = world.get_component::<LineRenderer>(e) else {
                    set_last_error("entity has no LineRenderer");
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
                    if let Some(lr) = world.get_component_mut::<LineRenderer>(e) {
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
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_line_renderer_get_position(
    entity: FfiEntity,
    index: i32,
    out_x: Out<'_, f32>,
    out_y: Out<'_, f32>,
    out_z: Out<'_, f32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_x.is_null() {
            return report("out_x", ArgError::Null { len: None });
        }
        if out_y.is_null() {
            return report("out_y", ArgError::Null { len: None });
        }
        if out_z.is_null() {
            return report("out_z", ArgError::Null { len: None });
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
            let position = match overlay_points(e) {
                Some(points) => points.get(index as usize).copied(),
                None => match world.get_component::<LineRenderer>(e) {
                    Some(lr) => lr.get_position(index as usize),
                    None => {
                        set_last_error("entity has no LineRenderer");
                        return StatusCode::ComponentNotFound;
                    }
                },
            };
            match position {
                Some(pos) => {
                    out_x.write(pos.x);
                    out_y.write(pos.y);
                    out_z.write(pos.z);
                    StatusCode::Ok
                }
                None => {
                    set_last_error("index out of bounds");
                    StatusCode::InvalidArgument
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// `ptr` holds `count` positions as consecutive `x, y, z` floats.
///
/// # Safety
///
/// When `count` is above zero, `ptr` must point to `count * 3` readable `f32`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_line_renderer_set_positions(
    entity: FfiEntity,
    ptr: *const f32,
    count: i32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `ptr` as `count` readable `x, y, z` triples; `[f32; 3]`
        // has the alignment of `f32`, and `slice` checks the byte size of
        // `count * 3` floats.
        let points = match unsafe { abi::slice(ptr.cast::<[f32; 3]>(), count) } {
            Ok(points) => points,
            Err(err) => return report("ptr", err),
        };
        let positions: Vec<glam::Vec3> = points.iter().copied().map(glam::Vec3::from).collect();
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
                if world.get_component::<LineRenderer>(e).is_none() {
                    set_last_error("entity has no LineRenderer");
                    return StatusCode::ComponentNotFound;
                }
                script_commands::overlay_record_bytes(e, LINE_POINTS_KEY, encode_vec3_list(&positions));
                script_commands::push_world_command(move |world| {
                    if let Some(lr) = world.get_component_mut::<LineRenderer>(e) {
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
    })
}
