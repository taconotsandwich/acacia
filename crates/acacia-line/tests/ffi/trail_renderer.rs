use acacia_ecs::world::World;
use acacia_line::ffi::{
    acacia_trail_renderer3d_get_enabled, acacia_trail_renderer3d_set_autodestruct,
    acacia_trail_renderer3d_set_emitting, acacia_trail_renderer3d_set_enabled,
    acacia_trail_renderer3d_set_end_color, acacia_trail_renderer3d_set_end_width,
    acacia_trail_renderer3d_set_min_vertex_distance, acacia_trail_renderer3d_set_start_color,
    acacia_trail_renderer3d_set_start_width, acacia_trail_renderer3d_set_time,
};
use acacia_line::TrailRendererData;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_scripting_core::script_commands::{
    begin_script_overlay, clear_world_commands, end_script_overlay, enter_deferred, exit_deferred,
    flush_world_commands, take_commands,
};
use acacia_scripting_core::{FfiEntity, StatusCode};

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
    assert_eq!(
        acacia_trail_renderer3d_set_time(entity, -0.1),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_trail_renderer3d_set_time(entity, f32::NAN),
        StatusCode::InvalidArgument
    );

    clear_world_ptr();
}

#[test]
fn set_min_vertex_distance() {
    let mut world = setup_world();
    let entity = create_entity_with_trail(&mut world);

    let status = acacia_trail_renderer3d_set_min_vertex_distance(entity, 0.5);
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(
        acacia_trail_renderer3d_set_min_vertex_distance(entity, -0.1),
        StatusCode::InvalidArgument
    );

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

    clear_world_ptr();
}

#[test]
fn set_autodestruct() {
    let mut world = setup_world();
    let entity = create_entity_with_trail(&mut world);

    let status = acacia_trail_renderer3d_set_autodestruct(entity, 1);
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(
        acacia_trail_renderer3d_set_autodestruct(entity, 2),
        StatusCode::InvalidArgument
    );

    clear_world_ptr();
}

#[test]
fn set_emitting() {
    let mut world = setup_world();
    let entity = create_entity_with_trail(&mut world);

    let status = acacia_trail_renderer3d_set_emitting(entity, 0);
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(
        acacia_trail_renderer3d_set_emitting(entity, 2),
        StatusCode::InvalidArgument
    );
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
    assert_eq!(
        acacia_trail_renderer3d_set_enabled(entity, 2),
        StatusCode::InvalidArgument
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
