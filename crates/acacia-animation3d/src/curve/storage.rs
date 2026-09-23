use serde::{Deserialize, Serialize};

use super::{CurveValue, Keyframe};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) enum CurveKeys<T: Serialize> {
    Lossless(Vec<Keyframe<T>>),
    Quantized(QuantizedKeys),
}

/// Times stay exact: changing time quantization would change step boundaries.
/// Nonconstant components use fixed-width little-endian u16 codes. Constant
/// components have one value in the bounds and consume no per-key bytes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct QuantizedKeys {
    pub(super) times: Vec<f32>,
    pub(super) bounds: Vec<[f32; 2]>,
    pub(super) values: Vec<u8>,
}

impl<T: Serialize> CurveKeys<T> {
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Lossless(keys) => keys.len(),
            Self::Quantized(keys) => keys.times.len(),
        }
    }

    pub(super) fn time(&self, index: usize) -> f32 {
        match self {
            Self::Lossless(keys) => keys[index].time,
            Self::Quantized(keys) => keys.times[index],
        }
    }

    pub(super) fn search(&self, time: f32) -> Result<usize, usize> {
        match self {
            Self::Lossless(keys) => keys.binary_search_by(|key| key.time.total_cmp(&time)),
            Self::Quantized(keys) => keys.times.binary_search_by(|key| key.total_cmp(&time)),
        }
    }

    /// Number of keys at or before `time` under total order.
    pub(super) fn count_at_or_before(&self, time: f32) -> usize {
        match self {
            Self::Lossless(keys) => keys.partition_point(|key| key.time.total_cmp(&time).is_le()),
            Self::Quantized(keys) => keys
                .times
                .partition_point(|key| key.total_cmp(&time).is_le()),
        }
    }
}

impl<T: CurveValue> CurveKeys<T> {
    #[cfg(all(feature = "runtime", any(feature = "authoring", test)))]
    pub(super) fn window(&self, range: std::ops::Range<usize>) -> Self {
        match self {
            Self::Lossless(keys) => Self::Lossless(keys[range].to_vec()),
            Self::Quantized(keys) => {
                let stride = keys.stride();
                Self::Quantized(QuantizedKeys {
                    times: keys.times[range.clone()].to_vec(),
                    bounds: keys.bounds.clone(),
                    values: keys.values[range.start * stride..range.end * stride].to_vec(),
                })
            }
        }
    }

    pub(super) fn value(&self, index: usize) -> T {
        match self {
            Self::Lossless(keys) => keys[index].value,
            Self::Quantized(keys) => keys.value(index).expect("quantized curve was validated"),
        }
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        if let Self::Quantized(keys) = self {
            keys.validate::<T>()?;
        }
        for index in 0..self.len() {
            let time = self.time(index);
            if !time.is_finite() || time < 0.0 || index > 0 && time <= self.time(index - 1) {
                return Err(format!(
                    "key {index} has a non-finite, negative, or non-increasing time"
                ));
            }
            if !self.value(index).valid() {
                return Err(format!("key {index} has an invalid value"));
            }
        }
        Ok(())
    }
}

impl QuantizedKeys {
    pub(super) fn stride(&self) -> usize {
        self.bounds
            .iter()
            .filter(|bounds| bounds[0] != bounds[1])
            .count()
            * 2
    }

    pub(super) fn value<T: CurveValue>(&self, index: usize) -> Option<T> {
        if index >= self.times.len() {
            return None;
        }
        let mut offset = index.checked_mul(self.stride())?;
        let mut components = [0.0; 4];
        for (component, [min, max]) in self.bounds.iter().copied().enumerate() {
            components[component] = if min == max {
                min
            } else {
                let code = u16::from_le_bytes(
                    self.values
                        .get(offset..offset.checked_add(2)?)?
                        .try_into()
                        .ok()?,
                );
                offset += 2;
                (f64::from(min) + (f64::from(max) - f64::from(min)) * f64::from(code) / 65535.0)
                    as f32
            };
        }
        T::from_components(components)
    }

    fn validate<T: CurveValue>(&self) -> Result<(), String> {
        if self.bounds.len() != T::COMPONENTS || self.times.is_empty() {
            return Err("quantized curve has invalid component or key count".into());
        }
        if self
            .bounds
            .iter()
            .any(|[min, max]| !min.is_finite() || !max.is_finite() || min > max)
        {
            return Err("quantized curve bounds must be finite and ordered".into());
        }
        if self.times.len().checked_mul(self.stride()) != Some(self.values.len()) {
            return Err("quantized curve byte count does not match its keys and components".into());
        }
        for index in 0..self.times.len() {
            if self.value::<T>(index).is_none() {
                return Err(format!("quantized key {index} is outside the value domain"));
            }
        }
        Ok(())
    }
}
