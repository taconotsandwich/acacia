use super::*;

#[test]
fn test_predict_stationary() {
    let feature = predict_trajectory(Vec3::ZERO, Vec3::ZERO, 0.0);

    for i in 0..4 {
        assert_eq!(feature.future_positions[i], Vec2::ZERO);
    }
}

#[test]
fn test_predict_forward() {
    let velocity = Vec3::new(0.0, 0.0, 5.0);
    let feature = predict_trajectory(velocity, Vec3::Z, 5.0);

    // All positions should be along the Z axis (mapped to Vec2 Y component).
    for i in 0..4 {
        let pos = feature.future_positions[i];
        assert!(pos.x.abs() < 1e-5, "expected x near 0, got {}", pos.x,);
        assert!(
            pos.y > 0.0,
            "expected positive z displacement at offset {}, got {}",
            i,
            pos.y,
        );
    }

    // Positions should increase monotonically.
    for i in 1..4 {
        assert!(
            feature.future_positions[i].y > feature.future_positions[i - 1].y,
            "positions should increase monotonically",
        );
    }

    // Facings should point along +Z (Vec2::Y in xz mapping).
    for i in 0..4 {
        let facing = feature.future_facings[i];
        assert!(
            (facing - Vec2::Y).length() < 1e-3,
            "expected facing ~(0,1), got {:?}",
            facing,
        );
    }
}
