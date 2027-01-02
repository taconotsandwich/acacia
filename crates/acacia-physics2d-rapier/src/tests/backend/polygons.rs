use super::*;
use acacia_core::engine::EntityBits;

#[test]
fn convex_polygons_in_either_winding_keep_a_single_shape() {
    let vertices = vec![
        Vector2::new(-1.0, -1.0),
        Vector2::new(1.0, -1.0),
        Vector2::new(1.0, 1.0),
        Vector2::new(-1.0, 1.0),
    ];
    let reversed = vertices.iter().rev().copied().collect();
    for vertices in [vertices, reversed] {
        let collider = build_rapier_collider(&polygon(vertices)).unwrap();
        assert!(collider.shape().as_convex_polygon().is_some());
        assert!(
            collider
                .shape()
                .contains_local_point(acacia_physics_rapier::dim2::vec2_to_rapier(Vector2::ZERO))
        );
        assert!(
            !collider
                .shape()
                .contains_local_point(acacia_physics_rapier::dim2::vec2_to_rapier(Vector2::splat(2.0)))
        );
    }
}

#[test]
fn invalid_polygon_outlines_are_skipped() {
    for vertices in [
        vec![],
        vec![Vector2::ZERO, Vector2::UNIT_X],
        vec![Vector2::ZERO, Vector2::UNIT_X, Vector2::new(f32::NAN, 1.0)],
        vec![Vector2::ZERO, Vector2::UNIT_X, Vector2::new(2.0, 0.0)],
        // A non-adjacent edge touches the middle of the bottom edge.
        vec![
            Vector2::ZERO,
            Vector2::new(2.0, 0.0),
            Vector2::new(2.0, 2.0),
            Vector2::UNIT_X,
            Vector2::new(0.0, 2.0),
        ],
        // Non-adjacent edges overlap on the bottom edge.
        vec![
            Vector2::ZERO,
            Vector2::new(3.0, 0.0),
            Vector2::new(3.0, 2.0),
            Vector2::new(1.0, 0.0),
            Vector2::new(2.0, 0.0),
            Vector2::new(0.0, 2.0),
        ],
    ] {
        assert!(
            build_rapier_collider(&polygon(vertices.clone())).is_none(),
            "invalid outline should be skipped: {vertices:?}"
        );
    }
}

#[test]
fn triangle_polygon_collider_is_built_in_both_windings() {
    let ccw = vec![Vector2::ZERO, Vector2::new(2.0, 0.0), Vector2::new(0.0, 2.0)];
    let cw: Vec<Vector2> = ccw.iter().rev().copied().collect();
    for vertices in [ccw, cw] {
        let mut backend = RapierBackend2D::new();
        let entity = Entity::new(1, 1);
        backend.sync_entity(
            entity,
            &Rigidbody2D::default(),
            Vector2::ZERO,
            0.0,
            Some(&polygon(vertices)),
        );
        backend.step(1.0 / 60.0, Vector2::ZERO);
        assert!(backend.has_collider(entity));
        assert!(
            backend
                .point_inside(Vector2::new(0.5, 0.5), PhysicsQueryFilter2D::default())
                .iter()
                .any(|hit| hit.entity == entity)
        );
        assert!(
            backend
                .point_inside(Vector2::new(2.0, 2.0), PhysicsQueryFilter2D::default())
                .is_empty()
        );
    }
}

#[test]
fn concave_dart_polygon_keeps_notch_empty() {
    let ccw = vec![
        Vector2::new(2.0, 2.0),
        Vector2::ZERO,
        Vector2::new(2.0, -2.0),
        Vector2::new(1.0, 0.0),
    ];
    let cw: Vec<Vector2> = ccw.iter().rev().copied().collect();
    for vertices in [ccw, cw] {
        let mut backend = RapierBackend2D::new();
        let entity = Entity::new(2, 1);
        backend.sync_entity(
            entity,
            &Rigidbody2D::default(),
            Vector2::ZERO,
            0.0,
            Some(&polygon(vertices)),
        );
        backend.step(1.0 / 60.0, Vector2::ZERO);
        assert!(backend.has_collider(entity));
        assert!(
            backend
                .point_inside(Vector2::new(1.0, 0.5), PhysicsQueryFilter2D::default())
                .iter()
                .any(|hit| hit.entity == entity)
        );
        assert!(
            backend
                .point_inside(Vector2::new(1.5, 0.0), PhysicsQueryFilter2D::default())
                .is_empty(),
            "concave notch should stay outside the decomposed collider"
        );
    }
}

