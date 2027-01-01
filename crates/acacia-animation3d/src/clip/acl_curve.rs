use std::any::Any;
use std::marker::PhantomData;
use std::sync::Arc;

use acacia_core::engine::ToScript;
use acacia_core::{Quaternion, Vector3};
use acacia_curve::{Curve, CurveBacking, CurveExtrapolation, CurveInterpolation, CurveKey};
use glam::Quat;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::acl_keyframes::{AclCodecError, Keyframes};

pub(crate) const CURVE_MAGIC: u32 = 0x4355_5256;
pub(crate) const CURVE_FORMAT: u16 = 0;

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum CurveCompressionError {
    #[error("curve error limit must be finite and nonnegative")]
    InvalidErrorLimit,
    #[error("invalid animation curve: {0}")]
    InvalidCurve(String),
    #[error("compress from the lossless source, not an already compressed curve")]
    AlreadyCompressed,
    #[error("ACL encoding failed: {0}")]
    Codec(#[from] AclCodecError),
}

mod sealed {
    pub trait Sealed {}
    impl Sealed for f32 {}
    impl Sealed for acacia_core::Vector3 {}
    impl Sealed for acacia_core::Quaternion {}
}

/// Values supported by ACL-compressed animation track storage. Vector error is Euclidean distance;
/// quaternion error is the shortest rotation in radians.
pub trait AclCurveValue: sealed::Sealed + Copy + Serialize + DeserializeOwned + Send + Sync + 'static {
    const COMPONENTS: usize;
    #[cfg(any(feature = "authoring", test))]
    fn components(self) -> [f32; 4];
    fn from_components(value: [f32; 4]) -> Option<Self>;
    #[cfg(any(feature = "authoring", test))]
    fn error(self, other: Self) -> f64;
    fn valid(self) -> bool;
    #[cfg(any(feature = "authoring", test))]
    fn preserves_arc(self, next: Self, decoded: Self, decoded_next: Self) -> bool;
}

impl AclCurveValue for f32 {
    const COMPONENTS: usize = 1;
    #[cfg(any(feature = "authoring", test))]
    fn components(self) -> [f32; 4] {
        [self, 0.0, 0.0, 0.0]
    }
    fn from_components(value: [f32; 4]) -> Option<Self> {
        value[0].is_finite().then_some(value[0])
    }
    #[cfg(any(feature = "authoring", test))]
    fn error(self, other: Self) -> f64 {
        (f64::from(self) - f64::from(other)).abs()
    }
    fn valid(self) -> bool {
        self.is_finite()
    }
    #[cfg(any(feature = "authoring", test))]
    fn preserves_arc(self, _: Self, _: Self, _: Self) -> bool {
        true
    }
}

impl AclCurveValue for Vector3 {
    const COMPONENTS: usize = 3;
    #[cfg(any(feature = "authoring", test))]
    fn components(self) -> [f32; 4] {
        [self.x, self.y, self.z, 0.0]
    }
    fn from_components(value: [f32; 4]) -> Option<Self> {
        let value = Self::new(value[0], value[1], value[2]);
        value.is_finite().then_some(value)
    }
    #[cfg(any(feature = "authoring", test))]
    fn error(self, other: Self) -> f64 {
        use acacia_core::engine::ToGlam;

        (self.to_glam().as_dvec3() - other.to_glam().as_dvec3()).length()
    }
    fn valid(self) -> bool {
        self.is_finite()
    }
    #[cfg(any(feature = "authoring", test))]
    fn preserves_arc(self, _: Self, _: Self, _: Self) -> bool {
        true
    }
}

