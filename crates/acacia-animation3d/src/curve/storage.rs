use serde::{Deserialize, Serialize};

use super::{CurveValue, Keyframe};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) enum CurveKeys<T: Serialize> {
    Lossless(Vec<Keyframe<T>>),
    Acl(AclKeys),
}

/// Times stay exact: changing time quantization would change step boundaries.
/// ACL stores values by key index; Acacia retains the timestamp/interpolation contract.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct AclKeys {
    pub(super) times: Vec<f32>,
    pub(super) values: acacia_acl::Keyframes,
}

impl<T: Serialize> CurveKeys<T> {
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Lossless(keys) => keys.len(),
            Self::Acl(keys) => keys.times.len(),
        }
    }

    pub(super) fn time(&self, index: usize) -> f32 {
        match self {
            Self::Lossless(keys) => keys[index].time,
            Self::Acl(keys) => keys.times[index],
        }
    }

    pub(super) fn search(&self, time: f32) -> Result<usize, usize> {
        match self {
            Self::Lossless(keys) => keys.binary_search_by(|key| key.time.total_cmp(&time)),
            Self::Acl(keys) => keys.times.binary_search_by(|key| key.total_cmp(&time)),
        }
    }

    /// Number of keys at or before `time` under total order.
    pub(super) fn count_at_or_before(&self, time: f32) -> usize {
        match self {
            Self::Lossless(keys) => keys.partition_point(|key| key.time.total_cmp(&time).is_le()),
            Self::Acl(keys) => keys
                .times
                .partition_point(|key| key.total_cmp(&time).is_le()),
        }
    }
}

impl<T: CurveValue> CurveKeys<T> {
    #[cfg(all(feature = "runtime", any(feature = "authoring", test)))]
    pub(super) fn window(&self, range: std::ops::Range<usize>) -> Result<Self, String> {
        Ok(match self {
            Self::Lossless(keys) => Self::Lossless(keys[range].to_vec()),
            Self::Acl(keys) => {
                // Repack decoded components without another lossy pass. Do not
                // normalize quaternions here: their public sampler does that once.
                let values: Vec<_> = range
                    .clone()
                    .map(|index| keys.values.key(index).expect("validated key index"))
                    .collect();
                Self::Acl(AclKeys {
                    times: keys.times[range].to_vec(),
                    values: acacia_acl::Keyframes::encode(&values, T::COMPONENTS, 0.0)
                        .map_err(|error| error.to_string())?,
                })
            }
        })
    }

    pub(super) fn value(&self, index: usize) -> T {
        match self {
            Self::Lossless(keys) => keys[index].value,
            Self::Acl(keys) => keys.value(index).expect("ACL curve was validated"),
        }
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        if let Self::Acl(keys) = self {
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

impl AclKeys {
    pub(super) fn value<T: CurveValue>(&self, index: usize) -> Option<T> {
        T::from_components(self.values.key(index)?)
    }

    fn validate<T: CurveValue>(&self) -> Result<(), String> {
        if self.values.components() != T::COMPONENTS || self.times.len() != self.values.len() {
            return Err("ACL curve component or key count mismatch".into());
        }
        for index in 0..self.times.len() {
            if self.value::<T>(index).is_none() {
                return Err(format!("ACL key {index} is outside the value domain"));
            }
        }
        Ok(())
    }
}
