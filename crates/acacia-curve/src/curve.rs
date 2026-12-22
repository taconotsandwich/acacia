use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::any::Any;
use core::cmp::Ordering;
use core::fmt;
use core::marker::PhantomData;

use acacia_value::Value;
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{CurveError, Ease};

mod value;
pub use value::CurveValue;
pub(crate) use value::hermite_segment;

/// Maximum number of keys accepted by [`Curve::try_new`] and [`Curve::try_normalized`].
pub const MAX_CURVE_KEYS: usize = 65_536;

/// Interpolation strategy applied between consecutive [`CurveKey`]s.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CurveInterpolation {
    /// Holds each keyframe's value from its timestamp until the next key (glTF `STEP`).
    Step = 0,
    #[default]
    Linear = 1,
    /// Smooth C1 Catmull-Rom spline through neighbor keyframes (shortest-arc slerp for `Quat`).
    CubicSpline = 2,
    /// Cubic Hermite spline using each key's explicit `in_tangent` and `out_tangent`.
    CubicHermite = 3,
}

impl CurveInterpolation {
    pub(crate) const fn from_u8_internal(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Step),
            1 => Some(Self::Linear),
            2 => Some(Self::CubicSpline),
            3 => Some(Self::CubicHermite),
            _ => None,
        }
    }

    pub const fn is_linear(&self) -> bool {
        matches!(self, Self::Linear)
    }
}

/// One keyframe in a [`Curve<T>`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CurveKey<T> {
    pub time: f32,
    pub value: T,
    pub in_tangent: Option<T>,
    pub out_tangent: Option<T>,
    pub ease: Option<Ease>,
}

impl<T> CurveKey<T> {
    pub const fn new(time: f32, value: T) -> Self {
        Self {
            time,
            value,
            in_tangent: None,
            out_tangent: None,
            ease: None,
        }
    }

    pub const fn with_ease(time: f32, value: T, ease: Ease) -> Self {
        Self {
            time,
            value,
            in_tangent: None,
            out_tangent: None,
            ease: Some(ease),
        }
    }

    pub const fn hermite(time: f32, value: T, in_tangent: T, out_tangent: T) -> Self {
        Self {
            time,
            value,
            in_tangent: Some(in_tangent),
            out_tangent: Some(out_tangent),
            ease: None,
        }
    }
}

impl<T: Serialize> Serialize for CurveKey<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let human = serializer.is_human_readable();
        let len = if human {
            2 + usize::from(self.in_tangent.is_some())
                + usize::from(self.out_tangent.is_some())
                + usize::from(self.ease.is_some())
        } else {
            5
        };
        let mut s = serializer.serialize_struct("CurveKey", len)?;
        s.serialize_field("time", &self.time)?;
        s.serialize_field("value", &self.value)?;
        if !human || self.in_tangent.is_some() {
            s.serialize_field("in_tangent", &self.in_tangent)?;
        }
        if !human || self.out_tangent.is_some() {
            s.serialize_field("out_tangent", &self.out_tangent)?;
        }
        if !human || self.ease.is_some() {
            s.serialize_field("ease", &self.ease)?;
        }
        s.end()
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for CurveKey<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(field_identifier, rename_all = "snake_case")]
        enum Field {
            Time,
            Value,
            InTangent,
            OutTangent,
            Ease,
        }

        struct KeyVisitor<T>(PhantomData<fn() -> T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for KeyVisitor<T> {
            type Value = CurveKey<T>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("struct CurveKey")
            }

            fn visit_seq<V: SeqAccess<'de>>(self, mut seq: V) -> Result<CurveKey<T>, V::Error> {
                let time = seq.next_element()?.ok_or_else(|| de::Error::invalid_length(0, &self))?;
                let value = seq.next_element()?.ok_or_else(|| de::Error::invalid_length(1, &self))?;
                let in_tangent = seq.next_element()?.unwrap_or(None);
                let out_tangent = seq.next_element()?.unwrap_or(None);
                let ease = seq.next_element()?.unwrap_or(None);
                Ok(CurveKey {
                    time,
                    value,
                    in_tangent,
                    out_tangent,
                    ease,
                })
            }

            fn visit_map<V: MapAccess<'de>>(self, mut map: V) -> Result<CurveKey<T>, V::Error> {
                let mut time = None;
                let mut value = None;
                let mut in_tangent = None;
                let mut out_tangent = None;
                let mut ease = None;
                while let Some(key) = map.next_key()? {
                    match key {
                        Field::Time => {
                            if time.is_some() {
                                return Err(de::Error::duplicate_field("time"));
                            }
                            time = Some(map.next_value()?);
                        }
                        Field::Value => {
                            if value.is_some() {
                                return Err(de::Error::duplicate_field("value"));
                            }
                            value = Some(map.next_value()?);
                        }
                        Field::InTangent => in_tangent = map.next_value()?,
                        Field::OutTangent => out_tangent = map.next_value()?,
                        Field::Ease => ease = map.next_value()?,
                    }
                }
                let time = time.ok_or_else(|| de::Error::missing_field("time"))?;
                let value = value.ok_or_else(|| de::Error::missing_field("value"))?;
                Ok(CurveKey {
                    time,
                    value,
                    in_tangent,
                    out_tangent,
                    ease,
                })
            }
        }

        const FIELDS: &[&str] = &["time", "value", "in_tangent", "out_tangent", "ease"];
        deserializer.deserialize_struct("CurveKey", FIELDS, KeyVisitor(PhantomData))
    }
}