#[test]
fn off_origin_crossing_polygon_is_skipped() {
    let bowtie = vec![
        Vector2::new(1.0, -10.0),
        Vector2::new(4.0, -10.0),
        Vector2::new(2.0, -11.0),
        Vector2::new(2.0, -9.0),
    ];
    let mut backend = RapierBackend2D::new();
    let entity = Entity::new(3, 1);
    backend.sync_entity(
        entity,
        &Rigidbody2D::default(),
        Vector2::ZERO,
        0.0,
        Some(&polygon(bowtie)),
    );
    assert!(
        !backend.has_collider(entity),
        "self-intersecting off-origin outline should be skipped"
    );
}

#[test]
fn convex_polygons_with_collinear_edge_vertex_keep_a_single_shape_in_both_windings() {
    let ccw = vec![
        Vector2::new(-1.0, -1.0),
        Vector2::new(0.0, -1.0),
        Vector2::new(1.0, -1.0),
        Vector2::new(1.0, 1.0),
        Vector2::new(-1.0, 1.0),
    ];
    let cw: Vec<Vector2> = ccw.iter().rev().copied().collect();
    for vertices in [ccw, cw] {
        let mut backend = RapierBackend2D::new();
        let entity = Entity::new(4, 1);
        backend.sync_entity(
            entity,
            &Rigidbody2D::default(),
            Vector2::ZERO,
            0.0,
            Some(&polygon(vertices)),
        );
        assert!(backend.has_collider(entity));
        let collider = backend.collider(entity).expect("collider present");
        assert!(collider.shape().as_convex_polygon().is_some());
    }
}

/// A backend holding one radius-1 circle collider centred at (5, 0).
fn backend_with_target_circle() -> (RapierBackend2D, Entity) {
    let mut backend = RapierBackend2D::new();
    let target = Entity::new(5, 1);
    backend.sync_entity(
        target,
        &Rigidbody2D::default(),
        Vector2::new(5.0, 0.0),
        0.0,
        Some(&circle(1.0)),
    );
    backend.step(1.0 / 60.0, Vector2::ZERO);
    (backend, target)
}

fn unit_square() -> ColliderShape2D {
    ColliderShape2D::Polygon {
        vertices: vec![
            Vector2::new(-0.5, -0.5),
            Vector2::new(0.5, -0.5),
            Vector2::new(0.5, 0.5),
            Vector2::new(-0.5, 0.5),
        ],
    }
}

fn vertical_edge() -> ColliderShape2D {
    ColliderShape2D::Edge {
        points: vec![Vector2::new(0.0, -1.0), Vector2::new(0.0, 1.0)],
    }
}

#[test]
fn polygon_and_edge_query_shapes_cast_against_colliders() {
    let (backend, target) = backend_with_target_circle();
    // The circle's near surface is at x = 4: the square's leading side
    // (x = 0.5) reaches it after 3.5, the edge (x = 0) after 4.
    for (shape, expected) in [(unit_square(), 3.5), (vertical_edge(), 4.0)] {
        let hit = backend
            .shape_cast(
                &shape,
                Vector2::ZERO,
                0.0,
                Vector2::UNIT_X,
                10.0,
                PhysicsQueryFilter2D::default(),
            )
            .unwrap_or_else(|| panic!("{shape:?} should hit the circle"));
        assert_eq!(hit.entity, target);
        assert!(
            (hit.distance - expected).abs() < 0.05,
            "{shape:?}: expected distance {expected}, got {}",
            hit.distance
        );
    }
}

#[test]
fn polygon_and_edge_query_shapes_push_out_of_colliders() {
    let (backend, _) = backend_with_target_circle();
    // Both sit with their right side at x = 4.5, 0.5 inside the circle, so
    // the push moves them back along -X.
    for (shape, origin) in [
        (unit_square(), Vector2::new(4.0, 0.0)),
        (vertical_edge(), Vector2::new(4.5, 0.0)),
    ] {
        let push = backend.depenetration(&shape, origin, 0.0, 0.01, PhysicsQueryFilter2D::default());
        assert!(
            push.x < -0.4 && push.y.abs() < 0.05,
            "{shape:?}: expected a push along -X, got {push:?}"
        );
    }
}

#[test]
fn query_shapes_rapier_refuses_give_no_hit_and_no_push() {
    let (backend, _) = backend_with_target_circle();
    let centre = Vector2::new(5.0, 0.0);
    for shape in [
        ColliderShape2D::Polygon {
            vertices: vec![Vector2::ZERO, Vector2::UNIT_X],
        },
        ColliderShape2D::Edge {
            points: vec![Vector2::ZERO],
        },
    ] {
        assert!(
            backend
                .shape_cast(
                    &shape,
                    centre,
                    0.0,
                    Vector2::UNIT_X,
                    10.0,
                    PhysicsQueryFilter2D::default()
                )
                .is_none(),
            "{shape:?} has no rapier shape, so it hits nothing"
        );
        assert_eq!(
            backend.depenetration(&shape, centre, 0.0, 0.01, PhysicsQueryFilter2D::default()),
            Vector2::ZERO,
            "{shape:?} has no rapier shape, so it is never pushed"
        );
    }
}
