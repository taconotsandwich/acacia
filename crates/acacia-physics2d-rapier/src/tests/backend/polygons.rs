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