/// External or quantized key storage backing a [`Curve<T>`] without cloning full key vectors
/// (used by `acacia-animation3d`'s ACL compression).
pub trait CurveBacking<T>: Send + Sync {
    fn len(&self) -> usize;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    fn time(&self, index: usize) -> f32;
    fn value(&self, index: usize) -> T;
    fn search_time(&self, time: f32) -> Result<usize, usize>;
    fn count_at_or_before(&self, time: f32) -> usize;
    fn as_any(&self) -> &dyn Any;
}

#[derive(Clone)]
enum CurveStorage<T> {
    Lossless(Vec<CurveKey<T>>),
    Compressed(Arc<dyn CurveBacking<T>>),
}

/// Keyed curve over any [`CurveValue`] (or dynamically typed [`Value`] via [`ValueCurve`]).
#[derive(Clone)]
pub struct Curve<T> {
    storage: CurveStorage<T>,
    pub interpolation: CurveInterpolation,
}

/// Dynamically typed keyed curve evaluating through [`acacia_value::interpolate`].
pub type ValueCurve = Curve<Value>;

impl<T> Default for Curve<T> {
    fn default() -> Self {
        Self {
            storage: CurveStorage::Lossless(Vec::new()),
            interpolation: CurveInterpolation::Linear,
        }
    }
}

impl<T: fmt::Debug + Clone> fmt::Debug for Curve<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.storage {
            CurveStorage::Lossless(keys) => f
                .debug_struct("Curve")
                .field("interpolation", &self.interpolation)
                .field("keys", keys)
                .finish(),
            CurveStorage::Compressed(backing) => f
                .debug_struct("Curve")
                .field("interpolation", &self.interpolation)
                .field("compressed_keys", &backing.len())
                .finish(),
        }
    }
}

impl<T: PartialEq + Clone> PartialEq for Curve<T> {
    fn eq(&self, other: &Self) -> bool {
        if self.interpolation != other.interpolation || self.len() != other.len() {
            return false;
        }
        match (&self.storage, &other.storage) {
            (CurveStorage::Lossless(a), CurveStorage::Lossless(b)) => a == b,
            _ => (0..self.len()).all(|i| self.key(i) == other.key(i)),
        }
    }
}

impl<T> Curve<T> {
    /// Construct a curve, sorting keys by IEEE total order so lookup stays total and panic-free.
    pub fn new(mut keys: Vec<CurveKey<T>>, interpolation: CurveInterpolation) -> Self {
        keys.sort_by(|a, b| a.time.total_cmp(&b.time));
        Self {
            storage: CurveStorage::Lossless(keys),
            interpolation,
        }
    }

    /// Construct a lossless linear curve from keys, sorting them by timestamp.
    pub fn from_keys(keys: Vec<CurveKey<T>>) -> Self {
        Self::new(keys, CurveInterpolation::Linear)
    }

    /// Construct a lossless linear curve from `(time, value)` pairs, sorting them by timestamp.
    pub fn from_pairs(pairs: impl IntoIterator<Item = (f32, T)>) -> Self {
        let keys: Vec<_> = pairs
            .into_iter()
            .map(|(time, value)| CurveKey::new(time, value))
            .collect();
        Self::from_keys(keys)
    }

