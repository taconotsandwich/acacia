use super::storage::{CurveKeys, QuantizedKeys};
use super::{AnimationCurve, CurveValue, InterpolationMode};

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum CurveCompressionError {
    #[error("curve error limit must be finite and nonnegative")]
    InvalidErrorLimit,
    #[error("invalid animation curve: {0}")]
    InvalidCurve(String),
    #[error("compress from the lossless source, not an already compressed curve")]
    AlreadyCompressed,
}

impl<T: CurveValue> AnimationCurve<T> {
    /// Quantize values with a per-curve error limit. Time and interpolation are
    /// unchanged. If the bound or encoded-size test fails, retain lossless keys.
    /// Zero requests lossless storage. Compression never stacks quantization.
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

        let mut bounds = vec![[f32::INFINITY, f32::NEG_INFINITY]; T::COMPONENTS];
        for key in source {
            for (bounds, component) in bounds.iter_mut().zip(key.value.components()) {
                bounds[0] = bounds[0].min(component);
                bounds[1] = bounds[1].max(component);
            }
        }
        let mut packed = QuantizedKeys {
            times: source.iter().map(|key| key.time).collect(),
            bounds,
            values: Vec::new(),
        };
        let stride = packed.stride();
        // Both representations share exact f32 times. Account conservatively
        // for the quantized ranges and collection headers before choosing it.
        if stride * source.len() + T::COMPONENTS * 8 + 16 >= T::COMPONENTS * 4 * source.len() {
            return Ok(self.clone());
        }
        packed.values.reserve(stride * source.len());
        for key in source {
            for ([min, max], value) in packed.bounds.iter().copied().zip(key.value.components()) {
                if min == max {
                    continue;
                }
                let normalized =
                    (f64::from(value) - f64::from(min)) / (f64::from(max) - f64::from(min));
                let code = (normalized * 65535.0).round().clamp(0.0, 65535.0) as u16;
                packed.values.extend_from_slice(&code.to_le_bytes());
            }
        }
        // Linear/step weights have absolute sum <= 1; Catmull-Rom's is <= 1.25.
        // Shortest-arc quaternion interpolation stays inside a hemisphere, with
        // endpoint perturbation amplification bounded by pi/2. A factor of four
        // plus a separate f32 rounding allowance covers these shared samplers.
        let magnitude = packed
            .bounds
            .iter()
            .flatten()
            .map(|value| f64::from(value.abs()))
            .fold(1.0_f64, f64::max);
        let rounding = if self.interpolation == InterpolationMode::Step {
            0.0
        } else {
            64.0 * f64::from(f32::EPSILON) * magnitude * (T::COMPONENTS as f64).sqrt()
        };
        let budget = (f64::from(max_error) - rounding) / 4.0;
        if budget < 0.0 {
            return Ok(self.clone());
        }
        let mut previous = None;
        for (index, key) in source.iter().enumerate() {
            let Some(decoded) = packed.value::<T>(index) else {
                return Ok(self.clone());
            };
            if key.value.error(decoded) > budget {
                return Ok(self.clone());
            }
            if let Some((original, decoded_previous)) = previous {
                if self.interpolation != InterpolationMode::Step
                    && !T::preserves_arc(original, key.value, decoded_previous, decoded)
                {
                    // Near a 180-degree rotation a tiny perturbation can select
                    // the other shortest arc. Keep that curve lossless.
                    return Ok(self.clone());
                }
            }
            previous = Some((key.value, decoded));
        }
        Ok(Self {
            keys: CurveKeys::Quantized(packed),
            interpolation: self.interpolation,
        })
    }
}
