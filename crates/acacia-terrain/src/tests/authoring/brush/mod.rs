use super::*;

#[test]
fn smooth_defaults_match_spec() {
    let b = TerrainBrush::smooth();
    assert_eq!(b.radius, 4.0);
    assert_eq!(b.falloff, BrushFalloff::Smooth);
    assert_eq!(b.strength, 1.0);
    assert_eq!(b.shape, BrushShape::Circle);
}

#[test]
fn linear_falloff_drops_to_zero_at_edge() {
    let b = TerrainBrush {
        radius: 10.0,
        falloff: BrushFalloff::Linear,
        strength: 1.0,
        shape: BrushShape::Circle,
    };
    assert!((b.intensity_at(Vec2::ZERO) - 1.0).abs() < 1e-5);
    assert!((b.intensity_at(Vec2::new(5.0, 0.0)) - 0.5).abs() < 1e-5);
    assert_eq!(b.intensity_at(Vec2::new(10.0, 0.0)), 0.0);
    assert_eq!(b.intensity_at(Vec2::new(100.0, 0.0)), 0.0);
}

#[test]
fn smooth_falloff_is_smoothstep() {
    let b = TerrainBrush {
        radius: 1.0,
        falloff: BrushFalloff::Smooth,
        strength: 1.0,
        shape: BrushShape::Circle,
    };
    // smoothstep(0) = 1, smoothstep(1) = 0, monotonically
    // decreasing, with the half-value at t = 0.5.
    assert!((b.intensity_at(Vec2::ZERO) - 1.0).abs() < 1e-5);
    assert_eq!(b.intensity_at(Vec2::new(1.0, 0.0)), 0.0);
    let mid = b.intensity_at(Vec2::new(0.5, 0.0));
    assert!((mid - 0.5).abs() < 1e-5, "got {mid}");
}

#[test]
fn constant_falloff_returns_one_inside_zero_outside() {
    let b = TerrainBrush {
        radius: 4.0,
        falloff: BrushFalloff::Constant,
        strength: 1.0,
        shape: BrushShape::Circle,
    };
    assert_eq!(b.intensity_at(Vec2::ZERO), 1.0);
    assert_eq!(b.intensity_at(Vec2::new(3.99, 0.0)), 1.0);
    assert_eq!(b.intensity_at(Vec2::new(4.0, 0.0)), 0.0);
}

#[test]
fn square_shape_uses_chebyshev_distance() {
    let b = TerrainBrush {
        radius: 4.0,
        falloff: BrushFalloff::Constant,
        strength: 1.0,
        shape: BrushShape::Square,
    };
    // Corner of the bounding box; Euclidean distance ~5.7 (outside
    // a circle) but Chebyshev distance 4.0 (on the square's edge,
    // which is exclusive).
    assert_eq!(b.intensity_at(Vec2::new(4.0, 4.0)), 0.0);
    // Inside the square, outside the inscribed circle.
    assert_eq!(b.intensity_at(Vec2::new(3.0, 3.0)), 1.0);
}

#[test]
fn non_positive_radius_returns_zero() {
    let z = brush_intensity(0.0, &BrushFalloff::Constant, BrushShape::Circle, Vec2::ZERO);
    assert_eq!(z, 0.0);
    let z = brush_intensity(
        -1.0,
        &BrushFalloff::Constant,
        BrushShape::Circle,
        Vec2::ZERO,
    );
    assert_eq!(z, 0.0);
    let z = brush_intensity(
        f32::NAN,
        &BrushFalloff::Constant,
        BrushShape::Circle,
        Vec2::ZERO,
    );
    assert_eq!(z, 0.0);
    let z = brush_intensity(
        f32::INFINITY,
        &BrushFalloff::Constant,
        BrushShape::Circle,
        Vec2::ZERO,
    );
    assert_eq!(z, 0.0);
}

#[test]
fn non_finite_offset_returns_zero() {
    let i = brush_intensity(
        1.0,
        &BrushFalloff::Constant,
        BrushShape::Circle,
        Vec2::new(f32::NAN, 0.0),
    );
    assert_eq!(i, 0.0);
}

