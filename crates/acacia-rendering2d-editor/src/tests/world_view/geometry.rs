use super::*;
use acacia_core::Vector2;
use acacia_core::engine::ToGlam;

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
    let transform = acacia_ecs::Transform2D::identity()
        .with_local_position(Vector2::new(1.0, -1.0))
        .with_local_rotation(std::f32::consts::FRAC_PI_2)
        .with_local_scale(Vector2::new(2.0, 1.0))
        .to_world();

    assert!(canvas2d_world_hit(Vec2::new(1.0, 0.5), &transform, [2.0, 2.0],));
    assert!(!canvas2d_world_hit(Vec2::new(4.0, 0.5), &transform, [2.0, 2.0],));
    assert!(!canvas2d_world_hit(
        Vec2::new(1.0, -1.0),
        &acacia_ecs::engine::world_transform_2d(transform.position().to_glam(), transform.rotation(), Vec2::ZERO),
        [2.0, 2.0],
    ));
}
