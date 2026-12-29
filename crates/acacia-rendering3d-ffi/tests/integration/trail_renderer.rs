use acacia_ecs::world::World;
use acacia_ffi_abi::Out;
use acacia_line::TrailRenderer;
use acacia_rendering3d_ffi::trail_renderer::{
    acacia_trail_renderer_clear, acacia_trail_renderer_get_alignment, acacia_trail_renderer_get_autodestruct,
    acacia_trail_renderer_get_corner_vertices, acacia_trail_renderer_get_emitting,
    acacia_trail_renderer_get_end_cap_vertices, acacia_trail_renderer_get_end_color,
    acacia_trail_renderer_get_end_width, acacia_trail_renderer_get_min_vertex_distance,
    acacia_trail_renderer_get_start_color, acacia_trail_renderer_get_start_width,
    acacia_trail_renderer_get_texture_mode, acacia_trail_renderer_get_time, acacia_trail_renderer_set_alignment,
    acacia_trail_renderer_set_autodestruct, acacia_trail_renderer_set_corner_vertices,
    acacia_trail_renderer_set_emitting, acacia_trail_renderer_set_end_cap_vertices,
    acacia_trail_renderer_set_end_color, acacia_trail_renderer_set_end_width,
    acacia_trail_renderer_set_min_vertex_distance, acacia_trail_renderer_set_start_color,
    acacia_trail_renderer_set_start_width, acacia_trail_renderer_set_texture_mode, acacia_trail_renderer_set_time,
};
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::{WorldScope, enter_world};
use acacia_scripting_core::script_commands::{
    begin_script_overlay, clear_commands, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};
use acacia_scripting_core::{FfiEntity, StatusCode};

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<TrailRenderer>("TrailRenderer");
    world
}

fn create_entity_with_trail(scope: &mut WorldScope) -> FfiEntity {
    let entity = acacia_entity_create();
    let e = acacia_core::Entity::from(entity);
    scope.with_mut(|world| world.add_component(e, TrailRenderer::default()));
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
        let status = acacia_trail_renderer_set_time(entity, 3.0);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_trail_renderer_set_time(entity, -0.1),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_trail_renderer_set_time(entity, f32::NAN),
            StatusCode::InvalidArgument
        );
    });
}

#[test]
fn set_min_vertex_distance() {
    with_trail_entity(|_, entity| {
        let status = acacia_trail_renderer_set_min_vertex_distance(entity, 0.5);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_trail_renderer_set_min_vertex_distance(entity, -0.1),
            StatusCode::InvalidArgument
        );
    });
}

#[test]
fn set_widths_and_colors() {
    with_trail_entity(|_, entity| {
        assert_eq!(acacia_trail_renderer_set_start_width(entity, 2.0), StatusCode::Ok);
        assert_eq!(acacia_trail_renderer_set_end_width(entity, 0.5), StatusCode::Ok);
        assert_eq!(
            acacia_trail_renderer_set_start_color(entity, 1.0, 0.0, 0.0, 1.0),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_trail_renderer_set_end_color(entity, 0.0, 1.0, 0.0, 0.5),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_trail_renderer_set_start_width(entity, -1.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_trail_renderer_set_end_width(entity, f32::INFINITY),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_trail_renderer_set_start_color(entity, 1.1, 0.0, 0.0, 1.0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_trail_renderer_set_end_color(entity, 0.0, 1.0, f32::NAN, 0.5),
            StatusCode::InvalidArgument
        );
    });
}

#[test]
fn set_autodestruct() {
    with_trail_entity(|_, entity| {
        let status = acacia_trail_renderer_set_autodestruct(entity, 1);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_trail_renderer_set_autodestruct(entity, 2),
            StatusCode::InvalidArgument
        );
    });
}

#[test]
fn set_emitting() {
    with_trail_entity(|scope, entity| {
        let status = acacia_trail_renderer_set_emitting(entity, 0);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            acacia_trail_renderer_set_emitting(entity, 2),
            StatusCode::InvalidArgument
        );
        let e = acacia_core::Entity::from(entity);
        let emitting = scope.with_mut(|world| world.get_component::<TrailRenderer>(e).unwrap().emitting());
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

        assert_eq!(acacia_trail_renderer_set_emitting(entity, 0), StatusCode::Ok);
        let emitting = scope.with_mut(|world| world.get_component::<TrailRenderer>(e).unwrap().emitting());
        assert!(emitting);

        end_script_overlay();
        exit_deferred();
        entity
    })
    .expect("no world is bound");
    flush_core_commands(&mut world);

    let e = acacia_core::Entity::from(entity);

    assert!(!world.get_component::<TrailRenderer>(e).unwrap().emitting());

    reset_dispatch_state();
}

