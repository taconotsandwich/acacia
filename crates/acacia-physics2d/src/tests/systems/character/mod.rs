use super::*;

#[test]
fn shape_to_query_capsule() {
    let shape = CharacterShape2D::Capsule {
        half_height: 0.5,
        radius: 0.3,
    };
    let query = shape_to_query(&shape).expect("the shape has a collider form");
    assert!(matches!(
        query,
        crate::components::ColliderShape2D::Capsule { half_height, radius }
            if (half_height - 0.5).abs() < 1e-6 && (radius - 0.3).abs() < 1e-6
    ));
}

#[test]
fn shape_to_query_box() {
    let shape = CharacterShape2D::Box {
        half_extents: Vector2::ONE,
    };
    let query = shape_to_query(&shape).expect("the shape has a collider form");
    assert!(matches!(query, crate::components::ColliderShape2D::Box { half_extents } if half_extents == Vector2::ONE));
}
