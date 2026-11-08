use super::*;
use acacia_physics2d::ffi::extended_colliders::{
    acacia_edge_collider_2d_get_point_count, acacia_edge_collider_2d_get_points,
    acacia_edge_collider_2d_set_points, acacia_polygon_collider_2d_get_vertices,
    acacia_polygon_collider_2d_set,
};
use acacia_physics2d::ffi::types::COLLIDER_2D_TYPE_EDGE;

#[test]
fn deferred_edge_points_read_through_and_flush() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = Entity::from(entity);
        scope.with_mut(|world| world.add_component(e, Collider2D::circle(1.0)));

        enter_deferred();
        begin_script_overlay();
        let points = [-4.0, 3.0, 0.0, 0.0, 4.0, 0.0];
        assert_eq!(
            // SAFETY: `points` holds 3 `(x, y)` pairs.
            unsafe { acacia_edge_collider_2d_set_points(entity, points.as_ptr(), 3) },
            StatusCode::Ok
        );
        assert_eq!(
            written(|out| acacia_collider_2d_get_type(entity, out)),
            Ok(COLLIDER_2D_TYPE_EDGE)
        );
        assert_eq!(
            written(|out| acacia_edge_collider_2d_get_point_count(entity, out)),
            Ok(3)
        );
        let mut out = [99.0; 6];
        assert_eq!(
            // SAFETY: `out` holds 3 writable `(x, y)` pairs, so 2 fit.
            unsafe { acacia_edge_collider_2d_get_points(entity, out.as_mut_ptr(), 2) },
            2
        );
        assert_eq!(&out[..4], &points[..4]);
        assert_eq!(&out[4..], &[99.0, 99.0]);
        scope.with_mut(|world| {
            assert!(matches!(
                world.get_component::<Collider2D>(e).as_deref(),
                Some(Collider2D::Circle { .. })
            ));
        });

        end_script_overlay();
        exit_deferred();
        scope.with_mut(flush_core_commands);
        assert_eq!(
            // SAFETY: `out` holds 3 writable `(x, y)` pairs.
            unsafe { acacia_edge_collider_2d_get_points(entity, out.as_mut_ptr(), 3) },
            3
        );
        assert_eq!(out, points);
        scope.with_mut(|world| {
            assert_eq!(
                world.get_component::<Collider2D>(e).as_deref(),
                Some(&Collider2D::edge(vec![
                    Vec2::new(-4.0, 3.0),
                    Vec2::ZERO,
                    Vec2::new(4.0, 0.0),
                ]))
            );
        });

        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn edge_points_reject_invalid_input_without_replacing_the_collider() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |scope| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = Entity::from(entity);
        scope.with_mut(|world| world.add_component(e, Collider2D::circle(1.0)));
        let point = [0.0, 0.0];
        let nonfinite = [0.0, 0.0, f32::NAN, 1.0];

        for deferred in [false, true] {
            if deferred {
                enter_deferred();
                begin_script_overlay();
            }
            for (pointer, count) in [
                (std::ptr::null(), -1),
                (std::ptr::null(), 0),
                (std::ptr::null(), 2),
                (point.as_ptr(), 1),
                (nonfinite.as_ptr(), 2),
            ] {
                assert_eq!(
                    // SAFETY: each non-null `pointer` holds `count` `(x, y)` pairs.
                    unsafe { acacia_edge_collider_2d_set_points(entity, pointer, count) },
                    StatusCode::InvalidArgument
                );
                assert_eq!(
                    written(|out| acacia_collider_2d_get_type(entity, out)),
                    Ok(COLLIDER_2D_TYPE_CIRCLE)
                );
            }
            end_script_overlay();
            exit_deferred();
            scope.with_mut(|world| {
                flush_core_commands(world);
                assert_eq!(
                    world.get_component::<Collider2D>(e).as_deref(),
                    Some(&Collider2D::circle(1.0))
                );
            });
        }

        reset_dispatch_state();
    })
    .expect("no world is bound");
}

#[test]
fn polygon_and_edge_buffers_are_checked_pairs() {
    reset_dispatch_state();
    let mut world = setup_world();
    enter_world(&mut world, |_| {
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let null = std::ptr::null::<f32>();
        let mut out = [99.0; 4];

        // SAFETY: a negative or null buffer is refused before it is read.
        let status = unsafe { acacia_polygon_collider_2d_set(entity, null, -1) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "vertices_ptr: negative length -1");
        // SAFETY: as above.
        let status = unsafe { acacia_polygon_collider_2d_set(entity, null, 3) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            peek_last_error(),
            "vertices_ptr: null pointer with length 3"
        );
        // SAFETY: as above.
        let status = unsafe { acacia_edge_collider_2d_set_points(entity, null, -1) };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "points_ptr: negative length -1");
        // SAFETY: a negative length is refused before `out` is written.
        let count =
            unsafe { acacia_polygon_collider_2d_get_vertices(entity, out.as_mut_ptr(), -1) };
        assert_eq!(count, 0);
        assert_eq!(peek_last_error(), "out_buf: negative length -1");
        // SAFETY: a null buffer is refused before it is written.
        let count = unsafe { acacia_edge_collider_2d_get_points(entity, std::ptr::null_mut(), 2) };
        assert_eq!(count, 0);
        assert_eq!(peek_last_error(), "out_buf: null pointer with length 2");

        let vertices = [0.0, 0.0, 2.0, 0.0, 0.0, 2.0];
        // SAFETY: `vertices` holds 3 `(x, y)` pairs.
        let status = unsafe { acacia_polygon_collider_2d_set(entity, vertices.as_ptr(), 3) };
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: `out` holds 2 writable `(x, y)` pairs.
        let count = unsafe { acacia_polygon_collider_2d_get_vertices(entity, out.as_mut_ptr(), 2) };
        assert_eq!(count, 2);
        assert_eq!(out, vertices[..4]);
    })
    .expect("no world is bound");
}