#[test]
fn no_component_returns_error() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();

        let status = acacia_trail_renderer_set_time(entity, 1.0);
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

        let status = acacia_trail_renderer_set_time(entity, 1.0);
        assert_eq!(status, StatusCode::EntityDead);
    })
    .expect("no world is bound");
}

#[test]
fn getters_round_trip_every_trail_property() {
    with_trail_entity(|_, entity| {
        assert_eq!(acacia_trail_renderer_set_time(entity, 3.5), StatusCode::Ok);
        assert_eq!(
            acacia_trail_renderer_set_min_vertex_distance(entity, 0.25),
            StatusCode::Ok
        );
        assert_eq!(acacia_trail_renderer_set_start_width(entity, 1.5), StatusCode::Ok);
        assert_eq!(acacia_trail_renderer_set_end_width(entity, 0.2), StatusCode::Ok);
        assert_eq!(
            acacia_trail_renderer_set_start_color(entity, 0.2, 0.4, 0.6, 0.8),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_trail_renderer_set_end_color(entity, 0.1, 0.3, 0.5, 0.7),
            StatusCode::Ok
        );
        assert_eq!(acacia_trail_renderer_set_corner_vertices(entity, 3), StatusCode::Ok);
        assert_eq!(acacia_trail_renderer_set_end_cap_vertices(entity, 2), StatusCode::Ok);
        assert_eq!(acacia_trail_renderer_set_alignment(entity, 1), StatusCode::Ok);
        assert_eq!(acacia_trail_renderer_set_texture_mode(entity, 2), StatusCode::Ok);
        assert_eq!(acacia_trail_renderer_set_autodestruct(entity, 1), StatusCode::Ok);
        assert_eq!(acacia_trail_renderer_set_emitting(entity, 0), StatusCode::Ok);

        assert_eq!(
            acacia_trail_renderer_set_corner_vertices(entity, -1),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_trail_renderer_set_end_cap_vertices(entity, -1),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_trail_renderer_set_alignment(entity, 99),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_trail_renderer_set_texture_mode(entity, 99),
            StatusCode::InvalidArgument
        );

        let mut time = 0.0_f32;
        let mut min_dist = 0.0_f32;
        let mut start_width = 0.0_f32;
        let mut end_width = 0.0_f32;
        assert_eq!(
            acacia_trail_renderer_get_time(entity, Out::from(&mut time)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_trail_renderer_get_min_vertex_distance(entity, Out::from(&mut min_dist)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_trail_renderer_get_start_width(entity, Out::from(&mut start_width)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_trail_renderer_get_end_width(entity, Out::from(&mut end_width)),
            StatusCode::Ok
        );
        assert_eq!((time, min_dist, start_width, end_width), (3.5, 0.25, 1.5, 0.2));

        let (mut sr, mut sg, mut sb, mut sa) = (0.0, 0.0, 0.0, 0.0);
        assert_eq!(
            acacia_trail_renderer_get_start_color(
                entity,
                Out::from(&mut sr),
                Out::from(&mut sg),
                Out::from(&mut sb),
                Out::from(&mut sa),
            ),
            StatusCode::Ok
        );
        assert_eq!([sr, sg, sb, sa], [0.2, 0.4, 0.6, 0.8]);

        let (mut er, mut eg, mut eb, mut ea) = (0.0, 0.0, 0.0, 0.0);
        assert_eq!(
            acacia_trail_renderer_get_end_color(
                entity,
                Out::from(&mut er),
                Out::from(&mut eg),
                Out::from(&mut eb),
                Out::from(&mut ea),
            ),
            StatusCode::Ok
        );
        assert_eq!([er, eg, eb, ea], [0.1, 0.3, 0.5, 0.7]);

        let mut corners = -1;
        let mut caps = -1;
        let mut alignment = -1;
        let mut texture_mode = -1;
        let mut autodestruct = 99_u8;
        let mut emitting = 99_u8;
        assert_eq!(
            acacia_trail_renderer_get_corner_vertices(entity, Out::from(&mut corners)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_trail_renderer_get_end_cap_vertices(entity, Out::from(&mut caps)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_trail_renderer_get_alignment(entity, Out::from(&mut alignment)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_trail_renderer_get_texture_mode(entity, Out::from(&mut texture_mode)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_trail_renderer_get_autodestruct(entity, Out::from(&mut autodestruct)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_trail_renderer_get_emitting(entity, Out::from(&mut emitting)),
            StatusCode::Ok
        );
        assert_eq!(
            (corners, caps, alignment, texture_mode, autodestruct, emitting),
            (3, 2, 1, 2, 1, 0)
        );
    });
}

#[test]
fn clear_drops_recorded_trail_points_immediate_and_deferred() {
    reset_dispatch_state();
    let mut world = setup_world();
    let entity = enter_world(&mut world, |scope| {
        let entity = create_entity_with_trail(scope);
        let e = acacia_core::Entity::from(entity);
        scope.with_mut(|world| {
            let mut trail = world.get_component_mut::<TrailRenderer>(e).unwrap();
            acacia_line::engine::record_trail_position(&mut trail, glam::Vec3::ZERO, 0.0);
            acacia_line::engine::record_trail_position(&mut trail, glam::Vec3::X, 0.1);
            acacia_line::engine::rebuild_trail_ribbon(&mut trail, glam::Vec3::Z);
            assert!(!acacia_line::engine::TrailRendererState::of(&trail).ribbon.is_empty());
        });

        assert_eq!(acacia_trail_renderer_clear(entity), StatusCode::Ok);
        scope.with_mut(|world| {
            let trail = world.get_component::<TrailRenderer>(e).unwrap();
            assert!(acacia_line::engine::TrailRendererState::of(&trail).ribbon.is_empty());
        });

        scope.with_mut(|world| {
            let mut trail = world.get_component_mut::<TrailRenderer>(e).unwrap();
            acacia_line::engine::record_trail_position(&mut trail, glam::Vec3::ZERO, 1.0);
            acacia_line::engine::record_trail_position(&mut trail, glam::Vec3::Y, 1.1);
            acacia_line::engine::rebuild_trail_ribbon(&mut trail, glam::Vec3::Z);
        });

        enter_deferred();
        begin_script_overlay();
        assert_eq!(acacia_trail_renderer_set_alignment(entity, 1), StatusCode::Ok);
        let mut alignment = -1;
        assert_eq!(
            acacia_trail_renderer_get_alignment(entity, Out::from(&mut alignment)),
            StatusCode::Ok
        );
        assert_eq!(alignment, 1);
        assert_eq!(acacia_trail_renderer_clear(entity), StatusCode::Ok);
        end_script_overlay();
        exit_deferred();
        entity
    })
    .expect("no world is bound");
    flush_core_commands(&mut world);

    let trail = world
        .get_component::<TrailRenderer>(acacia_core::Entity::from(entity))
        .unwrap();
    assert_eq!(trail.alignment(), acacia_line::LineAlignment::TransformZ);
    assert!(acacia_line::engine::TrailRendererState::of(&trail).ribbon.is_empty());

    reset_dispatch_state();
}