    /// Construct a single-key constant curve holding `value`.
    pub fn constant(value: T) -> Self {
        Self::from_keys(vec![CurveKey::new(0.0, value)])
    }

    /// Construct a curve backed by an immutable compressed or external key store.
    pub(crate) fn from_compressed_internal(
        backing: Arc<dyn CurveBacking<T>>,
        interpolation: CurveInterpolation,
    ) -> Self {
        Self {
            storage: CurveStorage::Compressed(backing),
            interpolation,
        }
    }

    pub(crate) fn is_compressed_internal(&self) -> bool {
        matches!(self.storage, CurveStorage::Compressed(_))
    }

    pub(crate) fn compressed_backing_internal(&self) -> Option<&dyn CurveBacking<T>> {
        match &self.storage {
            CurveStorage::Compressed(backing) => Some(backing.as_ref()),
            CurveStorage::Lossless(_) => None,
        }
    }

    pub fn len(&self) -> usize {
        match &self.storage {
            CurveStorage::Lossless(keys) => keys.len(),
            CurveStorage::Compressed(backing) => backing.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Last keyframe's timestamp, or `0.0` when empty.
    pub fn duration(&self) -> f32 {
        let len = self.len();
        if len == 0 { 0.0 } else { self.key_time(len - 1) }
    }

    /// Borrow lossless key storage, or `None` when backed by compressed storage.
    pub fn as_keys(&self) -> Option<&[CurveKey<T>]> {
        match &self.storage {
            CurveStorage::Lossless(keys) => Some(keys),
            CurveStorage::Compressed(_) => None,
        }
    }

    fn key_time(&self, index: usize) -> f32 {
        match &self.storage {
            CurveStorage::Lossless(keys) => keys[index].time,
            CurveStorage::Compressed(backing) => backing.time(index),
        }
    }

    fn search_time(&self, time: f32) -> Result<usize, usize> {
        match &self.storage {
            CurveStorage::Lossless(keys) => keys.binary_search_by(|key| key.time.total_cmp(&time)),
            CurveStorage::Compressed(backing) => backing.search_time(time),
        }
    }

    fn count_at_or_before(&self, time: f32) -> usize {
        match &self.storage {
            CurveStorage::Lossless(keys) => keys.partition_point(|key| key.time.total_cmp(&time).is_le()),
            CurveStorage::Compressed(backing) => backing.count_at_or_before(time),
        }
    }

    /// Binary search for the segment containing `time`, returning `(lower_index, alpha)`.
    ///
    /// Clamps outside `[first, last]` using IEEE `total_cmp`.
    pub fn find_segment(&self, time: f32) -> (usize, f32) {
        find_segment_by(self.len(), |i| self.key_time(i), |t| self.search_time(t), time)
    }

    /// Index of the key a stepped curve holds at `time`: the last key at or before `time`
    /// under total order, or `0` if before the first key.
    pub fn step_index(&self, time: f32) -> usize {
        self.count_at_or_before(time).saturating_sub(1)
    }
}

/// Binary search for the segment containing `time` over any indexed timestamp sequence.
pub fn find_segment_by(
    len: usize,
    time_at: impl Fn(usize) -> f32,
    search_time: impl Fn(f32) -> Result<usize, usize>,
    time: f32,
) -> (usize, f32) {
    if len <= 1 {
        return (0, 0.0);
    }

    let first = time_at(0);
    let last = time_at(len - 1);

    if !matches!(time.total_cmp(&first), Ordering::Greater) {
        return (0, 0.0);
    }
    if !matches!(time.total_cmp(&last), Ordering::Less) {
        return (len - 2, 1.0);
    }

    let upper = match search_time(time) {
        Ok(i) | Err(i) => i,
    };
    let lower = if upper == 0 {
        0
    } else if upper >= len {
        len - 2
    } else {
        upper - 1
    };
    let upper = lower + 1;

    let seg_start = time_at(lower);
    let seg_end = time_at(upper);
    let seg_len = seg_end - seg_start;

    let alpha = if seg_len > 0.0 {
        (time - seg_start) / seg_len
    } else {
        0.0
    };
    (lower, alpha)
}

/// Stepped key index (glTF `STEP`) over any sorted timestamp slice under IEEE total order.
pub fn step_index_by(times: &[f32], time: f32) -> usize {
    times.partition_point(|t| t.total_cmp(&time).is_le()).saturating_sub(1)
}

/// Evaluate a single curve segment between `k0` and `k1` at linear fraction `raw_alpha`,
/// applying any per-key `Ease` on `k0` when interpolating.
pub fn sample_segment<T: CurveValue>(
    interpolation: CurveInterpolation,
    p0: Option<&T>,
    k0: &CurveKey<T>,
    k1: &CurveKey<T>,
    p3: Option<&T>,
    raw_alpha: f32,
) -> T {
    let alpha = match k0.ease {
        Some(ease) => ease.evaluate(raw_alpha),
        None => raw_alpha,
    };

    match interpolation {
        CurveInterpolation::Step => k0.value.clone(),
        CurveInterpolation::Linear => T::lerp_value(&k0.value, &k1.value, alpha),
        CurveInterpolation::CubicSpline => T::catmull_rom(
            p0.unwrap_or(&k0.value),
            &k0.value,
            &k1.value,
            p3.unwrap_or(&k1.value),
            alpha,
        ),
        CurveInterpolation::CubicHermite => T::cubic_hermite(k0, k1, alpha),
    }
}

impl<T: Clone> Curve<T> {
    /// Read key at `index`, decoding if compressed.
    pub fn key(&self, index: usize) -> Option<CurveKey<T>> {
        if index >= self.len() {
            return None;
        }
        Some(match &self.storage {
            CurveStorage::Lossless(keys) => keys[index].clone(),
            CurveStorage::Compressed(backing) => CurveKey::new(backing.time(index), backing.value(index)),
        })
    }

    /// Iterate over all keys in order.
    pub fn keyframes(&self) -> CurveKeyIter<'_, T> {
        CurveKeyIter {
            curve: self,
            index: 0,
            len: self.len(),
        }
    }

    fn key_value(&self, index: usize) -> T {
        match &self.storage {
            CurveStorage::Lossless(keys) => keys[index].value.clone(),
            CurveStorage::Compressed(backing) => backing.value(index),
        }
    }

    fn key_ease(&self, index: usize) -> Option<Ease> {
        match &self.storage {
            CurveStorage::Lossless(keys) => keys[index].ease,
            CurveStorage::Compressed(_) => None,
        }
    }
}

/// Iterator returned by [`Curve::keyframes`].
pub struct CurveKeyIter<'a, T> {
    curve: &'a Curve<T>,
    index: usize,
    len: usize,
}