// -----------------------------------------------------------------
// Custom falloff
// -----------------------------------------------------------------

#[test]
fn custom_falloff_interpolates_between_samples() {
    let f = BrushFalloff::try_custom(&[(0.0, 1.0), (1.0, 0.0)]).unwrap();
    assert!((f.evaluate(0.0) - 1.0).abs() < 1e-5);
    assert!((f.evaluate(0.5) - 0.5).abs() < 1e-5);
    assert!((f.evaluate(1.0) - 0.0).abs() < 1e-5);
}

#[test]
fn custom_falloff_clamps_out_of_range() {
    let f = BrushFalloff::try_custom(&[(0.2, 0.9), (0.8, 0.1)]).unwrap();
    // Below first sample: clamps to first sample's intensity.
    assert_eq!(f.evaluate(-1.0), 0.9);
    assert_eq!(f.evaluate(0.0), 0.9);
    // Above last sample: clamps to last sample's intensity.
    assert_eq!(f.evaluate(0.95), 0.1);
    assert_eq!(f.evaluate(2.0), 0.1);
}

#[test]
fn custom_falloff_handles_duplicate_distances() {
    // Two samples at the same distance — must not divide by zero.
    let f = BrushFalloff::try_custom(&[(0.5, 1.0), (0.5, 0.0)]).unwrap();
    let v = f.evaluate(0.5);
    // Either endpoint is acceptable; ensure it's finite and in [0, 1].
    assert!(v.is_finite());
    assert!((0.0..=1.0).contains(&v));
}

#[test]
fn custom_falloff_empty_input_errors() {
    let err = BrushFalloff::try_custom(&[]).unwrap_err();
    assert_eq!(err, CustomFalloffError::Empty);
}

#[test]
fn custom_falloff_too_many_samples_errors() {
    let big = vec![(0.5, 0.5); MAX_CUSTOM_FALLOFF_SAMPLES + 1];
    let err = BrushFalloff::try_custom(&big).unwrap_err();
    assert!(matches!(
        err,
        CustomFalloffError::TooManySamples {
            got,
            max
        } if got == MAX_CUSTOM_FALLOFF_SAMPLES + 1 && max == MAX_CUSTOM_FALLOFF_SAMPLES
    ));
}

#[test]
fn custom_falloff_non_finite_sample_errors() {
    let err = BrushFalloff::try_custom(&[(0.0, 1.0), (f32::NAN, 0.0)]).unwrap_err();
    assert_eq!(err, CustomFalloffError::NonFiniteSample { index: 1 });
}

#[test]
fn custom_falloff_unsorted_distance_errors() {
    let err = BrushFalloff::try_custom(&[(0.5, 1.0), (0.2, 0.0)]).unwrap_err();
    assert_eq!(err, CustomFalloffError::UnsortedDistance { index: 1 });
}

// -----------------------------------------------------------------
// Property: intensity is always in [0, 1] (Phase Gate adjacent —
// sculpt/paint tools rely on this to keep their effects bounded.)
// -----------------------------------------------------------------

mod properties {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn intensity_stays_in_unit_interval(
            radius in 0.001f32..1_000.0,
            offset_x in -2_000.0f32..2_000.0,
            offset_y in -2_000.0f32..2_000.0,
            falloff_idx in 0u8..3,
        ) {
            let falloff = match falloff_idx {
                0 => BrushFalloff::Linear,
                1 => BrushFalloff::Smooth,
                _ => BrushFalloff::Constant,
            };
            let i_circle = brush_intensity(
                radius,
                &falloff,
                BrushShape::Circle,
                Vec2::new(offset_x, offset_y),
            );
            let i_square = brush_intensity(
                radius,
                &falloff,
                BrushShape::Square,
                Vec2::new(offset_x, offset_y),
            );
            prop_assert!((0.0..=1.0).contains(&i_circle), "circle: {i_circle}");
            prop_assert!((0.0..=1.0).contains(&i_square), "square: {i_square}");
        }
    }
}
