use super::*;

#[cfg(feature = "editor-package-acacia-rendering2d")]
#[test]
fn world_space_canvas_2d_surface_detects_local_placement_before_tick() {
    let mut r = ContributionView::new(256, 256);
    let placement = r.app.world.spawn();
    r.app.world.add_component(
        placement,
        LocalTransform2D {
            position: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    let entity = r.app.world.spawn();
    r.app
        .world
        .add_component(entity, world_space_canvas(placement, [2.0, 2.0], 0));
    r.entity_to_node.insert(entity, "canvas".to_string());

    assert!(
        r.has_2d_editor_surface(),
        "asset preview must choose the 2D path before transform propagation runs"
    );
}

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

#[cfg(feature = "editor-package-acacia-rendering2d")]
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
