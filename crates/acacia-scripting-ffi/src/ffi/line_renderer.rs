use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;

use acacia_line::{LineAlignment, LineRendererData, TextureMode};

/// Helper: access the LineRendererData on a live entity, mutably.
fn with_line_renderer_mut<F>(entity: FfiEntity, f: F) -> StatusCode
where
    F: FnOnce(&mut LineRendererData) -> StatusCode,
{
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

#[no_mangle]
pub extern "C" fn acacia_line_renderer_set_point_count(
    entity: FfiEntity,
    count: i32,
) -> StatusCode {
    let count = count.max(0) as usize;
    with_line_renderer_mut(entity, |lr| {
        lr.set_point_count(count);
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_line_renderer_set_position(
    entity: FfiEntity,
    index: i32,
    x: f32,
    y: f32,
    z: f32,
) -> StatusCode {
    with_line_renderer_mut(entity, |lr| {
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
pub unsafe extern "C" fn acacia_line_renderer_get_position(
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

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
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
pub unsafe extern "C" fn acacia_line_renderer_set_positions(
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

    with_line_renderer_mut(entity, |lr| {
        lr.set_positions(&positions);
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_line_renderer_set_start_width(
    entity: FfiEntity,
    width: f32,
) -> StatusCode {
    with_line_renderer_mut(entity, |lr| {
        lr.start_width = width;
        lr.dirty = true;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_line_renderer_set_end_width(entity: FfiEntity, width: f32) -> StatusCode {
    with_line_renderer_mut(entity, |lr| {
        lr.end_width = width;
        lr.dirty = true;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_line_renderer_set_start_color(
    entity: FfiEntity,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> StatusCode {
    with_line_renderer_mut(entity, |lr| {
        lr.start_color = [r, g, b, a];
        lr.dirty = true;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_line_renderer_set_end_color(
    entity: FfiEntity,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> StatusCode {
    with_line_renderer_mut(entity, |lr| {
        lr.end_color = [r, g, b, a];
        lr.dirty = true;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_line_renderer_set_corner_vertices(
    entity: FfiEntity,
    count: i32,
) -> StatusCode {
    with_line_renderer_mut(entity, |lr| {
        lr.corner_vertices = count.max(0) as u32;
        lr.dirty = true;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_line_renderer_set_end_cap_vertices(
    entity: FfiEntity,
    count: i32,
) -> StatusCode {
    with_line_renderer_mut(entity, |lr| {
        lr.end_cap_vertices = count.max(0) as u32;
        lr.dirty = true;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_line_renderer_set_use_world_space(
    entity: FfiEntity,
    use_world: u8,
) -> StatusCode {
    with_line_renderer_mut(entity, |lr| {
        lr.use_world_space = use_world != 0;
        lr.dirty = true;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_line_renderer_set_alignment(
    entity: FfiEntity,
    alignment: i32,
) -> StatusCode {
    let Some(alignment) = LineAlignment::from_i32(alignment) else {
        set_last_error("invalid alignment value");
        return StatusCode::InvalidArgument;
    };
    with_line_renderer_mut(entity, |lr| {
        lr.alignment = alignment;
        lr.dirty = true;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_line_renderer_set_texture_mode(
    entity: FfiEntity,
    mode: i32,
) -> StatusCode {
    let Some(mode) = TextureMode::from_i32(mode) else {
        set_last_error("invalid texture mode value");
        return StatusCode::InvalidArgument;
    };
    with_line_renderer_mut(entity, |lr| {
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

    #[test]
    fn set_point_count_and_position() {
        let mut world = setup_world();
        let entity = create_entity_with_line(&mut world);

        let status = acacia_line_renderer_set_point_count(entity, 3);
        assert_eq!(status, StatusCode::Ok);

        let status = acacia_line_renderer_set_position(entity, 1, 5.0, 6.0, 7.0);
        assert_eq!(status, StatusCode::Ok);

        let mut x = 0.0f32;
        let mut y = 0.0f32;
        let mut z = 0.0f32;
        let status =
            unsafe { acacia_line_renderer_get_position(entity, 1, &mut x, &mut y, &mut z) };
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

        acacia_line_renderer_set_point_count(entity, 2);
        let status = acacia_line_renderer_set_position(entity, 5, 1.0, 2.0, 3.0);
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn bulk_set_positions() {
        let mut world = setup_world();
        let entity = create_entity_with_line(&mut world);

        let data: [f32; 9] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
        let status = unsafe { acacia_line_renderer_set_positions(entity, data.as_ptr(), 3) };
        assert_eq!(status, StatusCode::Ok);

        let mut x = 0.0f32;
        let mut y = 0.0f32;
        let mut z = 0.0f32;
        let status =
            unsafe { acacia_line_renderer_get_position(entity, 2, &mut x, &mut y, &mut z) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(x, 7.0);
        assert_eq!(y, 8.0);
        assert_eq!(z, 9.0);

        clear_world_ptr();
    }

    #[test]
    fn set_widths_and_colors() {
        let mut world = setup_world();
        let entity = create_entity_with_line(&mut world);

        assert_eq!(
            acacia_line_renderer_set_start_width(entity, 0.5),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_line_renderer_set_end_width(entity, 0.1),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_line_renderer_set_start_color(entity, 1.0, 0.0, 0.0, 1.0),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_line_renderer_set_end_color(entity, 0.0, 0.0, 1.0, 0.5),
            StatusCode::Ok
        );

        clear_world_ptr();
    }

    #[test]
    fn no_component_returns_error() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();

        let status = acacia_line_renderer_set_start_width(entity, 1.0);
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn dead_entity_returns_error() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let status = acacia_line_renderer_set_start_width(entity, 1.0);
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn invalid_alignment_returns_error() {
        let mut world = setup_world();
        let entity = create_entity_with_line(&mut world);

        let status = acacia_line_renderer_set_alignment(entity, 99);
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn invalid_texture_mode_returns_error() {
        let mut world = setup_world();
        let entity = create_entity_with_line(&mut world);

        let status = acacia_line_renderer_set_texture_mode(entity, 99);
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }
}