impl AclCurveValue for Quaternion {
    const COMPONENTS: usize = 4;
    #[cfg(any(feature = "authoring", test))]
    fn components(self) -> [f32; 4] {
        self.to_array()
    }
    fn from_components(value: [f32; 4]) -> Option<Self> {
        let value = Quat::from_array(value);
        let length = value.length_squared();
        (value.is_finite() && (0.9..=1.1).contains(&length)).then(|| value.normalize().to_script())
    }
    #[cfg(any(feature = "authoring", test))]
    fn error(self, other: Self) -> f64 {
        use acacia_core::engine::ToGlam;

        let a = self.to_glam().as_dquat().normalize();
        let mut b = other.to_glam().as_dquat().normalize();
        if a.dot(b) < 0.0 {
            b = -b;
        }
        let chord = (a - b).length();
        4.0 * (chord * 0.5).clamp(0.0, 1.0).asin()
    }
    fn valid(self) -> bool {
        self.is_finite() && (self.length_squared() - 1.0).abs() <= 1e-4
    }
    #[cfg(any(feature = "authoring", test))]
    fn preserves_arc(self, next: Self, decoded: Self, decoded_next: Self) -> bool {
        (self.length_squared() - 1.0).abs() <= 4.0 * f32::EPSILON
            && (next.length_squared() - 1.0).abs() <= 4.0 * f32::EPSILON
            && (self.dot(next) < 0.0) == (decoded.dot(decoded_next) < 0.0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct AclKeys {
    pub(crate) times: Vec<f32>,
    pub(crate) values: Keyframes,
}

impl AclKeys {
    pub(crate) fn value<T: AclCurveValue>(&self, index: usize) -> Option<T> {
        T::from_components(self.values.key(index)?)
    }

    pub(crate) fn validate<T: AclCurveValue>(&self) -> Result<(), String> {
        if self.values.components() != T::COMPONENTS || self.times.len() != self.values.len() {
            return Err("ACL curve component or key count mismatch".into());
        }
        for index in 0..self.times.len() {
            if self.value::<T>(index).is_none() {
                return Err(format!("ACL key {index} is outside the value domain"));
            }
        }
        validate_timestamps(self.times.len(), |i| self.times[i])
    }
}

pub(crate) struct AclCurveBacking<T> {
    pub(crate) keys: AclKeys,
    _marker: PhantomData<fn() -> T>,
}

impl<T> AclCurveBacking<T> {
    pub(crate) fn new(keys: AclKeys) -> Self {
        Self {
            keys,
            _marker: PhantomData,
        }
    }
}

impl<T: AclCurveValue> CurveBacking<T> for AclCurveBacking<T> {
    fn len(&self) -> usize {
        self.keys.times.len()
    }
    fn time(&self, index: usize) -> f32 {
        self.keys.times[index]
    }
    fn value(&self, index: usize) -> T {
        self.keys.value::<T>(index).expect("ACL curve was validated")
    }
    fn search_time(&self, time: f32) -> Result<usize, usize> {
        self.keys.times.binary_search_by(|key| key.total_cmp(&time))
    }
    fn count_at_or_before(&self, time: f32) -> usize {
        self.keys.times.partition_point(|key| key.total_cmp(&time).is_le())
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct LosslessKey<T> {
    pub(crate) time: f32,
    pub(crate) value: T,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) enum CurveKeys<T> {
    Lossless(Vec<LosslessKey<T>>),
    Acl(AclKeys),
}

#[derive(Serialize, Deserialize)]
pub(crate) struct CurvePayload<T> {
    pub(crate) magic: u32,
    pub(crate) version: u16,
    pub(crate) keys: CurveKeys<T>,
    pub(crate) interpolation: CurveInterpolation,
    pub(crate) pre_extrapolation: CurveExtrapolation,
    pub(crate) post_extrapolation: CurveExtrapolation,
}

fn validate_timestamps(len: usize, time_at: impl Fn(usize) -> f32) -> Result<(), String> {
    for index in 0..len {
        let time = time_at(index);
        if !time.is_finite() || time < 0.0 || index > 0 && time <= time_at(index - 1) {
            return Err(format!(
                "key {index} has a non-finite, negative, or non-increasing time"
            ));
        }
    }
    Ok(())
}

fn validate_lossless_keys<T: AclCurveValue>(keys: &[CurveKey<T>]) -> Result<(), String> {
    validate_timestamps(keys.len(), |i| keys[i].time)?;
    for (index, key) in keys.iter().enumerate() {
        if !key.value.valid() {
            return Err(format!("key {index} has an invalid value"));
        }
    }
    Ok(())
}

#[cfg(any(feature = "authoring", test))]
pub(crate) fn compress_curve<T: AclCurveValue>(
    curve: &Curve<T>,
    max_error: f32,
) -> Result<Curve<T>, CurveCompressionError> {
    if !max_error.is_finite() || max_error < 0.0 {
        return Err(CurveCompressionError::InvalidErrorLimit);
    }
    let Some(source) = acacia_curve::engine::curve_lossless_keys(curve) else {
        return Err(CurveCompressionError::AlreadyCompressed);
    };
    validate_lossless_keys(source).map_err(CurveCompressionError::InvalidCurve)?;
    if max_error == 0.0 || source.is_empty() {
        return Ok(curve.clone());
    }
    let values: Vec<_> = source.iter().map(|key| key.value.components()).collect();
    let magnitude = values
        .iter()
        .flatten()
        .map(|value| f64::from(value.abs()))
        .fold(1.0_f64, f64::max);
    let rounding = if curve.interpolation() == CurveInterpolation::Step {
        0.0
    } else {
        64.0 * f64::from(f32::EPSILON) * magnitude * (T::COMPONENTS as f64).sqrt()
    };
    let budget = (f64::from(max_error) - rounding) / 4.0;
    if budget <= 0.0 {
        return Ok(curve.clone());
    }
    let initial = (budget / (T::COMPONENTS as f64).sqrt()) as f32;
    for precision in [initial, initial * 0.125, 0.0] {
        let packed = AclKeys {
            times: source.iter().map(|key| key.time).collect(),
            values: Keyframes::encode(&values, T::COMPONENTS, precision)?,
        };
        if packed.values.as_bytes().len() + 16 >= T::COMPONENTS * 4 * source.len() {
            return Ok(curve.clone());
        }
        let mut previous = None;
        let valid = source.iter().enumerate().all(|(index, key)| {
            let Some(decoded) = packed.value::<T>(index) else {
                return false;
            };
            let arc = previous.is_none_or(|(original, decoded_previous)| {
                curve.interpolation() == CurveInterpolation::Step
                    || T::preserves_arc(original, key.value, decoded_previous, decoded)
            });
            previous = Some((key.value, decoded));
            key.value.error(decoded) <= budget && arc
        });
        if valid {
            let compressed = acacia_curve::engine::curve_from_compressed(
                Arc::new(AclCurveBacking::new(packed)),
                curve.interpolation(),
            );
            return Ok(compressed
                .with_pre_extrapolation(curve.pre_extrapolation())
                .with_post_extrapolation(curve.post_extrapolation()));
        }
    }
    Ok(curve.clone())
}

#[cfg(all(feature = "runtime", any(feature = "authoring", test)))]
pub(crate) fn window_curve<T: AclCurveValue>(curve: &Curve<T>, start: f32, end: f32) -> Result<Curve<T>, String> {
    if let Some(keys) = acacia_curve::engine::curve_lossless_keys(curve) {
        validate_lossless_keys(keys)?;
    } else if let Some(acl) = acacia_curve::engine::curve_compressed_backing(curve)
        .and_then(|backing| backing.as_any().downcast_ref::<AclCurveBacking<T>>())
    {
        acl.keys.validate::<T>()?;
    } else {
        return Err("unsupported compressed curve backing".into());
    }
    if !start.is_finite() || !end.is_finite() || start < 0.0 || end < start {
        return Err("invalid curve window".into());
    }
    if curve.len() <= 1 {
        return Ok(curve.clone());
    }
    let first = curve.find_segment(start).0.saturating_sub(1);
    let last = (curve.find_segment(end).0 + 3).min(curve.len());
    if let Some(keys) = acacia_curve::engine::curve_lossless_keys(curve) {
        return Ok(acacia_curve::engine::curve_from_unchecked_keys(
            keys[first..last].to_vec(),
            curve.interpolation(),
        ));
    }
    let backing = acacia_curve::engine::curve_compressed_backing(curve)
        .and_then(|backing| backing.as_any().downcast_ref::<AclCurveBacking<T>>())
        .expect("checked ACL backing above");
    let values: Vec<_> = (first..last)
        .map(|index| backing.keys.values.key(index).expect("validated key index"))
        .collect();
    let packed = AclKeys {
        times: backing.keys.times[first..last].to_vec(),
        values: Keyframes::encode(&values, T::COMPONENTS, 0.0).map_err(|error| error.to_string())?,
    };
    Ok(acacia_curve::engine::curve_from_compressed(
        Arc::new(AclCurveBacking::new(packed)),
        curve.interpolation(),
    ))
}

pub(crate) mod serde_curve {
    use super::*;

    pub(crate) fn serialize<T: AclCurveValue, S: Serializer>(
        curve: &Curve<T>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        let keys = if let Some(acl) = acacia_curve::engine::curve_compressed_backing(curve)
            .and_then(|backing| backing.as_any().downcast_ref::<AclCurveBacking<T>>())
        {
            CurveKeys::Acl(acl.keys.clone())
        } else {
            CurveKeys::Lossless(
                curve
                    .keys()
                    .map(|k| LosslessKey {
                        time: k.time,
                        value: k.value,
                    })
                    .collect(),
            )
        };
        CurvePayload {
            magic: CURVE_MAGIC,
            version: CURVE_FORMAT,
            keys,
            interpolation: curve.interpolation(),
            pre_extrapolation: curve.pre_extrapolation(),
            post_extrapolation: curve.post_extrapolation(),
        }
        .serialize(serializer)
    }

    pub(crate) fn deserialize<'de, T: AclCurveValue, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Curve<T>, D::Error> {
        let payload = CurvePayload::<T>::deserialize(deserializer)?;
        if payload.magic != CURVE_MAGIC || payload.version != CURVE_FORMAT {
            return Err(serde::de::Error::custom("unsupported animation curve header"));
        }
        let curve = match payload.keys {
            CurveKeys::Lossless(keys) => {
                let converted: Vec<CurveKey<T>> = keys.into_iter().map(|k| CurveKey::new(k.time, k.value)).collect();
                validate_lossless_keys(&converted).map_err(serde::de::Error::custom)?;
                acacia_curve::engine::curve_from_unchecked_keys(converted, payload.interpolation)
            }
            CurveKeys::Acl(acl) => {
                acl.validate::<T>().map_err(serde::de::Error::custom)?;
                acacia_curve::engine::curve_from_compressed(Arc::new(AclCurveBacking::new(acl)), payload.interpolation)
            }
        };
        Ok(curve
            .with_pre_extrapolation(payload.pre_extrapolation)
            .with_post_extrapolation(payload.post_extrapolation))
    }
}
