use super::*;

#[test]
fn sprite_world_hit_inverse_handles_negative_scale() {
    // A flipped (negative-x scale) sprite still hits through the same
    // inverse: the det sign cancels.
    let size = Vec2::splat(1.0);
    let pivot = Vec2::splat(0.5);
    assert!(sprite_world_hit(
        Vec2::new(0.3, 0.3),
        Vec2::ZERO,
        0.0,
        Vec2::new(-1.0, 1.0),
        size,
        pivot,
    ));
    // Degenerate (zero) scale is a clean miss, never a divide-by-zero hit.
    assert!(!sprite_world_hit(
        Vec2::ZERO,
        Vec2::ZERO,
        0.0,
        Vec2::new(0.0, 1.0),
        size,
        pivot,
    ));
}

#[test]
fn canvas2d_world_hit_honors_rotation_and_degenerate_scale() {
    let transform = GlobalTransform2D {
        position: Vec2::new(1.0, -1.0),
        rotation: std::f32::consts::FRAC_PI_2,
        scale: Vec2::new(2.0, 1.0),
    };

    assert!(canvas2d_world_hit(
        Vec2::new(1.0, 0.5),
        &transform,
        [2.0, 2.0],
    ));
    assert!(!canvas2d_world_hit(
        Vec2::new(4.0, 0.5),
        &transform,
        [2.0, 2.0],
    ));
    assert!(!canvas2d_world_hit(
        Vec2::new(1.0, -1.0),
        &GlobalTransform2D {
            scale: Vec2::ZERO,
            ..transform
        },
        [2.0, 2.0],
    ));
}

#[test]
fn sprite_geometry_is_split_from_picker_orchestration() {
    let geometry_src = include_str!("../../world_view/geometry.rs");

    assert!(
        geometry_src.contains("pub(super) fn sprite_world_hit("),
        "2D picking geometry module must own sprite hit-test geometry"
    );
}
