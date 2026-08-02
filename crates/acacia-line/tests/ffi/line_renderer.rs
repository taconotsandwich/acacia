use acacia_ecs::world::World;
use acacia_line::ffi::{
    acacia_line_renderer3d_get_enabled, acacia_line_renderer3d_get_position,
    acacia_line_renderer3d_set_alignment, acacia_line_renderer3d_set_enabled,
    acacia_line_renderer3d_set_end_color, acacia_line_renderer3d_set_end_width,
    acacia_line_renderer3d_set_point_count, acacia_line_renderer3d_set_position,
    acacia_line_renderer3d_set_positions, acacia_line_renderer3d_set_start_color,
    acacia_line_renderer3d_set_start_width, acacia_line_renderer3d_set_texture_mode,
};
use acacia_line::LineRendererData;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_scripting_core::script_commands::{
    begin_script_overlay, clear_world_commands, end_script_overlay, enter_deferred, exit_deferred,
    flush_world_commands, take_commands,
};
use acacia_scripting_core::{FfiEntity, StatusCode};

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
    let status = unsafe { acacia_line_renderer3d_get_position(entity, 1, &mut x, &mut y, &mut z) };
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
    let status = unsafe { acacia_line_renderer3d_get_position(entity, 2, &mut x, &mut y, &mut z) };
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
