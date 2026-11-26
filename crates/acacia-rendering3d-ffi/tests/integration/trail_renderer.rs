use acacia_ecs::world::World;
use acacia_line::TrailRendererData;
use acacia_rendering3d_ffi::trail_renderer::{
    acacia_trail_renderer3d_set_autodestruct, acacia_trail_renderer3d_set_emitting,
    acacia_trail_renderer3d_set_end_color, acacia_trail_renderer3d_set_end_width,
    acacia_trail_renderer3d_set_min_vertex_distance, acacia_trail_renderer3d_set_start_color,
    acacia_trail_renderer3d_set_start_width, acacia_trail_renderer3d_set_time,
};
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::{WorldScope, enter_world};
use acacia_scripting_core::script_commands::{
    begin_script_overlay, clear_commands, end_script_overlay, enter_deferred, exit_deferred,
    flush_core_commands,
};
use acacia_scripting_core::{FfiEntity, StatusCode};

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<TrailRendererData>("TrailRendererData");
    world
}

fn create_entity_with_trail(scope: &mut WorldScope) -> FfiEntity {
    let entity = acacia_entity_create();
    let e = acacia_core::Entity::from(entity);
    scope.with_mut(|world| world.add_component(e, TrailRendererData::default()));
    entity
}

/// Run `body` with a fresh trail-renderer world bound and one trailed entity.
fn with_trail_entity(body: impl FnOnce(&mut WorldScope, FfiEntity)) {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = create_entity_with_trail(scope);
        body(scope, entity);
    })
    .expect("no world is bound");
}

fn reset_dispatch_state() {
    exit_deferred();
    end_script_overlay();
    clear_commands();
}

#[test]
fn set_time() {
    with_trail_entity(|_, entity| {
        let status = acacia_trail_renderer3d_set_time(entity, 3.0);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_trail_renderer3d_set_time(entity, -0.1),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_trail_renderer3d_set_time(entity, f32::NAN),
            StatusCode::InvalidArgument
        );
    });
}

#[test]
fn set_min_vertex_distance() {
    with_trail_entity(|_, entity| {
        let status = acacia_trail_renderer3d_set_min_vertex_distance(entity, 0.5);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_trail_renderer3d_set_min_vertex_distance(entity, -0.1),
            StatusCode::InvalidArgument
        );
    });
}

#[test]
fn set_widths_and_colors() {
    with_trail_entity(|_, entity| {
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
        assert_eq!(
            acacia_trail_renderer3d_set_start_width(entity, -1.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_trail_renderer3d_set_end_width(entity, f32::INFINITY),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_trail_renderer3d_set_start_color(entity, 1.1, 0.0, 0.0, 1.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_trail_renderer3d_set_end_color(entity, 0.0, 1.0, f32::NAN, 0.5),
            StatusCode::InvalidArgument
        );
    });
}

#[test]
fn set_autodestruct() {
    with_trail_entity(|_, entity| {
        let status = acacia_trail_renderer3d_set_autodestruct(entity, 1);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_trail_renderer3d_set_autodestruct(entity, 2),
            StatusCode::InvalidArgument
        );
    });
}

#[test]
fn set_emitting() {
    with_trail_entity(|scope, entity| {
        let status = acacia_trail_renderer3d_set_emitting(entity, 0);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_trail_renderer3d_set_emitting(entity, 2),
            StatusCode::InvalidArgument
        );
        let e = acacia_core::Entity::from(entity);
        let emitting = scope.with_mut(|world| {
            world
                .get_component::<TrailRendererData>(e)
                .unwrap()
                .emitting
        });
        assert!(!emitting);
    });
}

#[test]
fn deferred_emitting_flushes_without_immediate_world_write() {
    reset_dispatch_state();
    let mut world = setup_world();
    let entity = enter_world(&mut world, |scope| {
        let entity = create_entity_with_trail(scope);
        let e = acacia_core::Entity::from(entity);

        enter_deferred();
        begin_script_overlay();

        assert_eq!(
            acacia_trail_renderer3d_set_emitting(entity, 0),
            StatusCode::Ok
        );
        let emitting = scope.with_mut(|world| {
            world
                .get_component::<TrailRendererData>(e)
                .unwrap()
                .emitting
        });
        assert!(emitting);

        end_script_overlay();
        exit_deferred();
        entity
    })
    .expect("no world is bound");
    flush_core_commands(&mut world);

    let e = acacia_core::Entity::from(entity);

    assert!(
        !world
            .get_component::<TrailRendererData>(e)
            .unwrap()
            .emitting
    );

    reset_dispatch_state();
}

#[test]
fn no_component_returns_error() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();

        let status = acacia_trail_renderer3d_set_time(entity, 1.0);
        assert_eq!(status, StatusCode::ComponentNotFound);
    })
    .expect("no world is bound");
}

#[test]
fn dead_entity_returns_error() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();
        acacia_scripting_core::ffi::entity::acacia_entity_destroy(entity);

        let status = acacia_trail_renderer3d_set_time(entity, 1.0);
        assert_eq!(status, StatusCode::EntityDead);
    })
    .expect("no world is bound");
}
