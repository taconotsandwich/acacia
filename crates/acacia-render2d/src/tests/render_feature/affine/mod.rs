use super::*;
use acacia_core::Vector2;

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

fn approx_row(actual: [f32; 3], expected: [f32; 3]) {
    assert!(
        approx(actual[0], expected[0]) && approx(actual[1], expected[1]) && approx(actual[2], expected[2]),
        "row {actual:?} does not match expected {expected:?}"
    );
}

#[test]
fn affine_pure_translation_matches_simple_case() {
    // Identity rotation + scale = 1 reduces the affine to a pure
    // translate + sprite-size scale, matching the pre-TRS form so
    // existing scenes that don't set rotation/scale don't regress.
    let (r0, r1) = compose_affine(Vec2::new(2.0, 3.0), 0.0, Vec2::ONE, Vec2::new(0.5, 0.25));
    approx_row(r0, [0.5, 0.0, 2.0]);
    approx_row(r1, [0.0, 0.25, 3.0]);
}

#[test]
fn affine_zero_scale_produces_degenerate_matrix_preserving_translation() {
    // Pathological entity scale of (0, 0) collapses the rotated/scaled
    // submatrix to zero but still preserves the translation column.
    // Degeneracy is well-defined here so callers can pass scale.zero()
    // without producing NaN.
    let (r0, r1) = compose_affine(Vec2::new(5.0, -7.0), 0.0, Vec2::ZERO, Vec2::new(1.0, 1.0));
    approx_row(r0, [0.0, 0.0, 5.0]);
    approx_row(r1, [0.0, 0.0, -7.0]);
}

#[test]
fn affine_matches_explicit_formula_across_rotations() {
    // Lock in the documented `[cos·sx, -sin·sy, tx; sin·sx, cos·sy, ty]`
    // form across multiple rotations. Any sign flip, transposition, or
    // operand swap inside `compose_affine` breaks at least one row of
    // at least one case. Pairs with the GPU smoke test in
    // `tests/draw_smoke.rs` which validates the same convention through
    // an actual draw (independent reproduction of the same math).
    let cases = [
        (Vec2::ZERO, 0.0, Vec2::ONE, Vec2::ONE),
        (Vec2::new(1.5, -2.5), std::f32::consts::FRAC_PI_4, Vec2::ONE, Vec2::ONE),
        (Vec2::ZERO, std::f32::consts::FRAC_PI_2, Vec2::new(2.0, 0.5), Vec2::ONE),
        (
            Vec2::new(-3.0, 4.0),
            -std::f32::consts::FRAC_PI_2,
            Vec2::ONE,
            Vec2::new(0.5, 0.25),
        ),
        (Vec2::ZERO, std::f32::consts::PI, Vec2::ONE, Vec2::ONE),
    ];
    for (pos, rot, entity_scale, size) in cases {
        let (r0, r1) = compose_affine(pos, rot, entity_scale, size);
        let cos_r = rot.cos();
        let sin_r = rot.sin();
        let sx = entity_scale.x * size.x;
        let sy = entity_scale.y * size.y;
        approx_row(r0, [cos_r * sx, -sin_r * sy, pos.x]);
        approx_row(r1, [sin_r * sx, cos_r * sy, pos.y]);
    }
}

#[test]
fn affine_with_identity_rotation_and_scale_matches_legacy_form() {
    // Regression-proof: prior to the TRS rewrite the affine was
    //   row0 = [sprite_size_world.x, 0.0, position.x]
    //   row1 = [0.0, sprite_size_world.y, position.y]
    // For rotation=0, scale=ONE the new `compose_affine` must agree
    // exactly. If a future refactor flips a sign or swaps an axis,
    // this test fails before any existing scene visually regresses.
    for &(pos, size) in &[
        (Vec2::new(0.0, 0.0), Vec2::new(1.0, 1.0)),
        (Vec2::new(-3.5, 7.25), Vec2::new(0.5, 0.25)),
        (Vec2::new(100.0, 0.0), Vec2::new(2.0, 0.5)),
    ] {
        let (r0, r1) = compose_affine(pos, 0.0, Vec2::ONE, size);
        let legacy_row0 = [size.x, 0.0, pos.x];
        let legacy_row1 = [0.0, size.y, pos.y];
        approx_row(r0, legacy_row0);
        approx_row(r1, legacy_row1);
    }
}

#[test]
fn affine_rotation_around_non_centered_pivot() {
    // Lock in the pivot math: pivot is subtracted in the shader, so the
    // entity rotates around its (renderer-side) pivot point regardless
    // of where in the quad's [0,1]² the pivot lives. Manually walk a
    // bottom-left-pivoted (0, 0) corner through a 90° CCW rotation.
    let (r0, r1) = compose_affine(Vec2::new(10.0, 20.0), std::f32::consts::FRAC_PI_2, Vec2::ONE, Vec2::ONE);
    // Corner (0, 0) with pivot (0, 0) → pivoted (0, 0) → world = (tx, ty).
    let wx = r0[0] * 0.0 + r0[1] * 0.0 + r0[2];
    let wy = r1[0] * 0.0 + r1[1] * 0.0 + r1[2];
    assert!(approx(wx, 10.0) && approx(wy, 20.0));
    // Corner (1, 0) with pivot (0, 0) → pivoted (1, 0) → world.
    //   row0 = [0, -1, 10]; world.x = 0*1 + -1*0 + 10 = 10
    //   row1 = [1,  0, 20]; world.y = 1*1 +  0*0 + 20 = 21
    let wx = r0[0] * 1.0 + r0[1] * 0.0 + r0[2];
    let wy = r1[0] * 1.0 + r1[1] * 0.0 + r1[2];
    assert!(approx(wx, 10.0), "expected 10, got {wx}");
    assert!(approx(wy, 21.0), "expected 21, got {wy}");
}

