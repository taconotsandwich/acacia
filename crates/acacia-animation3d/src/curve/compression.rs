#[cfg(any(feature = "authoring", test))]
use super::storage::{AclKeys, CurveKeys};
#[cfg(any(feature = "authoring", test))]
use super::{AnimationCurve, CurveValue, InterpolationMode};

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum CurveCompressionError {
    #[error("curve error limit must be finite and nonnegative")]
    InvalidErrorLimit,
    #[error("invalid animation curve: {0}")]
    InvalidCurve(String),
    #[error("compress from the lossless source, not an already compressed curve")]
    AlreadyCompressed,
    #[error("ACL encoding failed: {0}")]
    Codec(#[from] acacia_acl::Error),
}

#[cfg(any(feature = "authoring", test))]
impl<T: CurveValue> AnimationCurve<T> {
    /// Encode values by key index, keeping exact times and shared interpolation.
    /// Zero error or a payload that cannot save space retains lossless source keys.
    pub fn compressed(&self, max_error: f32) -> Result<Self, CurveCompressionError> {
        if !max_error.is_finite() || max_error < 0.0 {
            return Err(CurveCompressionError::InvalidErrorLimit);
        }
        let CurveKeys::Lossless(source) = &self.keys else {
            return Err(CurveCompressionError::AlreadyCompressed);
        };
        self.keys
            .validate()
            .map_err(CurveCompressionError::InvalidCurve)?;
        if max_error == 0.0 || source.is_empty() {
            return Ok(self.clone());
        }
        let values: Vec<_> = source.iter().map(|key| key.value.components()).collect();
        let magnitude = values
            .iter()
            .flatten()
            .map(|value| f64::from(value.abs()))
            .fold(1.0_f64, f64::max);
        // Catmull-Rom amplifies endpoint errors by at most 1.25; shortest-arc
        // slerp by pi/2 within one hemisphere. Leave fourfold headroom and a
        // separate float-rounding allowance, preserving the previous contract.
        let rounding = if self.interpolation == InterpolationMode::Step {
            0.0
        } else {
            64.0 * f64::from(f32::EPSILON) * magnitude * (T::COMPONENTS as f64).sqrt()
        };
        let budget = (f64::from(max_error) - rounding) / 4.0;
        if budget <= 0.0 {
            return Ok(self.clone());
        }
        // Scalar precision is component-wise. Quaternion normalization can
        // amplify it, so verify decoded values/arcs and tighten if needed.
        let initial = (budget / (T::COMPONENTS as f64).sqrt()) as f32;
        for precision in [initial, initial * 0.125, 0.0] {
            let packed = AclKeys {
                times: source.iter().map(|key| key.time).collect(),
                values: acacia_acl::Keyframes::encode(&values, T::COMPONENTS, precision)?,
            };
            if packed.values.as_bytes().len() + 16 >= T::COMPONENTS * 4 * source.len() {
                return Ok(self.clone());
            }
            let mut previous = None;
            let valid = source.iter().enumerate().all(|(index, key)| {
                let Some(decoded) = packed.value::<T>(index) else {
                    return false;
                };
                let arc = previous.is_none_or(|(original, decoded_previous)| {
                    self.interpolation == InterpolationMode::Step
                        || T::preserves_arc(original, key.value, decoded_previous, decoded)
                });
                previous = Some((key.value, decoded));
                key.value.error(decoded) <= budget && arc
            });
            if valid {
                return Ok(Self {
                    keys: CurveKeys::Acl(packed),
                    interpolation: self.interpolation,
                });
            }
        }
        Ok(self.clone())
    }
}