impl<T: Clone> Iterator for CurveKeyIter<'_, T> {
    type Item = CurveKey<T>;

    fn next(&mut self) -> Option<CurveKey<T>> {
        if self.index >= self.len {
            return None;
        }
        let key = self.curve.key(self.index);
        self.index += 1;
        key
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let rem = self.len - self.index;
        (rem, Some(rem))
    }
}

impl<T: Clone> ExactSizeIterator for CurveKeyIter<'_, T> {}

impl<T: CurveValue> Curve<T> {
    /// Strictly construct a non-empty lossless curve whose keys are finite, strictly increasing,
    /// carry valid parameters, and have bounded Hermite extrema.
    pub fn try_new(keys: &[CurveKey<T>], interpolation: CurveInterpolation) -> Result<Self, CurveError> {
        validate_strict_keys(keys, interpolation, false)?;
        Ok(Self {
            storage: CurveStorage::Lossless(keys.to_vec()),
            interpolation,
        })
    }

    /// Strictly construct a normalized `[0, 1]` lossless curve (`keys.len() >= 2`, endpoints at `0.0`
    /// and `1.0`), as used by tweening curves.
    pub fn try_normalized(keys: &[CurveKey<T>], interpolation: CurveInterpolation) -> Result<Self, CurveError> {
        validate_strict_keys(keys, interpolation, true)?;
        Ok(Self {
            storage: CurveStorage::Lossless(keys.to_vec()),
            interpolation,
        })
    }

