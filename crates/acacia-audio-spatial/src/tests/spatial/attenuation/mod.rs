use super::*;
use proptest::prelude::*;

const EPSILON: f32 = 0.001;

proptest! {
    #[test]
    fn attenuation_model_bounds_proptest(
        d in 0.001f32..1000.0f32,
        min in 0.5f32..10.0f32,
        max_extra in 1.0f32..200.0f32,
    ) {
        let max = min + max_extra;
        let models = [
            AudioAttenuationMode::Linear,
            AudioAttenuationMode::Inverse,
            AudioAttenuationMode::InverseSquared,
            AudioAttenuationMode::Logarithmic,
        ];
        for model in &models {
            let gain = crate::engine::attenuation_gain(model, d, min, max);
            prop_assert!(
                (0.0..=1.0).contains(&gain),
                "attenuation {:?} at d={d} min={min} max={max} gave gain={gain} outside [0,1]",
                model,
            );
        }
    }
}

#[test]
fn linear_at_min_distance() {
    let model = AudioAttenuationMode::Linear;
    let gain = crate::engine::attenuation_gain(&model, 1.0, 1.0, 10.0);
    assert!((gain - 1.0).abs() < EPSILON, "expected 1.0, got {gain}");
}

#[test]
fn linear_at_max_distance() {
    let model = AudioAttenuationMode::Linear;
    let gain = crate::engine::attenuation_gain(&model, 10.0, 1.0, 10.0);
    assert!((gain - 0.0).abs() < EPSILON, "expected 0.0, got {gain}");
}

#[test]
fn linear_at_midpoint() {
    let model = AudioAttenuationMode::Linear;
    let gain = crate::engine::attenuation_gain(&model, 5.5, 1.0, 10.0);
    assert!((gain - 0.5).abs() < EPSILON, "expected 0.5, got {gain}");
}

#[test]
fn linear_beyond_max() {
    let model = AudioAttenuationMode::Linear;
    let gain = crate::engine::attenuation_gain(&model, 100.0, 1.0, 10.0);
    assert!((gain - 0.0).abs() < EPSILON, "expected 0.0 (clamped), got {gain}");
}

#[test]
fn inverse_at_min() {
    let model = AudioAttenuationMode::Inverse;
    let gain = crate::engine::attenuation_gain(&model, 1.0, 1.0, 10.0);
    assert!((gain - 1.0).abs() < EPSILON, "expected 1.0, got {gain}");
}

#[test]
fn inverse_at_double_min() {
    let model = AudioAttenuationMode::Inverse;
    let gain = crate::engine::attenuation_gain(&model, 2.0, 1.0, 10.0);
    assert!((gain - 0.5).abs() < EPSILON, "expected 0.5, got {gain}");
}

#[test]
fn inverse_squared_at_min() {
    let model = AudioAttenuationMode::InverseSquared;
    let gain = crate::engine::attenuation_gain(&model, 1.0, 1.0, 10.0);
    assert!((gain - 1.0).abs() < EPSILON, "expected 1.0, got {gain}");
}

#[test]
fn inverse_squared_at_double() {
    let model = AudioAttenuationMode::InverseSquared;
    let gain = crate::engine::attenuation_gain(&model, 2.0, 1.0, 10.0);
    assert!((gain - 0.25).abs() < EPSILON, "expected 0.25, got {gain}");
}

#[test]
fn logarithmic_at_min() {
    let model = AudioAttenuationMode::Logarithmic;
    let gain = crate::engine::attenuation_gain(&model, 1.0, 1.0, 10.0);
    // ln(1/1) = 0, result = 1.0 - 0 / ln(10/1) = 1.0
    assert!((gain - 1.0).abs() < EPSILON, "expected 1.0, got {gain}");
}

#[test]
fn custom_curve_interpolation() {
    let model = AudioAttenuationMode::Custom {
        curve: vec![(1.0, 1.0).into(), (5.0, 0.5).into(), (10.0, 0.0).into()],
    };
    // distance 3.0 is between (1.0, 1.0) and (5.0, 0.5)
    // t = (3.0 - 1.0) / (5.0 - 1.0) = 0.5
    // gain = 1.0 + 0.5 * (0.5 - 1.0) = 0.75
    let gain = crate::engine::attenuation_gain(&model, 3.0, 1.0, 10.0);
    assert!((gain - 0.75).abs() < EPSILON, "expected 0.75, got {gain}");
}
