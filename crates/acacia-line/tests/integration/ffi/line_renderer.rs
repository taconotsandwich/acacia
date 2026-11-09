use std::mem::MaybeUninit;

use acacia_ecs::world::World;
use acacia_line::LineRendererData;
use acacia_line::ffi::{
    acacia_line_renderer3d_get_position, acacia_line_renderer3d_set_alignment,
    acacia_line_renderer3d_set_end_color, acacia_line_renderer3d_set_end_width,
    acacia_line_renderer3d_set_point_count, acacia_line_renderer3d_set_position,
    acacia_line_renderer3d_set_positions, acacia_line_renderer3d_set_start_color,
    acacia_line_renderer3d_set_start_width, acacia_line_renderer3d_set_texture_mode,
};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::entity::acacia_entity_create;
use acacia_scripting_core::ffi::world_ptr::{WorldScope, enter_world};
use acacia_scripting_core::script_commands::{
    begin_script_overlay, clear_commands, end_script_overlay, enter_deferred, exit_deferred,
    flush_core_commands,
};
use acacia_scripting_core::{FfiEntity, StatusCode};

fn setup_world() -> World {
    let mut world = World::new();
    world.register_component::<LineRendererData>("LineRendererData");
    world
}

fn create_entity_with_line(scope: &mut WorldScope) -> FfiEntity {
    let entity = acacia_entity_create();
    let e = acacia_core::Entity::from(entity);
    scope.with_mut(|world| world.add_component(e, LineRendererData::default()));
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
    let mut x = MaybeUninit::uninit();
    let mut y = MaybeUninit::uninit();
    let mut z = MaybeUninit::uninit();
    let status = acacia_line_renderer3d_get_position(
        entity,
        index,
        Some(&mut x),
        Some(&mut y),
        Some(&mut z),
    );
    // SAFETY: the export writes all three slots before it returns Ok.
    (status == StatusCode::Ok)
        .then(|| unsafe { glam::Vec3::new(x.assume_init(), y.assume_init(), z.assume_init()) })
}

fn reset_dispatch_state() {
    exit_deferred();
    end_script_overlay();
    clear_commands();
}

#[test]
fn set_point_count_and_position() {
    with_line_entity(|entity| {
        let status = acacia_line_renderer3d_set_point_count(entity, 3);
        assert_eq!(status, StatusCode::Ok);

        let status = acacia_line_renderer3d_set_position(entity, 1, 5.0, 6.0, 7.0);
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(
            get_position(entity, 1),
            Some(glam::Vec3::new(5.0, 6.0, 7.0))
        );
    });
}

#[test]
fn set_position_out_of_bounds() {
    with_line_entity(|entity| {
        acacia_line_renderer3d_set_point_count(entity, 2);
        let status = acacia_line_renderer3d_set_position(entity, 5, 1.0, 2.0, 3.0);
        assert_eq!(status, StatusCode::InvalidArgument);
    });
}

#[test]
fn bulk_set_positions() {
    with_line_entity(|entity| {
        let data: [f32; 9] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
        // SAFETY: `data` holds three `x, y, z` positions.
        let status = unsafe { acacia_line_renderer3d_set_positions(entity, data.as_ptr(), 3) };
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(
            get_position(entity, 2),
            Some(glam::Vec3::new(7.0, 8.0, 9.0))
        );
    });
}

#[test]
fn bulk_set_positions_rejects_bad_buffers() {
    with_line_entity(|entity| {
        let data: [f32; 6] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        assert_eq!(
            // SAFETY: `data` is a live, aligned `[f32; 6]`, so it holds the two `x, y, z`
            // positions the count 2 asks to read.
            unsafe { acacia_line_renderer3d_set_positions(entity, data.as_ptr(), 2) },
            StatusCode::Ok
        );

        // SAFETY: the export rejects these buffers before it reads them.
        let status = unsafe { acacia_line_renderer3d_set_positions(entity, data.as_ptr(), -1) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "ptr: negative length -1");

        // SAFETY: as above.
        let status = unsafe { acacia_line_renderer3d_set_positions(entity, std::ptr::null(), 2) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "ptr: null pointer with length 2");

        let misaligned = data.as_ptr().cast::<u8>().wrapping_add(1).cast::<f32>();
        // SAFETY: as above.
        let status = unsafe { acacia_line_renderer3d_set_positions(entity, misaligned, 1) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "ptr: misaligned pointer for alignment 4");

        // The rejected calls left the points alone.
        assert_eq!(
            get_position(entity, 1),
            Some(glam::Vec3::new(4.0, 5.0, 6.0))
        );

        // Null with a zero count is an empty buffer and clears the line.
        assert_eq!(
            // SAFETY: a null pointer with a zero count is an empty buffer, which the export
            // never reads.
            unsafe { acacia_line_renderer3d_set_positions(entity, std::ptr::null(), 0) },
            StatusCode::Ok
        );
        assert_eq!(get_position(entity, 0), None);
    });
}

#[test]
fn get_position_rejects_null_outputs() {
    with_line_entity(|entity| {
        acacia_line_renderer3d_set_point_count(entity, 1);
        let mut x = MaybeUninit::uninit();
        let mut y = MaybeUninit::uninit();
        let status =
            acacia_line_renderer3d_get_position(entity, 0, Some(&mut x), Some(&mut y), None);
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

        assert_eq!(
            acacia_line_renderer3d_set_point_count(entity, 2),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_line_renderer3d_set_position(entity, 1, 4.0, 5.0, 6.0),
            StatusCode::Ok
        );

        assert_eq!(get_position(entity, 1).map(|p| p.x), Some(4.0));
        let stored = scope.with_mut(|world| {
            world
                .get_component::<LineRendererData>(e)
                .unwrap()
                .points
                .len()
        });
        assert_eq!(stored, 0);

        end_script_overlay();
        exit_deferred();
        entity
    })
    .expect("no world is bound");
    flush_core_commands(&mut world);

    let e = acacia_core::Entity::from(entity);
    let points = &world.get_component::<LineRendererData>(e).unwrap().points;
    assert_eq!(points.len(), 2);
    assert_eq!(points[1], glam::Vec3::new(4.0, 5.0, 6.0));

    reset_dispatch_state();
}

#[test]
fn set_widths_and_colors() {
    with_line_entity(|entity| {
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
    });
}

#[test]
fn no_component_returns_error() {
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_entity_create();

        let status = acacia_line_renderer3d_set_start_width(entity, 1.0);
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

        let status = acacia_line_renderer3d_set_start_width(entity, 1.0);
        assert_eq!(status, StatusCode::EntityDead);
    })
    .expect("no world is bound");
}

#[test]
fn invalid_alignment_returns_error() {
    with_line_entity(|entity| {
        let status = acacia_line_renderer3d_set_alignment(entity, 99);
        assert_eq!(status, StatusCode::InvalidArgument);
    });
}

#[test]
fn invalid_texture_mode_returns_error() {
    with_line_entity(|entity| {
        let status = acacia_line_renderer3d_set_texture_mode(entity, 99);
        assert_eq!(status, StatusCode::InvalidArgument);
    });
}
