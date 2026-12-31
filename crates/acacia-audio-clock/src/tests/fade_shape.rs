use super::*;

const SHAPES: [FadeShape; 4] = [
    FadeShape::Linear,
    FadeShape::EaseIn,
    FadeShape::EaseOut,
    FadeShape::SCurve,
];

#[test]
fn every_shape_runs_from_nothing_to_the_full_level() {
    for shape in SHAPES {
        assert!(crate::engine::sample_fade(shape, 0.0).abs() < 1e-6, "{shape:?}");
        assert!((crate::engine::sample_fade(shape, 1.0) - 1.0).abs() < 1e-6, "{shape:?}");
    }
}

#[test]
fn each_shape_follows_its_easing_between_the_ends() {
    assert_eq!(FadeShape::default(), FadeShape::Linear);
    assert_eq!(crate::engine::sample_fade(FadeShape::Linear, 0.25), 0.25);
    assert_eq!(crate::engine::sample_fade(FadeShape::EaseIn, 0.5), 0.25);
    assert_eq!(crate::engine::sample_fade(FadeShape::EaseOut, 0.5), 0.75);
    // Smoothstep: t * t * (3 - 2 * t).
    assert!((crate::engine::sample_fade(FadeShape::SCurve, 0.25) - 0.156_25).abs() < 1e-4);
    assert!((crate::engine::sample_fade(FadeShape::SCurve, 0.5) - 0.5).abs() < 1e-4);
}
