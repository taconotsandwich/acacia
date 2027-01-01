//! The polygon and edge shapes, whose points travel in a buffer beside the
//! shape.

use acacia_core::Vector2;
use acacia_core::engine::ToGlam;
use acacia_physics2d::ColliderShape2D;
use acacia_physics2d_ffi::collider::{acacia_collider2d_get_shape_points, acacia_collider2d_set_shape};
use acacia_physics2d_ffi::ffi_types::FfiColliderShapeKind2D;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::script_commands::{
    begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, flush_core_commands, take_commands,
};

use super::collider::{circle, circle_collider, get_points, get_shape, live_shape, set_shape, shape, spawn_collider};
use super::{reset_dispatch_state, setup_world};

#[test]
fn deferred_edge_points_read_through_and_flush() {
    reset_dispatch_state();
    let mut world = setup_world();
    let entity = spawn_collider(&mut world, circle_collider(1.0));
    enter_world(&mut world, |scope| {
        enter_deferred();
        begin_script_overlay();
        let points = [Vector2::new(-4.0, 3.0), Vector2::ZERO, Vector2::new(4.0, 0.0)];
        let edge = shape(FfiColliderShapeKind2D::EDGE);
        assert_eq!(set_shape(entity, &edge, &points), StatusCode::Ok);
        assert_eq!(get_shape(entity), Ok((edge, 3)));
        assert_eq!(get_points(entity), Ok(points.to_vec()));
        scope.with_mut(|world| {
            assert_eq!(live_shape(world, entity), ColliderShape2D::Circle { radius: 1.0 });
        });

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);
        assert_eq!(get_points(entity), Ok(points.to_vec()));
        scope.with_mut(|world| {
            assert_eq!(
                live_shape(world, entity),
                ColliderShape2D::Edge {
                    points: points.to_vec(),
                }
            );
        });

        reset_dispatch_state();
    })
    .expect("no world is bound");
}

