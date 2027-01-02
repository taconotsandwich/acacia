use acacia_core::Vector3;
use acacia_ecs::world::World;
use acacia_ffi_abi::Out;
use acacia_line::engine::line_renderer_error_code;
use acacia_line::{LineRenderer, LineRendererError};
use acacia_rendering_ffi::acacia_rendering_last_error;
use acacia_rendering3d_ffi::line_renderer::{
    acacia_line_renderer_get_alignment, acacia_line_renderer_get_corner_vertices,
    acacia_line_renderer_get_end_cap_vertices, acacia_line_renderer_get_end_color, acacia_line_renderer_get_end_width,
    acacia_line_renderer_get_loop_line, acacia_line_renderer_get_point_count, acacia_line_renderer_get_position,
    acacia_line_renderer_get_positions, acacia_line_renderer_get_start_color, acacia_line_renderer_get_start_width,
    acacia_line_renderer_get_texture_mode, acacia_line_renderer_get_use_world_space,
    acacia_line_renderer_set_alignment, acacia_line_renderer_set_corner_vertices,
    acacia_line_renderer_set_end_cap_vertices, acacia_line_renderer_set_end_color, acacia_line_renderer_set_end_width,
    acacia_line_renderer_set_loop_line, acacia_line_renderer_set_point_count, acacia_line_renderer_set_position,
    acacia_line_renderer_set_positions, acacia_line_renderer_set_start_color, acacia_line_renderer_set_start_width,
    acacia_line_renderer_set_texture_mode, acacia_line_renderer_set_use_world_space,
};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::{WorldScope, enter_world};
use acacia_scripting_core::script_commands::{
    begin_script_overlay, clear_commands, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands,
};
use acacia_scripting_core::{FfiEntity, StatusCode};

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<LineRenderer>("LineRenderer");
    world
}

fn create_entity_with_line(scope: &mut WorldScope) -> FfiEntity {
    let entity = acacia_entity_create();
    let e = acacia_core::Entity::from(entity);
    scope.with_mut(|world| world.add_component(e, LineRenderer::default()));
    entity
}

/// Run `body` with a fresh line-renderer world bound and one lined entity.
fn with_line_entity(body: impl FnOnce(FfiEntity)) {
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = create_entity_with_line(scope);
        body(entity);
    })
    .expect("no world is bound");
}

/// Read point `index` through the FFI getter.
fn get_position(entity: FfiEntity, index: i32) -> Option<glam::Vec3> {
    let mut x = f32::NAN;
    let mut y = f32::NAN;
    let mut z = f32::NAN;
    let status =
        acacia_line_renderer_get_position(entity, index, Out::from(&mut x), Out::from(&mut y), Out::from(&mut z));
    (status == StatusCode::Ok).then(|| glam::Vec3::new(x, y, z))
}

fn reset_dispatch_state() {
    exit_deferred();
    end_script_overlay();
    clear_commands();
}

#[test]
fn set_point_count_and_position() {
    with_line_entity(|entity| {
        let status = acacia_line_renderer_set_point_count(entity, 3);
        assert_eq!(status, StatusCode::Ok);

        let status = acacia_line_renderer_set_position(entity, 1, 5.0, 6.0, 7.0);
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(get_position(entity, 1), Some(glam::Vec3::new(5.0, 6.0, 7.0)));
    });
}

#[test]
fn set_position_out_of_bounds() {
    with_line_entity(|entity| {
        acacia_line_renderer_set_point_count(entity, 2);
        let status = acacia_line_renderer_set_position(entity, 5, 1.0, 2.0, 3.0);
        assert_eq!(status, StatusCode::InvalidArgument);
        let refused = LineRendererError::PointOutOfBounds {
            index: 5,
            point_count: 2,
        };
        assert_eq!(acacia_rendering_last_error(), line_renderer_error_code(refused));

        let status = acacia_line_renderer_set_position(entity, 1, 1.0, 2.0, 3.0);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_rendering_last_error(), u8::MAX);
    });
}

#[test]
fn bulk_set_positions() {
    with_line_entity(|entity| {
        let data: [f32; 9] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
        // SAFETY: `data` holds three `x, y, z` positions.
        let status = unsafe { acacia_line_renderer_set_positions(entity, data.as_ptr(), 3) };
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(get_position(entity, 2), Some(glam::Vec3::new(7.0, 8.0, 9.0)));
    });
}