    /// Validate that this curve is stored losslessly and satisfies normalized `[0, 1]` bounds.
    pub(crate) fn validate_normalized_internal(&self) -> Result<(), CurveError> {
        match &self.storage {
            CurveStorage::Lossless(keys) => validate_strict_keys(keys, self.interpolation, true),
            CurveStorage::Compressed(_) => Err(CurveError::InvalidEndpoints),
        }
    }

    /// Evaluate the curve at `time`, clamping outside the authored key range.
    pub fn sample(&self, time: f32) -> T {
        if self.is_empty() {
            return T::zero();
        }
        if self.len() == 1 {
            return self.key_value(0);
        }
        if self.interpolation == CurveInterpolation::Step {
            return self.key_value(self.step_index(time));
        }

        let (idx, raw_alpha) = self.find_segment(time);
        let alpha = match self.key_ease(idx) {
            Some(ease) => ease.evaluate(raw_alpha),
            None => raw_alpha,
        };

        match self.interpolation {
            CurveInterpolation::Step => self.key_value(self.step_index(time)),
            CurveInterpolation::Linear => {
                let a = self.key_value(idx);
                let b = self.key_value(idx + 1);
                T::lerp_value(&a, &b, alpha)
            }
            CurveInterpolation::CubicSpline => {
                let p0 = if idx > 0 {
                    self.key_value(idx - 1)
                } else {
                    self.key_value(idx)
                };
                let p1 = self.key_value(idx);
                let p2 = self.key_value(idx + 1);
                let p3 = if idx + 2 < self.len() {
                    self.key_value(idx + 2)
                } else {
                    self.key_value(idx + 1)
                };
                T::catmull_rom(&p0, &p1, &p2, &p3, alpha)
            }
            CurveInterpolation::CubicHermite => match &self.storage {
                CurveStorage::Lossless(keys) => T::cubic_hermite(&keys[idx], &keys[idx + 1], alpha),
                CurveStorage::Compressed(backing) => {
                    let k0 = CurveKey::new(backing.time(idx), backing.value(idx));
                    let k1 = CurveKey::new(backing.time(idx + 1), backing.value(idx + 1));
                    T::cubic_hermite(&k0, &k1, alpha)
                }
            },
        }
    }

    /// Strictly evaluate a finite timestamp, clamping it into `[first, last]` or `[0, 1]`.
    pub fn try_evaluate(&self, time: f32) -> Result<T, CurveError> {
        if !time.is_finite() {
            return Err(CurveError::NonFiniteTime);
        }
        if self.is_empty() {
            return Err(CurveError::EmptyKeys);
        }
        Ok(self.sample(time))
    }
}

impl Curve<f32> {
    /// Sample a scalar function into a strictly normalized linear curve over `[0, 1]`.
    pub fn bake(mut function: impl FnMut(f32) -> f32, sample_count: usize) -> Result<Self, CurveError> {
        if sample_count < 2 {
            return Err(CurveError::EmptyKeys);
        }
        if sample_count > MAX_CURVE_KEYS {
            return Err(CurveError::TooManyKeys);
        }
        let keys: Vec<_> = (0..sample_count)
            .map(|index| {
                let time = index as f32 / (sample_count - 1) as f32;
                CurveKey::new(time, function(time))
            })
            .collect();
        Self::try_normalized(&keys, CurveInterpolation::Linear)
    }
}

fn validate_strict_keys<T: CurveValue>(
    keys: &[CurveKey<T>],
    interpolation: CurveInterpolation,
    normalized_endpoints: bool,
) -> Result<(), CurveError> {
    let min_keys = if normalized_endpoints { 2 } else { 1 };
    if keys.len() < min_keys {
        return Err(CurveError::EmptyKeys);
    }
    if keys.len() > MAX_CURVE_KEYS {
        return Err(CurveError::TooManyKeys);
    }
    if normalized_endpoints && (keys[0].time != 0.0 || keys[keys.len() - 1].time != 1.0) {
        return Err(CurveError::InvalidEndpoints);
    }
    for key in keys {
        if !key.time.is_finite() {
            return Err(CurveError::NonFiniteTime);
        }
        if !key.value.is_finite_value()
            || !key.in_tangent.as_ref().is_none_or(CurveValue::is_finite_value)
            || !key.out_tangent.as_ref().is_none_or(CurveValue::is_finite_value)
        {
            return Err(CurveError::NonFiniteValue);
        }
        if let Some(ease) = key.ease {
            ease.validate()?;
        }
    }
    if keys.windows(2).any(|pair| pair[0].time >= pair[1].time) {
        return Err(CurveError::UnsortedTime);
    }
    if interpolation == CurveInterpolation::CubicHermite {
        for pair in keys.windows(2) {
            if !T::validate_hermite_segment(&pair[0], &pair[1]) {
                return Err(CurveError::HermiteOverflow);
            }
        }
    }
    Ok(())
}

