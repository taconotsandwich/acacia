use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;

use acacia_line::{LineAlignment, LineRendererData, TextureMode};

const LINE_POINTS_KEY: &str = "acacia.line_renderer.points";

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
        .chunks_exact(3 * std::mem::size_of::<f32>())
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

/// Helper: access the LineRendererData on a live entity, mutably.
fn with_line_renderer_mut<F>(entity: FfiEntity, f: F) -> StatusCode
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
    with_line_renderer_mut(entity, move |lr| {
        lr.enabled = enabled != 0;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_line_renderer3d_set_point_count(
    entity: FfiEntity,
    count: i32,
) -> StatusCode {
    let count = count.max(0) as usize;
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

#[no_mangle]
pub extern "C" fn acacia_line_renderer3d_set_position(
    entity: FfiEntity,
    index: i32,
    x: f32,
    y: f32,
    z: f32,
) -> StatusCode {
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
            let position = glam::Vec3::new(x, y, z);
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
        lr.set_position(index as usize, glam::Vec3::new(x, y, z));
        StatusCode::Ok
    })
}

/// # Safety
///
/// `out_x`, `out_y`, `out_z` must each point to valid writable `f32`. Must not be null.
#[no_mangle]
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
#[no_mangle]
pub unsafe extern "C" fn acacia_line_renderer3d_set_positions(
    entity: FfiEntity,
    ptr: *const f32,
    count: i32,
) -> StatusCode {
    if ptr.is_null() {
        set_last_error("null pointer argument");
        return StatusCode::InvalidArgument;
    }
    let count = count.max(0) as usize;
    let slice = unsafe { std::slice::from_raw_parts(ptr, count * 3) };
    let positions: Vec<glam::Vec3> = slice
        .chunks_exact(3)
        .map(|c| glam::Vec3::new(c[0], c[1], c[2]))
        .collect();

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

#[no_mangle]
pub extern "C" fn acacia_line_renderer3d_set_start_width(
    entity: FfiEntity,
    width: f32,
) -> StatusCode {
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
    with_line_renderer_mut(entity, move |lr| {
        lr.corner_vertices = count.max(0) as u32;
        lr.dirty = true;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_line_renderer3d_set_end_cap_vertices(
    entity: FfiEntity,
    count: i32,
) -> StatusCode {
    with_line_renderer_mut(entity, move |lr| {
        lr.end_cap_vertices = count.max(0) as u32;
        lr.dirty = true;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_line_renderer3d_set_use_world_space(
    entity: FfiEntity,
    use_world: u8,
) -> StatusCode {
    with_line_renderer_mut(entity, move |lr| {
        lr.use_world_space = use_world != 0;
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
mod tests {
    use acacia_ecs::world::World;

    use super::*;
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::script_commands::{
        begin_script_overlay, clear_world_commands, end_script_overlay, enter_deferred,
        exit_deferred, flush_world_commands, take_commands,
    };

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<LineRendererData>("LineRendererData");
        world
    }

    fn create_entity_with_line(world: &mut World) -> FfiEntity {
        set_world_ptr(world as *mut World);
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(e, LineRendererData::default());
        entity
    }

    fn reset_dispatch_state() {
        exit_deferred();
        end_script_overlay();
        let _ = take_commands();
        clear_world_commands();
    }

    #[test]
    fn set_point_count_and_position() {
        let mut world = setup_world();
        let entity = create_entity_with_line(&mut world);

        let status = acacia_line_renderer3d_set_point_count(entity, 3);
        assert_eq!(status, StatusCode::Ok);

        let status = acacia_line_renderer3d_set_position(entity, 1, 5.0, 6.0, 7.0);
        assert_eq!(status, StatusCode::Ok);

        let mut x = 0.0f32;
        let mut y = 0.0f32;
        let mut z = 0.0f32;
        let status =
            unsafe { acacia_line_renderer3d_get_position(entity, 1, &mut x, &mut y, &mut z) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(x, 5.0);
        assert_eq!(y, 6.0);
        assert_eq!(z, 7.0);

        clear_world_ptr();
    }

    #[test]
    fn set_position_out_of_bounds() {
        let mut world = setup_world();
        let entity = create_entity_with_line(&mut world);

        acacia_line_renderer3d_set_point_count(entity, 2);
        let status = acacia_line_renderer3d_set_position(entity, 5, 1.0, 2.0, 3.0);
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn bulk_set_positions() {
        let mut world = setup_world();
        let entity = create_entity_with_line(&mut world);

        let data: [f32; 9] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
        let status = unsafe { acacia_line_renderer3d_set_positions(entity, data.as_ptr(), 3) };
        assert_eq!(status, StatusCode::Ok);

        let mut x = 0.0f32;
        let mut y = 0.0f32;
        let mut z = 0.0f32;
        let status =
            unsafe { acacia_line_renderer3d_get_position(entity, 2, &mut x, &mut y, &mut z) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(x, 7.0);
        assert_eq!(y, 8.0);
        assert_eq!(z, 9.0);

        clear_world_ptr();
    }

    #[test]
    fn deferred_points_read_through_and_flush() {
        reset_dispatch_state();
        let mut world = setup_world();
        let entity = create_entity_with_line(&mut world);
        let e = acacia_core::Entity::from(entity);

        enter_deferred();
        begin_script_overlay();

        assert_eq!(
            acacia_line_renderer3d_set_point_count(entity, 2),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_line_renderer3d_set_position(entity, 1, 4.0, 5.0, 6.0),
            StatusCode::Ok
        );

        let mut x = 0.0;
        let mut y = 0.0;
        let mut z = 0.0;
        assert_eq!(
            unsafe { acacia_line_renderer3d_get_position(entity, 1, &mut x, &mut y, &mut z) },
            StatusCode::Ok
        );
        assert_eq!(x, 4.0);
        assert_eq!(
            world
                .get_component::<LineRendererData>(e)
                .unwrap()
                .points
                .len(),
            0
        );

        end_script_overlay();
        exit_deferred();
        flush_world_commands(&mut world);

        let points = &world.get_component::<LineRendererData>(e).unwrap().points;
        assert_eq!(points.len(), 2);
        assert_eq!(points[1], glam::Vec3::new(4.0, 5.0, 6.0));

        reset_dispatch_state();
        clear_world_ptr();
    }

    #[test]
    fn set_widths_and_colors() {
        let mut world = setup_world();
        let entity = create_entity_with_line(&mut world);

        assert_eq!(
            acacia_line_renderer3d_set_start_width(entity, 0.5),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_line_renderer3d_set_end_width(entity, 0.1),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_line_renderer3d_set_start_color(entity, 1.0, 0.0, 0.0, 1.0),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_line_renderer3d_set_end_color(entity, 0.0, 0.0, 1.0, 0.5),
            StatusCode::Ok
        );

        clear_world_ptr();
    }

    #[test]
    fn get_set_enabled() {
        let mut world = setup_world();
        let entity = create_entity_with_line(&mut world);
        let e = acacia_core::Entity::from(entity);

        let mut enabled = 0;
        assert_eq!(
            unsafe { acacia_line_renderer3d_get_enabled(entity, &mut enabled) },
            StatusCode::Ok
        );
        assert_eq!(enabled, 1);
        assert_eq!(
            acacia_line_renderer3d_set_enabled(entity, 0),
            StatusCode::Ok
        );
        assert!(!world.get_component::<LineRendererData>(e).unwrap().enabled);

        assert_eq!(
            unsafe { acacia_line_renderer3d_get_enabled(entity, &mut enabled) },
            StatusCode::Ok
        );
        assert_eq!(enabled, 0);

        clear_world_ptr();
    }

    #[test]
    fn no_component_returns_error() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();

        let status = acacia_line_renderer3d_set_start_width(entity, 1.0);
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn dead_entity_returns_error() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let status = acacia_line_renderer3d_set_start_width(entity, 1.0);
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn invalid_alignment_returns_error() {
        let mut world = setup_world();
        let entity = create_entity_with_line(&mut world);

        let status = acacia_line_renderer3d_set_alignment(entity, 99);
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn invalid_texture_mode_returns_error() {
        let mut world = setup_world();
        let entity = create_entity_with_line(&mut world);

        let status = acacia_line_renderer3d_set_texture_mode(entity, 99);
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }
}