#[test]
fn bulk_set_positions_rejects_bad_buffers() {
    with_line_entity(|entity| {
        let data: [f32; 6] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        assert_eq!(
            // SAFETY: `data` is a live, aligned `[f32; 6]`, so it holds the two `x, y, z`
            // positions the count 2 asks to read.
            unsafe { acacia_line_renderer_set_positions(entity, data.as_ptr(), 2) },
            StatusCode::Ok
        );

        // SAFETY: the export rejects these buffers before it reads them.
        let status = unsafe { acacia_line_renderer_set_positions(entity, data.as_ptr(), -1) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "ptr: negative length -1");

        // SAFETY: as above.
        let status = unsafe { acacia_line_renderer_set_positions(entity, std::ptr::null(), 2) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "ptr: null pointer with length 2");

        let misaligned = data.as_ptr().cast::<u8>().wrapping_add(1).cast::<f32>();
        // SAFETY: as above.
        let status = unsafe { acacia_line_renderer_set_positions(entity, misaligned, 1) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "ptr: misaligned pointer for alignment 4");

        // The rejected calls left the points alone.
        assert_eq!(get_position(entity, 1), Some(glam::Vec3::new(4.0, 5.0, 6.0)));

        // Null with a zero count is an empty buffer and clears the line.
        assert_eq!(
            // SAFETY: a null pointer with a zero count is an empty buffer, which the export
            // never reads.
            unsafe { acacia_line_renderer_set_positions(entity, std::ptr::null(), 0) },
            StatusCode::Ok
        );
        assert_eq!(get_position(entity, 0), None);
    });
}

#[test]
fn get_position_rejects_null_outputs() {
    with_line_entity(|entity| {
        acacia_line_renderer_set_point_count(entity, 1);
        let mut x = 0.0_f32;
        let mut y = 0.0_f32;
        let status = acacia_line_renderer_get_position(entity, 0, Out::from(&mut x), Out::from(&mut y), Out::null());
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_z: null pointer");
    });
}

#[test]
fn deferred_points_read_through_and_flush() {
    reset_dispatch_state();
    let mut world = setup_world();
    let entity = enter_world(&mut world, |scope| {
        let entity = create_entity_with_line(scope);
        let e = acacia_core::Entity::from(entity);

        enter_deferred();
        begin_script_overlay();

        assert_eq!(acacia_line_renderer_set_point_count(entity, 2), StatusCode::Ok);
        assert_eq!(
            acacia_line_renderer_set_position(entity, 1, 4.0, 5.0, 6.0),
            StatusCode::Ok
        );

        assert_eq!(get_position(entity, 1).map(|p| p.x), Some(4.0));
        let stored = scope.with_mut(|world| world.get_component::<LineRenderer>(e).unwrap().positions().len());
        assert_eq!(stored, 0);

        end_script_overlay();
        exit_deferred();
        entity
    })
    .expect("no world is bound");
    flush_core_commands(&mut world);

    let e = acacia_core::Entity::from(entity);
    let line = world.get_component::<LineRenderer>(e).unwrap();
    let points = line.positions();
    assert_eq!(points.len(), 2);
    assert_eq!(points[1], Vector3::new(4.0, 5.0, 6.0));

    reset_dispatch_state();
}

#[test]
fn set_widths_and_colors() {
    with_line_entity(|entity| {
        assert_eq!(acacia_line_renderer_set_start_width(entity, 0.5), StatusCode::Ok);
        assert_eq!(acacia_line_renderer_set_end_width(entity, 0.1), StatusCode::Ok);
        assert_eq!(
            acacia_line_renderer_set_start_color(entity, 1.0, 0.0, 0.0, 1.0),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_line_renderer_set_end_color(entity, 0.0, 0.0, 1.0, 0.5),
            StatusCode::Ok
        );
    });
}

#[test]
fn no_component_returns_error() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();

        let status = acacia_line_renderer_set_start_width(entity, 1.0);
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

        let status = acacia_line_renderer_set_start_width(entity, 1.0);
        assert_eq!(status, StatusCode::EntityDead);
    })
    .expect("no world is bound");
}

#[test]
fn invalid_alignment_returns_error() {
    with_line_entity(|entity| {
        let status = acacia_line_renderer_set_alignment(entity, 99);
        assert_eq!(status, StatusCode::InvalidArgument);
    });
}

#[test]
fn invalid_texture_mode_returns_error() {
    with_line_entity(|entity| {
        let status = acacia_line_renderer_set_texture_mode(entity, 99);
        assert_eq!(status, StatusCode::InvalidArgument);
    });
}

#[test]
fn deferred_set_position_rejects_negative_index_before_world_lookup() {
    exit_deferred();
    clear_commands();
    enter_deferred();
    let status = acacia_line_renderer_set_position(FfiEntity(1), -2, 1.0, 2.0, 3.0);
    exit_deferred();
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(peek_last_error(), "the point index is negative");
}