/// Evaluate a sorted `(time, value)` table with linear clamping outside endpoints.
pub fn sample_linear_pairs(samples: &[(f32, f32)], t: f32) -> f32 {
    let Some(first) = samples.first() else {
        return 0.0;
    };
    if samples.len() == 1 || t <= first.0 || t.is_nan() {
        return first.1;
    }
    let last = &samples[samples.len() - 1];
    if t >= last.0 {
        return last.1;
    }
    for window in samples.windows(2) {
        let (x0, y0) = window[0];
        let (x1, y1) = window[1];
        if t >= x0 && t <= x1 {
            let span = x1 - x0;
            if span <= f32::EPSILON {
                return y0;
            }
            return y0 + (y1 - y0) * ((t - x0) / span);
        }
    }
    last.1
}

impl<T: Serialize + Clone> Serialize for Curve<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let human = serializer.is_human_readable();
        let keys: Vec<CurveKey<T>> = match &self.storage {
            CurveStorage::Lossless(keys) => keys.clone(),
            CurveStorage::Compressed(_) => self.keyframes().collect(),
        };
        let fields = if human && self.interpolation == CurveInterpolation::Linear {
            1
        } else {
            2
        };
        let mut s = serializer.serialize_struct("Curve", fields)?;
        s.serialize_field("keys", &keys)?;
        if !human || self.interpolation != CurveInterpolation::Linear {
            s.serialize_field("interpolation", &self.interpolation)?;
        }
        s.end()
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Curve<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(field_identifier, rename_all = "snake_case")]
        enum Field {
            Keys,
            Interpolation,
        }

        struct CurveVisitor<T>(PhantomData<fn() -> T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for CurveVisitor<T> {
            type Value = Curve<T>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("struct Curve")
            }

            fn visit_seq<V: SeqAccess<'de>>(self, mut seq: V) -> Result<Curve<T>, V::Error> {
                let keys: Vec<CurveKey<T>> = seq.next_element()?.ok_or_else(|| de::Error::invalid_length(0, &self))?;
                let interpolation = seq.next_element()?.unwrap_or_default();
                validate_and_build(keys, interpolation)
            }

            fn visit_map<V: MapAccess<'de>>(self, mut map: V) -> Result<Curve<T>, V::Error> {
                let mut keys = None;
                let mut interpolation = None;
                while let Some(key) = map.next_key()? {
                    match key {
                        Field::Keys => {
                            if keys.is_some() {
                                return Err(de::Error::duplicate_field("keys"));
                            }
                            keys = Some(map.next_value()?);
                        }
                        Field::Interpolation => {
                            if interpolation.is_some() {
                                return Err(de::Error::duplicate_field("interpolation"));
                            }
                            interpolation = Some(map.next_value()?);
                        }
                    }
                }
                let keys: Vec<CurveKey<T>> = keys.ok_or_else(|| de::Error::missing_field("keys"))?;
                let interpolation = interpolation.unwrap_or_default();
                validate_and_build(keys, interpolation)
            }
        }

        fn validate_and_build<T, E: de::Error>(
            keys: Vec<CurveKey<T>>,
            interpolation: CurveInterpolation,
        ) -> Result<Curve<T>, E> {
            for (index, key) in keys.iter().enumerate() {
                if !key.time.is_finite() {
                    return Err(de::Error::custom(alloc::format!(
                        "curve key {index} has a non-finite time"
                    )));
                }
                if let Some(ease) = key.ease
                    && let Err(err) = ease.validate()
                {
                    return Err(de::Error::custom(alloc::format!(
                        "curve key {index} has invalid ease: {err}"
                    )));
                }
            }
            Ok(Curve::new(keys, interpolation))
        }

        const FIELDS: &[&str] = &["keys", "interpolation"];
        deserializer.deserialize_struct("Curve", FIELDS, CurveVisitor(PhantomData))
    }
}