#[test]
fn affine_scale_multiplies_sprite_size() {
    // Entity scale composes with sprite_size_world before the matrix
    // build, so a 2× scale stretches the quad to 2 × sprite size.
    let (r0, r1) = compose_affine(Vec2::ZERO, 0.0, Vec2::new(2.0, 3.0), Vec2::new(0.5, 0.5));
    approx_row(r0, [1.0, 0.0, 0.0]);
    approx_row(r1, [0.0, 1.5, 0.0]);
}

#[test]
fn affine_90_deg_rotation_maps_corner_correctly() {
    // CCW rotation by π/2 sends the local-right edge (corner.x = 1,
    // y = 0 in shader space) to world up. Pre-pivot subtraction in the
    // shader turns this into a vector `(0.5, -0.5)` after pivot
    // (0.5, 0.5); applying the matrix should map that vector to
    // `(0.5, 0.5)` in world space (since cos(π/2) = 0, sin(π/2) = 1).
    let (r0, r1) = compose_affine(Vec2::ZERO, std::f32::consts::FRAC_PI_2, Vec2::ONE, Vec2::ONE);
    // Apply matrix manually to pivoted corner (0.5, -0.5):
    //   world.x = r0[0] * 0.5 + r0[1] * -0.5 = 0 * 0.5 + (-1) * -0.5 = 0.5
    //   world.y = r1[0] * 0.5 + r1[1] * -0.5 = 1 * 0.5 + 0 * -0.5 = 0.5
    let world_x = r0[0] * 0.5 + r0[1] * -0.5 + r0[2];
    let world_y = r1[0] * 0.5 + r1[1] * -0.5 + r1[2];
    assert!(approx(world_x, 0.5), "expected world_x=0.5, got {world_x}");
    assert!(approx(world_y, 0.5), "expected world_y=0.5, got {world_y}");
}

#[test]
fn affine_180_deg_rotation_negates_axes() {
    // cos(π) = -1, sin(π) = 0. With scale = 1 the matrix becomes
    // [-1 0 tx; 0 -1 ty], which negates both axes around the pivot —
    // the same as a vertical+horizontal mirror.
    let (r0, r1) = compose_affine(Vec2::new(4.0, 8.0), std::f32::consts::PI, Vec2::ONE, Vec2::ONE);
    approx_row(r0, [-1.0, 0.0, 4.0]);
    approx_row(r1, [0.0, -1.0, 8.0]);
}

#[test]
fn affine_rotation_plus_scale_compose() {
    // Combined transform: scale (2, 0.5), then rotate 90° CCW, translate (3, 4).
    // Matrix should be:
    //   [ cos·sx -sin·sy tx ] = [ 0   -0.5  3 ]
    //   [ sin·sx  cos·sy ty ]   [ 2    0    4 ]
    let (r0, r1) = compose_affine(
        Vec2::new(3.0, 4.0),
        std::f32::consts::FRAC_PI_2,
        Vec2::new(2.0, 0.5),
        Vec2::ONE,
    );
    approx_row(r0, [0.0, -0.5, 3.0]);
    approx_row(r1, [2.0, 0.0, 4.0]);
}

#[test]
fn sprite_instance_normalizes_an_offset_region_by_each_atlas_dimension() {
    let atlas = TextureAtlas {
        width: 128,
        height: 256,
        ..Default::default()
    };
    let sprite = crate::engine::sprite_from_atlas(
        Handle::new(AssetId::NIL),
        Rect::from_min_max(Vector2::new(16.0, 32.0), Vector2::new(48.0, 96.0)),
        Vec2::splat(0.5),
        100.0,
    );
    let instance = build_instance(
        &crate::engine::sprite_renderer_from_handle(Handle::new(AssetId::NIL)),
        Vec2::ZERO,
        0.0,
        Vec2::ONE,
        &sprite,
        &atlas,
        0,
        0,
    );

    assert_eq!(instance.region_uv, [8192, 8192, 24576, 24576]);
}

#[test]
fn quad_bounds_enclose_transformed_corners_around_an_offset_pivot() {
    let bounds = quad_bounds(([2.0, -4.0, 10.0], [3.0, 6.0, -5.0]), Vec2::new(0.25, 0.5));

    assert_eq!(bounds.min(), Vector2::new(7.5, -8.75));
    assert_eq!(bounds.max(), Vector2::new(13.5, 0.25));
}