/// Sets `kind` from each `(pointer, count)` buffer, which must all be refused,
/// and checks the circle collider stays, immediately and deferred.
fn assert_point_buffers_refused(kind: FfiColliderShapeKind2D, buffers: &[(*const Vector2, i32)]) {
    reset_dispatch_state();
    let mut world = setup_world();
    let entity = spawn_collider(&mut world, circle_collider(1.0));
    enter_world(&mut world, |scope| {
        for deferred in [false, true] {
            if deferred {
                enter_deferred();
                begin_script_overlay();
            }
            for &(pointer, count) in buffers {
                assert_eq!(
                    // SAFETY: each non-null `pointer` holds `count` points.
                    unsafe { acacia_collider2d_set_shape(entity, Some(&shape(kind)), pointer, count) },
                    StatusCode::InvalidArgument,
                    "{count} points"
                );
                assert_eq!(get_shape(entity), Ok((circle(1.0), 0)), "{count} points");
            }
            end_script_overlay();
            exit_deferred();
            assert!(take_commands().is_empty(), "a rejected write must not be queued");
            scope.with_mut(|world| {
                flush_core_commands(world);
                assert_eq!(live_shape(world, entity), ColliderShape2D::Circle { radius: 1.0 });
            });
        }
        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn edge_points_reject_invalid_input_without_replacing_the_collider() {
    let point = [Vector2::ZERO];
    let nonfinite = [Vector2::ZERO, Vector2::new(f32::NAN, 1.0)];
    assert_point_buffers_refused(
        FfiColliderShapeKind2D::EDGE,
        &[
            (std::ptr::null(), -1),
            (std::ptr::null(), 0),
            (std::ptr::null(), 2),
            (point.as_ptr(), 1),
            (nonfinite.as_ptr(), 2),
        ],
    );
}

#[test]
fn polygon_vertices_reject_invalid_input_without_replacing_the_collider() {
    let segment = [Vector2::ZERO, Vector2::UNIT_X];
    let nonfinite = [Vector2::ZERO, Vector2::UNIT_X, Vector2::new(0.0, f32::INFINITY)];
    assert_point_buffers_refused(
        FfiColliderShapeKind2D::POLYGON,
        &[
            (std::ptr::null(), -1),
            (std::ptr::null(), 0),
            (std::ptr::null(), 3),
            (segment.as_ptr(), 2),
            (nonfinite.as_ptr(), 3),
        ],
    );
}

#[test]
fn polygon_and_edge_buffers_are_checked_pairs() {
    reset_dispatch_state();
    let mut world = setup_world();
    let entity = spawn_collider(&mut world, circle_collider(1.0));
    enter_world(&mut world, |_| {
        let polygon = shape(FfiColliderShapeKind2D::POLYGON);
        let edge = shape(FfiColliderShapeKind2D::EDGE);
        let null = std::ptr::null::<Vector2>();
        let mut out = [Vector2::splat(f32::NAN); 3];

        // SAFETY: a negative or null buffer is refused before it is read.
        let status = unsafe { acacia_collider2d_set_shape(entity, Some(&polygon), null, -1) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "points: negative length -1");
        // SAFETY: as above.
        let status = unsafe { acacia_collider2d_set_shape(entity, Some(&polygon), null, 3) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "points: null pointer with length 3");
        // SAFETY: as above.
        let status = unsafe { acacia_collider2d_set_shape(entity, Some(&edge), null, -1) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "points: negative length -1");
        // SAFETY: a negative length is refused before `out` is written.
        let status = unsafe { acacia_collider2d_get_shape_points(entity, out.as_mut_ptr(), -1) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_points: negative length -1");
        // SAFETY: a null buffer is refused before it is written.
        let status = unsafe { acacia_collider2d_get_shape_points(entity, std::ptr::null_mut(), 2) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "out_points: null pointer with length 2");

        let vertices = [Vector2::ZERO, Vector2::new(2.0, 0.0), Vector2::new(0.0, 2.0)];
        assert_eq!(set_shape(entity, &polygon, &vertices), StatusCode::Ok);
        // SAFETY: `out` holds 3 writable points.
        let status = unsafe { acacia_collider2d_get_shape_points(entity, out.as_mut_ptr(), 3) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, vertices);
    })
    .expect("no world is bound");
}

#[test]
fn shape_points_are_read_with_the_count_get_shape_reports() {
    reset_dispatch_state();
    let mut world = setup_world();
    let entity = spawn_collider(&mut world, circle_collider(1.0));
    enter_world(&mut world, |_| {
        let mut out = [Vector2::splat(f32::NAN); 5];
        // SAFETY: `out` holds 5 writable points, so 1 fits.
        let status = unsafe { acacia_collider2d_get_shape_points(entity, out.as_mut_ptr(), 1) };
        assert_eq!(status, StatusCode::InvalidArgument, "a circle has no points");
        assert_eq!(get_points(entity), Ok(Vec::new()));

        let square = [Vector2::ZERO, Vector2::UNIT_X, Vector2::ONE, Vector2::UNIT_Y];
        assert_eq!(
            set_shape(entity, &shape(FfiColliderShapeKind2D::POLYGON), &square),
            StatusCode::Ok
        );
        for count in [3, 5] {
            // SAFETY: `out` holds 5 writable points, so `count` fit.
            let status = unsafe { acacia_collider2d_get_shape_points(entity, out.as_mut_ptr(), count) };
            assert_eq!(status, StatusCode::InvalidArgument, "{count} slots");
            assert_eq!(
                peek_last_error(),
                "shape point count differs from acacia_collider2d_get_shape"
            );
            assert!(
                out.iter().all(|point| point.to_glam().is_nan()),
                "a refused read writes nothing"
            );
        }
        assert_eq!(get_points(entity), Ok(square.to_vec()));
    })
    .expect("no world is bound");
}
