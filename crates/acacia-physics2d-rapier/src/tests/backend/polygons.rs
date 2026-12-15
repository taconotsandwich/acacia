use super::*;

#[test]
fn convex_polygons_in_either_winding_keep_a_single_shape() {
    let vertices = vec![
        Vec2::new(-1.0, -1.0),
        Vec2::new(1.0, -1.0),
        Vec2::new(1.0, 1.0),
        Vec2::new(-1.0, 1.0),
    ];
    let reversed = vertices.iter().rev().copied().collect();
    for vertices in [vertices, reversed] {
        let collider = build_rapier_collider(&Collider2D::polygon(vertices), None).unwrap();
        assert!(collider.shape().as_convex_polygon().is_some());
        assert!(
            collider
                .shape()
                .contains_local_point(acacia_physics_rapier::dim2::vec2_to_rapier(Vec2::ZERO))
        );
        assert!(
            !collider
                .shape()
                .contains_local_point(acacia_physics_rapier::dim2::vec2_to_rapier(Vec2::splat(2.0)))
        );
    }
}

#[test]
fn invalid_polygon_outlines_are_skipped() {
    for vertices in [
        vec![],
        vec![Vec2::ZERO, Vec2::X],
        vec![Vec2::ZERO, Vec2::X, Vec2::new(f32::NAN, 1.0)],
        vec![Vec2::ZERO, Vec2::X, Vec2::new(2.0, 0.0)],
        // A non-adjacent edge touches the middle of the bottom edge.
        vec![
            Vec2::ZERO,
            Vec2::new(2.0, 0.0),
            Vec2::new(2.0, 2.0),
            Vec2::X,
            Vec2::new(0.0, 2.0),
        ],
        // Non-adjacent edges overlap on the bottom edge.
        vec![
            Vec2::ZERO,
            Vec2::new(3.0, 0.0),
            Vec2::new(3.0, 2.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(2.0, 0.0),
            Vec2::new(0.0, 2.0),
        ],
    ] {
        assert!(
            build_rapier_collider(&Collider2D::polygon(vertices.clone()), None).is_none(),
            "invalid outline should be skipped: {vertices:?}"
        );
    }
}

#[test]
fn triangle_polygon_collider_is_built_in_both_windings() {
    let ccw = vec![Vec2::ZERO, Vec2::new(2.0, 0.0), Vec2::new(0.0, 2.0)];
    let cw: Vec<Vec2> = ccw.iter().rev().copied().collect();
    for vertices in [ccw, cw] {
        let mut backend = RapierBackend2D::new();
        let entity = Entity::new(1, 1);
        backend.sync_entity(
            entity,
            &Rigidbody2D::default(),
            Vec2::ZERO,
            0.0,
            Some(&Collider2D::polygon(vertices)),
            None,
        );
        backend.step(1.0 / 60.0, Vec2::ZERO);
        assert!(backend.has_collider(entity));
        assert!(
            backend
                .point_inside(Vec2::new(0.5, 0.5), PhysicsQueryFilter2D::default())
                .iter()
                .any(|hit| hit.entity == entity)
        );
        assert!(
            backend
                .point_inside(Vec2::new(2.0, 2.0), PhysicsQueryFilter2D::default())
                .is_empty()
        );
    }
}

#[test]
fn concave_dart_polygon_keeps_notch_empty() {
    let ccw = vec![
        Vec2::new(2.0, 2.0),
        Vec2::ZERO,
        Vec2::new(2.0, -2.0),
        Vec2::new(1.0, 0.0),
    ];
    let cw: Vec<Vec2> = ccw.iter().rev().copied().collect();
    for vertices in [ccw, cw] {
        let mut backend = RapierBackend2D::new();
        let entity = Entity::new(2, 1);
        backend.sync_entity(
            entity,
            &Rigidbody2D::default(),
            Vec2::ZERO,
            0.0,
            Some(&Collider2D::polygon(vertices)),
            None,
        );
        backend.step(1.0 / 60.0, Vec2::ZERO);
        assert!(backend.has_collider(entity));
        assert!(
            backend
                .point_inside(Vec2::new(1.0, 0.5), PhysicsQueryFilter2D::default())
                .iter()
                .any(|hit| hit.entity == entity)
        );
        assert!(
            backend
                .point_inside(Vec2::new(1.5, 0.0), PhysicsQueryFilter2D::default())
                .is_empty(),
            "concave notch should stay outside the decomposed collider"
        );
    }
}

#[test]
fn off_origin_crossing_polygon_is_skipped() {
    let bowtie = vec![
        Vec2::new(1.0, -10.0),
        Vec2::new(4.0, -10.0),
        Vec2::new(2.0, -11.0),
        Vec2::new(2.0, -9.0),
    ];
    let mut backend = RapierBackend2D::new();
    let entity = Entity::new(3, 1);
    backend.sync_entity(
        entity,
        &Rigidbody2D::default(),
        Vec2::ZERO,
        0.0,
        Some(&Collider2D::polygon(bowtie)),
        None,
    );
    assert!(
        !backend.has_collider(entity),
        "self-intersecting off-origin outline should be skipped"
    );
}

#[test]
fn convex_polygons_with_collinear_edge_vertex_keep_a_single_shape_in_both_windings() {
    let ccw = vec![
        Vec2::new(-1.0, -1.0),
        Vec2::new(0.0, -1.0),
        Vec2::new(1.0, -1.0),
        Vec2::new(1.0, 1.0),
        Vec2::new(-1.0, 1.0),
    ];
    let cw: Vec<Vec2> = ccw.iter().rev().copied().collect();
    for vertices in [ccw, cw] {
        let mut backend = RapierBackend2D::new();
        let entity = Entity::new(4, 1);
        backend.sync_entity(
            entity,
            &Rigidbody2D::default(),
            Vec2::ZERO,
            0.0,
            Some(&Collider2D::polygon(vertices)),
            None,
        );
        assert!(backend.has_collider(entity));
        let collider = backend.get_collider(entity).expect("collider present");
        assert!(collider.shape().as_convex_polygon().is_some());
    }
}
