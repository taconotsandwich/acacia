use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum AttenuationModel {
    Linear,
    Inverse,
    InverseSquared,
    Logarithmic,
    /// Custom curve: Vec of (distance, gain) pairs, linearly interpolated.
    Custom {
        curve: Vec<(f32, f32)>,
    },
}

impl AttenuationModel {
    /// Evaluate attenuation at a given distance.
    /// Returns a gain value in [0.0, 1.0].
    pub fn evaluate(&self, distance: f32, min_distance: f32, max_distance: f32) -> f32 {
        let distance = distance.clamp(min_distance, max_distance);
        let range = max_distance - min_distance;
        if range <= 0.0 {
            return 1.0;
        }

        match self {
            AttenuationModel::Linear => 1.0 - (distance - min_distance) / range,
            AttenuationModel::Inverse => min_distance / distance,
            AttenuationModel::InverseSquared => {
                let ratio = min_distance / distance;
                ratio * ratio
            }
            AttenuationModel::Logarithmic => {
                let ln_ratio = (max_distance / min_distance).ln();
                if ln_ratio <= 0.0 {
                    return 1.0;
                }
                (1.0 - (distance / min_distance).ln() / ln_ratio).clamp(0.0, 1.0)
            }
            AttenuationModel::Custom { curve } => {
                if curve.is_empty() {
                    return 1.0;
                }
                if curve.len() == 1 {
                    return curve[0].1;
                }
                if distance <= curve[0].0 {
                    return curve[0].1;
                }
                if distance >= curve[curve.len() - 1].0 {
                    return curve[curve.len() - 1].1;
                }
                for i in 0..curve.len() - 1 {
                    let (d0, g0) = curve[i];
                    let (d1, g1) = curve[i + 1];
                    if distance >= d0 && distance <= d1 {
                        let t = (distance - d0) / (d1 - d0);
                        return g0 + t * (g1 - g0);
                    }
                }
                curve[curve.len() - 1].1
            }
        }
    }
}

#[cfg(test)]
mod tests {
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
                AttenuationModel::Linear,
                AttenuationModel::Inverse,
                AttenuationModel::InverseSquared,
                AttenuationModel::Logarithmic,
            ];
            for model in &models {
                let gain = model.evaluate(d, min, max);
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
        let model = AttenuationModel::Linear;
        let gain = model.evaluate(1.0, 1.0, 10.0);
        assert!((gain - 1.0).abs() < EPSILON, "expected 1.0, got {gain}");
    }

    #[test]
    fn linear_at_max_distance() {
        let model = AttenuationModel::Linear;
        let gain = model.evaluate(10.0, 1.0, 10.0);
        assert!((gain - 0.0).abs() < EPSILON, "expected 0.0, got {gain}");
    }

    #[test]
    fn linear_at_midpoint() {
        let model = AttenuationModel::Linear;
        let gain = model.evaluate(5.5, 1.0, 10.0);
        assert!((gain - 0.5).abs() < EPSILON, "expected 0.5, got {gain}");
    }

    #[test]
    fn linear_beyond_max() {
        let model = AttenuationModel::Linear;
        let gain = model.evaluate(100.0, 1.0, 10.0);
        assert!(
            (gain - 0.0).abs() < EPSILON,
            "expected 0.0 (clamped), got {gain}"
        );
    }

    #[test]
    fn inverse_at_min() {
        let model = AttenuationModel::Inverse;
        let gain = model.evaluate(1.0, 1.0, 10.0);
        assert!((gain - 1.0).abs() < EPSILON, "expected 1.0, got {gain}");
    }

    #[test]
    fn inverse_at_double_min() {
        let model = AttenuationModel::Inverse;
        let gain = model.evaluate(2.0, 1.0, 10.0);
        assert!((gain - 0.5).abs() < EPSILON, "expected 0.5, got {gain}");
    }

    #[test]
    fn inverse_squared_at_min() {
        let model = AttenuationModel::InverseSquared;
        let gain = model.evaluate(1.0, 1.0, 10.0);
        assert!((gain - 1.0).abs() < EPSILON, "expected 1.0, got {gain}");
    }

    #[test]
    fn inverse_squared_at_double() {
        let model = AttenuationModel::InverseSquared;
        let gain = model.evaluate(2.0, 1.0, 10.0);
        assert!((gain - 0.25).abs() < EPSILON, "expected 0.25, got {gain}");
    }

    #[test]
    fn logarithmic_at_min() {
        let model = AttenuationModel::Logarithmic;
        let gain = model.evaluate(1.0, 1.0, 10.0);
        // ln(1/1) = 0, result = 1.0 - 0 / ln(10/1) = 1.0
        assert!((gain - 1.0).abs() < EPSILON, "expected 1.0, got {gain}");
    }

    #[test]
    fn custom_curve_interpolation() {
        let model = AttenuationModel::Custom {
            curve: vec![(1.0, 1.0), (5.0, 0.5), (10.0, 0.0)],
        };
        // distance 3.0 is between (1.0, 1.0) and (5.0, 0.5)
        // t = (3.0 - 1.0) / (5.0 - 1.0) = 0.5
        // gain = 1.0 + 0.5 * (0.5 - 1.0) = 0.75
        let gain = model.evaluate(3.0, 1.0, 10.0);
        assert!((gain - 0.75).abs() < EPSILON, "expected 0.75, got {gain}");
    }
}
