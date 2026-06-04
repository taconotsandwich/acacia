use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;

use acacia_line::TrailRendererData;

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
    with_trail_renderer_mut(entity, move |tr| {
        tr.enabled = enabled != 0;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_trail_renderer3d_set_time(entity: FfiEntity, time: f32) -> StatusCode {
    with_trail_renderer_mut(entity, move |tr| {
        tr.time = time.max(0.0);
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_trail_renderer3d_set_min_vertex_distance(
    entity: FfiEntity,
    dist: f32,
) -> StatusCode {
    with_trail_renderer_mut(entity, move |tr| {
        tr.min_vertex_distance = dist.max(0.0);
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_trail_renderer3d_set_start_width(
    entity: FfiEntity,
    width: f32,
) -> StatusCode {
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
    with_trail_renderer_mut(entity, move |tr| {
        tr.autodestruct = autodestruct != 0;
        StatusCode::Ok
    })
}

#[no_mangle]
pub extern "C" fn acacia_trail_renderer3d_set_emitting(
    entity: FfiEntity,
    emitting: u8,
) -> StatusCode {
    with_trail_renderer_mut(entity, move |tr| {
        tr.emitting = emitting != 0;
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
        world.register_component::<TrailRendererData>("TrailRendererData");
        world
    }

    fn create_entity_with_trail(world: &mut World) -> FfiEntity {
        set_world_ptr(world as *mut World);
        let entity = acacia_entity_create();
        let e = acacia_core::Entity::from(entity);
        world.add_component(e, TrailRendererData::default());
        entity
    }

    fn reset_dispatch_state() {
        exit_deferred();
        end_script_overlay();
        let _ = take_commands();
        clear_world_commands();
    }

    #[test]
    fn set_time() {
        let mut world = setup_world();
        let entity = create_entity_with_trail(&mut world);

        let status = acacia_trail_renderer3d_set_time(entity, 3.0);
        assert_eq!(status, StatusCode::Ok);

        clear_world_ptr();
    }

    #[test]
    fn set_min_vertex_distance() {
        let mut world = setup_world();
        let entity = create_entity_with_trail(&mut world);

        let status = acacia_trail_renderer3d_set_min_vertex_distance(entity, 0.5);
        assert_eq!(status, StatusCode::Ok);

        clear_world_ptr();
    }

    #[test]
    fn set_widths_and_colors() {
        let mut world = setup_world();
        let entity = create_entity_with_trail(&mut world);

        assert_eq!(
            acacia_trail_renderer3d_set_start_width(entity, 2.0),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_trail_renderer3d_set_end_width(entity, 0.5),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_trail_renderer3d_set_start_color(entity, 1.0, 0.0, 0.0, 1.0),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_trail_renderer3d_set_end_color(entity, 0.0, 1.0, 0.0, 0.5),
            StatusCode::Ok
        );

        clear_world_ptr();
    }

    #[test]
    fn set_autodestruct() {
        let mut world = setup_world();
        let entity = create_entity_with_trail(&mut world);

        let status = acacia_trail_renderer3d_set_autodestruct(entity, 1);
        assert_eq!(status, StatusCode::Ok);

        clear_world_ptr();
    }

    #[test]
    fn set_emitting() {
        let mut world = setup_world();
        let entity = create_entity_with_trail(&mut world);

        let status = acacia_trail_renderer3d_set_emitting(entity, 0);
        assert_eq!(status, StatusCode::Ok);
        let e = acacia_core::Entity::from(entity);
        assert!(
            !world
                .get_component::<TrailRendererData>(e)
                .unwrap()
                .emitting
        );

        clear_world_ptr();
    }

    #[test]
    fn get_set_enabled() {
        let mut world = setup_world();
        let entity = create_entity_with_trail(&mut world);
        let e = acacia_core::Entity::from(entity);

        let mut enabled = 0;
        assert_eq!(
            unsafe { acacia_trail_renderer3d_get_enabled(entity, &mut enabled) },
            StatusCode::Ok
        );
        assert_eq!(enabled, 1);
        assert_eq!(
            acacia_trail_renderer3d_set_enabled(entity, 0),
            StatusCode::Ok
        );
        assert!(!world.get_component::<TrailRendererData>(e).unwrap().enabled);

        assert_eq!(
            unsafe { acacia_trail_renderer3d_get_enabled(entity, &mut enabled) },
            StatusCode::Ok
        );
        assert_eq!(enabled, 0);

        clear_world_ptr();
    }

    #[test]
    fn deferred_emitting_flushes_without_immediate_world_write() {
        reset_dispatch_state();
        let mut world = setup_world();
        let entity = create_entity_with_trail(&mut world);
        let e = acacia_core::Entity::from(entity);

        enter_deferred();
        begin_script_overlay();

        assert_eq!(
            acacia_trail_renderer3d_set_emitting(entity, 0),
            StatusCode::Ok
        );
        assert!(
            world
                .get_component::<TrailRendererData>(e)
                .unwrap()
                .emitting
        );

        end_script_overlay();
        exit_deferred();
        flush_world_commands(&mut world);

        assert!(
            !world
                .get_component::<TrailRendererData>(e)
                .unwrap()
                .emitting
        );

        reset_dispatch_state();
        clear_world_ptr();
    }

    #[test]
    fn no_component_returns_error() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();

        let status = acacia_trail_renderer3d_set_time(entity, 1.0);
        assert_eq!(status, StatusCode::ComponentNotFound);

        clear_world_ptr();
    }

    #[test]
    fn dead_entity_returns_error() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let status = acacia_trail_renderer3d_set_time(entity, 1.0);
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }
}