#[test]
fn getters_round_trip_every_line_property_and_positions() {
    with_line_entity(|entity| {
        let data: [f32; 6] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        assert_eq!(
            // SAFETY: `data` holds two `x, y, z` positions.
            unsafe { acacia_line_renderer_set_positions(entity, data.as_ptr(), 2) },
            StatusCode::Ok
        );
        assert_eq!(acacia_line_renderer_set_start_width(entity, 0.25), StatusCode::Ok);
        assert_eq!(acacia_line_renderer_set_end_width(entity, 0.75), StatusCode::Ok);
        assert_eq!(
            acacia_line_renderer_set_start_color(entity, 0.2, 0.4, 0.6, 0.8),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_line_renderer_set_end_color(entity, 0.1, 0.3, 0.5, 0.9),
            StatusCode::Ok
        );
        assert_eq!(acacia_line_renderer_set_corner_vertices(entity, 4), StatusCode::Ok);
        assert_eq!(acacia_line_renderer_set_end_cap_vertices(entity, 3), StatusCode::Ok);
        assert_eq!(acacia_line_renderer_set_use_world_space(entity, 0), StatusCode::Ok);
        assert_eq!(acacia_line_renderer_set_alignment(entity, 1), StatusCode::Ok);
        assert_eq!(acacia_line_renderer_set_texture_mode(entity, 2), StatusCode::Ok);
        assert_eq!(acacia_line_renderer_set_loop_line(entity, 1), StatusCode::Ok);
        assert_eq!(
            acacia_line_renderer_set_loop_line(entity, 2),
            StatusCode::InvalidArgument
        );

        let mut count = -1;
        assert_eq!(
            acacia_line_renderer_get_point_count(entity, Out::from(&mut count)),
            StatusCode::Ok
        );
        assert_eq!(count, 2);

        let mut queried_count = -1;
        assert_eq!(
            // SAFETY: null with zero capacity queries the required point count.
            unsafe {
                acacia_line_renderer_get_positions(entity, std::ptr::null_mut(), 0, Out::from(&mut queried_count))
            },
            StatusCode::Ok
        );
        assert_eq!(queried_count, 2);

        let mut short = [0.0_f32; 3];
        assert_eq!(
            // SAFETY: `short` holds capacity 1.
            unsafe { acacia_line_renderer_get_positions(entity, short.as_mut_ptr(), 1, Out::from(&mut queried_count)) },
            StatusCode::InvalidArgument
        );
        assert_eq!(queried_count, 2);

        let mut out_positions = [0.0_f32; 6];
        assert_eq!(
            // SAFETY: `out_positions` holds capacity 2 (`6` floats).
            unsafe {
                acacia_line_renderer_get_positions(entity, out_positions.as_mut_ptr(), 2, Out::from(&mut queried_count))
            },
            StatusCode::Ok
        );
        assert_eq!(queried_count, 2);
        assert_eq!(out_positions, data);

        let mut start_width = 0.0_f32;
        let mut end_width = 0.0_f32;
        assert_eq!(
            acacia_line_renderer_get_start_width(entity, Out::from(&mut start_width)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_line_renderer_get_end_width(entity, Out::from(&mut end_width)),
            StatusCode::Ok
        );
        assert_eq!(start_width, 0.25);
        assert_eq!(end_width, 0.75);

        let (mut sr, mut sg, mut sb, mut sa) = (0.0, 0.0, 0.0, 0.0);
        assert_eq!(
            acacia_line_renderer_get_start_color(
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
            acacia_line_renderer_get_end_color(
                entity,
                Out::from(&mut er),
                Out::from(&mut eg),
                Out::from(&mut eb),
                Out::from(&mut ea),
            ),
            StatusCode::Ok
        );
        assert_eq!([er, eg, eb, ea], [0.1, 0.3, 0.5, 0.9]);

        let mut corners = -1;
        let mut caps = -1;
        let mut world_space = 99_u8;
        let mut alignment = -1;
        let mut texture_mode = -1;
        let mut loop_line = 99_u8;
        assert_eq!(
            acacia_line_renderer_get_corner_vertices(entity, Out::from(&mut corners)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_line_renderer_get_end_cap_vertices(entity, Out::from(&mut caps)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_line_renderer_get_use_world_space(entity, Out::from(&mut world_space)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_line_renderer_get_alignment(entity, Out::from(&mut alignment)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_line_renderer_get_texture_mode(entity, Out::from(&mut texture_mode)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_line_renderer_get_loop_line(entity, Out::from(&mut loop_line)),
            StatusCode::Ok
        );
        assert_eq!(
            (corners, caps, world_space, alignment, texture_mode, loop_line),
            (4, 3, 0, 1, 2, 1)
        );
    });
}

#[test]
fn deferred_loop_line_and_getters_read_through_overlay() {
    reset_dispatch_state();
    let mut world = setup_world();
    let entity = enter_world(&mut world, |scope| {
        let entity = create_entity_with_line(scope);
        let e = acacia_core::Entity::from(entity);

        enter_deferred();
        begin_script_overlay();

        assert_eq!(acacia_line_renderer_set_loop_line(entity, 1), StatusCode::Ok);
        assert_eq!(acacia_line_renderer_set_start_width(entity, 2.5), StatusCode::Ok);

        let mut loop_line = 0_u8;
        let mut width = 0.0_f32;
        assert_eq!(
            acacia_line_renderer_get_loop_line(entity, Out::from(&mut loop_line)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_line_renderer_get_start_width(entity, Out::from(&mut width)),
            StatusCode::Ok
        );
        assert_eq!(loop_line, 1);
        assert_eq!(width, 2.5);
        assert!(!scope.with_mut(|world| world.get_component::<LineRenderer>(e).unwrap().loop_line()));

        end_script_overlay();
        exit_deferred();
        entity
    })
    .expect("no world is bound");
    flush_core_commands(&mut world);

    let line = world
        .get_component::<LineRenderer>(acacia_core::Entity::from(entity))
        .unwrap();
    assert!(line.loop_line());
    assert_eq!(line.start_width(), 2.5);

    reset_dispatch_state();
}
