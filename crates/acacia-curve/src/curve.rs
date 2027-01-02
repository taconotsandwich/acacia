use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::any::Any;
use core::cmp::Ordering;
use core::convert::Infallible;
use core::fmt;
use core::marker::PhantomData;

use acacia_value::Value;
use serde::de::{self, MapAccess, SeqAccess, Visitor};
use serde::ser::SerializeStruct;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{CurveError, Ease};

pub(crate) mod sampling;
mod value;
use sampling::{CurveKeySource, CurveSegmentHint, sample_keys, sample_keys_derivative, sample_keys_near};
pub use value::CurveValue;
pub(crate) use value::{hermite_slope, hermite_turning_fractions};

/// Maximum number of keys accepted by [`Curve::new`] and [`Curve::normalized`].
pub const MAX_CURVE_KEYS: usize = 65_536;

/// Interpolation strategy applied between consecutive [`CurveKey`]s.
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[non_exhaustive]
pub enum CurveInterpolation {
    /// Holds each keyframe's value from its timestamp until the next key (glTF `STEP`).
    Step = 1,
    #[default]
    Linear = 0,
    /// Smooth C1 Catmull-Rom spline through neighbor keyframes (shortest-arc slerp for `Quaternion`).
    CubicSpline = 2,
    /// Cubic Hermite spline using each key's explicit `in_tangent` and `out_tangent`.
    CubicHermite = 3,
}

impl CurveInterpolation {
    pub(crate) const fn from_u8_internal(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Linear),
            1 => Some(Self::Step),
            2 => Some(Self::CubicSpline),
            3 => Some(Self::CubicHermite),
            _ => None,
        }
    }
}

/// How a [`Curve`] continues before its first key or after its last.
#[repr(u8)]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CurveExtrapolation {
    /// Holds the value the curve has at its end key.
    #[default]
    Clamp = 0,
    /// Repeats the keyed range.
    Loop = 1,
    /// Repeats the keyed range, running it backwards every other time.
    PingPong = 2,
    /// Repeats the keyed range, each repeat shifted by the change from the first key to the
    /// last, so the curve keeps climbing.
    LoopWithOffset = 3,
    /// Continues in a straight line along the curve's slope at its end key.
    Linear = 4,
}

impl CurveExtrapolation {
    pub(crate) const fn from_u8_internal(raw: u8) -> Option<Self> {
        match raw {
            0 => Some(Self::Clamp),
            1 => Some(Self::Loop),
            2 => Some(Self::PingPong),
            3 => Some(Self::LoopWithOffset),
            4 => Some(Self::Linear),
            _ => None,
        }
    }

    const fn is_clamp(&self) -> bool {
        matches!(self, Self::Clamp)
    }
}

/// One keyframe in a [`Curve<T>`].
///
/// `in_weight` and `out_weight` set how far the `CubicHermite` handles arriving at and
/// leaving the key reach, as a fraction in `0..=1` of the time span of the segment they
/// shape. An unset weight reaches a third of it, the plain Hermite handle.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct CurveKey<T> {
    pub time: f32,
    pub value: T,
    pub in_tangent: Option<T>,
    pub out_tangent: Option<T>,
    pub in_weight: Option<f32>,
    pub out_weight: Option<f32>,
    pub ease: Option<Ease>,
}

impl<T> CurveKey<T> {
    pub const fn new(time: f32, value: T) -> Self {
        Self {
            time,
            value,
            in_tangent: None,
            out_tangent: None,
            in_weight: None,
            out_weight: None,
            ease: None,
        }
    }

    pub const fn with_ease(time: f32, value: T, ease: Ease) -> Self {
        Self {
            time,
            value,
            in_tangent: None,
            out_tangent: None,
            in_weight: None,
            out_weight: None,
            ease: Some(ease),
        }
    }

    pub const fn hermite(time: f32, value: T, in_tangent: T, out_tangent: T) -> Self {
        Self {
            time,
            value,
            in_tangent: Some(in_tangent),
            out_tangent: Some(out_tangent),
            in_weight: None,
            out_weight: None,
            ease: None,
        }
    }

    /// Whether the key sets the tangent arriving at it.
    pub const fn has_in_tangent(&self) -> bool {
        self.in_tangent.is_some()
    }

    /// Whether the key sets the tangent leaving it.
    pub const fn has_out_tangent(&self) -> bool {
        self.out_tangent.is_some()
    }

    /// A Hermite key whose handles reach `in_weight` and `out_weight` of their segments.
    pub const fn weighted(time: f32, value: T, in_tangent: T, out_tangent: T, in_weight: f32, out_weight: f32) -> Self {
        Self {
            time,
            value,
            in_tangent: Some(in_tangent),
            out_tangent: Some(out_tangent),
            in_weight: Some(in_weight),
            out_weight: Some(out_weight),
            ease: None,
        }
    }

    /// Whether both weights are unset or lie in `0..=1`.
    pub(crate) fn has_valid_weights(&self) -> bool {
        [self.in_weight, self.out_weight]
            .into_iter()
            .all(|weight| weight.is_none_or(|weight| (0.0..=1.0).contains(&weight)))
    }
}

impl<T: Serialize> Serialize for CurveKey<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let human = serializer.is_human_readable();
        let len = if human {
            2 + usize::from(self.in_tangent.is_some())
                + usize::from(self.out_tangent.is_some())
                + usize::from(self.in_weight.is_some())
                + usize::from(self.out_weight.is_some())
                + usize::from(self.ease.is_some())
        } else {
            7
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
        if !human || self.in_weight.is_some() {
            s.serialize_field("in_weight", &self.in_weight)?;
        }
        if !human || self.out_weight.is_some() {
            s.serialize_field("out_weight", &self.out_weight)?;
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
            InWeight,
            OutWeight,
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
                let in_weight = seq.next_element()?.unwrap_or(None);
                let out_weight = seq.next_element()?.unwrap_or(None);
                let ease = seq.next_element()?.unwrap_or(None);
                Ok(CurveKey {
                    time,
                    value,
                    in_tangent,
                    out_tangent,
                    in_weight,
                    out_weight,
                    ease,
                })
            }

            fn visit_map<V: MapAccess<'de>>(self, mut map: V) -> Result<CurveKey<T>, V::Error> {
                let mut time = None;
                let mut value = None;
                let mut in_tangent = None;
                let mut out_tangent = None;
                let mut in_weight = None;
                let mut out_weight = None;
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
                        Field::InWeight => in_weight = map.next_value()?,
                        Field::OutWeight => out_weight = map.next_value()?,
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
                    in_weight,
                    out_weight,
                    ease,
                })
            }
        }

        const FIELDS: &[&str] = &[
            "time",
            "value",
            "in_tangent",
            "out_tangent",
            "in_weight",
            "out_weight",
            "ease",
        ];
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

impl<T> CurveStorage<T> {
    fn len(&self) -> usize {
        match self {
            Self::Lossless(keys) => keys.len(),
            Self::Compressed(backing) => backing.len(),
        }
    }

    fn time(&self, index: usize) -> f32 {
        match self {
            Self::Lossless(keys) => keys[index].time,
            Self::Compressed(backing) => backing.time(index),
        }
    }

    fn search_time(&self, time: f32) -> Result<usize, usize> {
        match self {
            Self::Lossless(keys) => keys.binary_search_by(|key| key.time.total_cmp(&time)),
            Self::Compressed(backing) => backing.search_time(time),
        }
    }

    fn count_at_or_before(&self, time: f32) -> usize {
        match self {
            Self::Lossless(keys) => keys.partition_point(|key| key.time.total_cmp(&time).is_le()),
            Self::Compressed(backing) => backing.count_at_or_before(time),
        }
    }
}

impl<T: Clone> CurveKeySource<T> for CurveStorage<T> {
    type Error = Infallible;

    fn len(&self) -> usize {
        self.len()
    }

    fn time(&self, index: usize) -> f32 {
        self.time(index)
    }

    fn value(&self, index: usize) -> T {
        match self {
            Self::Lossless(keys) => keys[index].value.clone(),
            Self::Compressed(backing) => backing.value(index),
        }
    }

    fn ease(&self, index: usize) -> Result<Option<Ease>, Infallible> {
        Ok(match self {
            Self::Lossless(keys) => keys[index].ease,
            Self::Compressed(_) => None,
        })
    }

    fn key(&self, index: usize) -> Result<CurveKey<T>, Infallible> {
        Ok(match self {
            Self::Lossless(keys) => keys[index].clone(),
            Self::Compressed(backing) => CurveKey::new(backing.time(index), backing.value(index)),
        })
    }

    fn search_time(&self, time: f32) -> Result<usize, usize> {
        self.search_time(time)
    }

    fn count_at_or_before(&self, time: f32) -> usize {
        self.count_at_or_before(time)
    }
}

/// Keyed curve over any [`CurveValue`] (or dynamically typed [`Value`] via [`ValueCurve`]).
#[derive(Clone)]
pub struct Curve<T> {
    storage: CurveStorage<T>,
    interpolation: CurveInterpolation,
    pre_extrapolation: CurveExtrapolation,
    post_extrapolation: CurveExtrapolation,
}

/// Dynamically typed keyed curve evaluating through [`acacia_value::interpolate`].
pub type ValueCurve = Curve<Value>;

impl<T> Default for Curve<T> {
    fn default() -> Self {
        Self::with_storage(CurveStorage::Lossless(Vec::new()), CurveInterpolation::Linear)
    }
}

impl<T: fmt::Debug + Clone> fmt::Debug for Curve<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut debug = f.debug_struct("Curve");
        debug
            .field("interpolation", &self.interpolation)
            .field("pre_extrapolation", &self.pre_extrapolation)
            .field("post_extrapolation", &self.post_extrapolation);
        match &self.storage {
            CurveStorage::Lossless(keys) => debug.field("keys", keys),
            CurveStorage::Compressed(backing) => debug.field("compressed_keys", &backing.len()),
        };
        debug.finish()
    }
}

impl<T: PartialEq + Clone> PartialEq for Curve<T> {
    fn eq(&self, other: &Self) -> bool {
        if self.interpolation != other.interpolation
            || self.pre_extrapolation != other.pre_extrapolation
            || self.post_extrapolation != other.post_extrapolation
            || self.len() != other.len()
        {
            return false;
        }
        match (&self.storage, &other.storage) {
            (CurveStorage::Lossless(a), CurveStorage::Lossless(b)) => a == b,
            _ => (0..self.len()).all(|i| self.key(i) == other.key(i)),
        }
    }
}

impl<T> Curve<T> {
    /// A curve over keys an engine importer or codec vouches for, sorted by IEEE total order
    /// so lookup stays total and panic-free.
    pub(crate) fn from_unchecked_keys_internal(mut keys: Vec<CurveKey<T>>, interpolation: CurveInterpolation) -> Self {
        keys.sort_by(|a, b| a.time.total_cmp(&b.time));
        Self::with_storage(CurveStorage::Lossless(keys), interpolation)
    }

    /// A curve over `storage` that holds its end values outside its keys.
    const fn with_storage(storage: CurveStorage<T>, interpolation: CurveInterpolation) -> Self {
        Self {
            storage,
            interpolation,
            pre_extrapolation: CurveExtrapolation::Clamp,
            post_extrapolation: CurveExtrapolation::Clamp,
        }
    }

    /// How the curve blends between its keys.
    pub fn interpolation(&self) -> CurveInterpolation {
        self.interpolation
    }

    /// How the curve continues before its first key.
    pub fn pre_extrapolation(&self) -> CurveExtrapolation {
        self.pre_extrapolation
    }

    /// How the curve continues after its last key.
    pub fn post_extrapolation(&self) -> CurveExtrapolation {
        self.post_extrapolation
    }

    /// The same curve, continuing before its first key by `extrapolation`.
    #[must_use]
    pub fn with_pre_extrapolation(mut self, extrapolation: CurveExtrapolation) -> Self {
        self.pre_extrapolation = extrapolation;
        self
    }

    /// The same curve, continuing after its last key by `extrapolation`.
    #[must_use]
    pub fn with_post_extrapolation(mut self, extrapolation: CurveExtrapolation) -> Self {
        self.post_extrapolation = extrapolation;
        self
    }

    /// Construct a curve backed by an immutable compressed or external key store.
    pub(crate) fn from_compressed_internal(
        backing: Arc<dyn CurveBacking<T>>,
        interpolation: CurveInterpolation,
    ) -> Self {
        Self::with_storage(CurveStorage::Compressed(backing), interpolation)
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
        self.storage.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Last keyframe's timestamp, or `0.0` when empty.
    pub fn duration(&self) -> f32 {
        let len = self.len();
        if len == 0 { 0.0 } else { self.storage.time(len - 1) }
    }

    /// Borrow lossless key storage, or `None` when backed by compressed storage.
    pub(crate) fn lossless_keys_internal(&self) -> Option<&[CurveKey<T>]> {
        match &self.storage {
            CurveStorage::Lossless(keys) => Some(keys),
            CurveStorage::Compressed(_) => None,
        }
    }

    /// Binary search for the segment containing `time`, returning `(lower_index, alpha)`.
    ///
    /// Clamps outside `[first, last]` using IEEE `total_cmp`.
    pub fn find_segment(&self, time: f32) -> (usize, f32) {
        find_segment_by(
            self.len(),
            |i| self.storage.time(i),
            |t| self.storage.search_time(t),
            time,
        )
    }

    /// Index of the key a stepped curve holds at `time`: the last key at or before `time`
    /// under total order, or `0` if before the first key.
    pub fn step_index(&self, time: f32) -> usize {
        self.storage.count_at_or_before(time).saturating_sub(1)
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

    (lower, segment_fraction(time_at(lower), time_at(upper), time))
}

/// How far `time` lies into the segment from `start` to `end`, or `0.0` for one without length.
fn segment_fraction(start: f32, end: f32, time: f32) -> f32 {
    let length = end - start;
    if length > 0.0 { (time - start) / length } else { 0.0 }
}

/// Stepped key index (glTF `STEP`) over any sorted timestamp slice under IEEE total order.
pub fn step_index_by(times: &[f32], time: f32) -> usize {
    times.partition_point(|t| t.total_cmp(&time).is_le()).saturating_sub(1)
}

impl<T: Clone> Curve<T> {
    /// Read key at `index`, decoding if compressed.
    pub fn key(&self, index: usize) -> Option<CurveKey<T>> {
        if index >= self.len() {
            return None;
        }
        let Ok(key) = self.storage.key(index);
        Some(key)
    }

    /// The keys in order of time.
    pub fn keys(&self) -> CurveKeyIter<'_, T> {
        CurveKeyIter {
            curve: self,
            index: 0,
            len: self.len(),
        }
    }
}

/// Iterator returned by [`Curve::keys`].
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
    /// A curve through `keys`, sorted by time. Refused when a time, value or tangent is not
    /// finite, two keys share a time, a weight lies outside `0..=1`, a Hermite segment
    /// overflows, or there are more than [`MAX_CURVE_KEYS`]. No keys makes the empty curve,
    /// which samples as zero.
    pub fn new(keys: Vec<CurveKey<T>>, interpolation: CurveInterpolation) -> Result<Self, CurveError> {
        Self::checked(keys, interpolation, false)
    }

    /// A curve over `[0, 1]`, as tween easing takes: [`Curve::new`] with at least two keys,
    /// the first at `0.0` and the last at `1.0`.
    pub fn normalized(keys: Vec<CurveKey<T>>, interpolation: CurveInterpolation) -> Result<Self, CurveError> {
        Self::checked(keys, interpolation, true)
    }

    fn checked(
        keys: Vec<CurveKey<T>>,
        interpolation: CurveInterpolation,
        normalized: bool,
    ) -> Result<Self, CurveError> {
        let curve = Self::from_unchecked_keys_internal(keys, interpolation);
        if let CurveStorage::Lossless(keys) = &curve.storage {
            validate_strict_keys(keys, interpolation, normalized)?;
        }
        Ok(curve)
    }

    /// A linear curve through `keys`, sorted by time and checked as [`Curve::new`] does.
    pub fn from_keys(keys: Vec<CurveKey<T>>) -> Result<Self, CurveError> {
        Self::new(keys, CurveInterpolation::Linear)
    }

    /// A linear curve through `(time, value)` pairs, sorted by time and checked as
    /// [`Curve::new`] does.
    pub fn from_pairs(pairs: impl IntoIterator<Item = (f32, T)>) -> Result<Self, CurveError> {
        Self::from_keys(
            pairs
                .into_iter()
                .map(|(time, value)| CurveKey::new(time, value))
                .collect(),
        )
    }

    /// A single-key curve holding `value`, which must be finite.
    pub fn constant(value: T) -> Result<Self, CurveError> {
        Self::from_keys(vec![CurveKey::new(0.0, value)])
    }

    /// Validate that this curve is stored losslessly and satisfies normalized `[0, 1]` bounds.
    pub(crate) fn validate_normalized_internal(&self) -> Result<(), CurveError> {
        match &self.storage {
            CurveStorage::Lossless(keys) => validate_strict_keys(keys, self.interpolation, true),
            CurveStorage::Compressed(_) => Err(CurveError::InvalidEndpoints),
        }
    }

    /// Evaluate the curve at `time`, continuing it outside its keys by its extrapolation.
    pub fn sample(&self, time: f32) -> T {
        let Ok(value) = sample_keys(
            &self.storage,
            self.interpolation,
            self.pre_extrapolation,
            self.post_extrapolation,
            time,
        );
        value
    }

    /// [`Curve::sample`], reading the segment `hint` remembers without a search.
    pub(crate) fn sample_near_internal(&self, time: f32, hint: &mut CurveSegmentHint) -> T {
        let Ok(value) = sample_keys_near(
            &self.storage,
            self.interpolation,
            self.pre_extrapolation,
            self.post_extrapolation,
            time,
            hint,
        );
        value
    }

    /// How fast the curve changes per unit of time at `time`, continuing it outside its keys
    /// by its extrapolation: the rate of a number, vector or length, the angular velocity in
    /// radians of a rotation, and the change of a color's linear-light channels. A `Step`
    /// curve and a held end do not change.
    pub fn sample_derivative(&self, time: f32) -> T::Rate {
        let Ok(rate) = sample_keys_derivative(
            &self.storage,
            self.interpolation,
            self.pre_extrapolation,
            self.post_extrapolation,
            time,
        );
        rate
    }

    /// Strictly evaluate a finite timestamp, continuing the curve outside its keys by its
    /// extrapolation.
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
        Self::normalized(keys, CurveInterpolation::Linear)
    }
}

fn validate_strict_keys<T: CurveValue>(
    keys: &[CurveKey<T>],
    interpolation: CurveInterpolation,
    normalized_endpoints: bool,
) -> Result<(), CurveError> {
    if normalized_endpoints && keys.len() < 2 {
        return Err(CurveError::EmptyKeys);
    }
    if keys.len() > MAX_CURVE_KEYS {
        return Err(CurveError::TooManyKeys);
    }
    if keys.iter().any(|key| !key.time.is_finite()) {
        return Err(CurveError::NonFiniteTime);
    }
    if normalized_endpoints && (keys[0].time != 0.0 || keys[keys.len() - 1].time != 1.0) {
        return Err(CurveError::InvalidEndpoints);
    }
    for key in keys {
        if !key.value.is_finite_value()
            || !key.in_tangent.as_ref().is_none_or(CurveValue::is_finite_value)
            || !key.out_tangent.as_ref().is_none_or(CurveValue::is_finite_value)
        {
            return Err(CurveError::NonFiniteValue);
        }
        if !key.has_valid_weights() {
            return Err(CurveError::InvalidWeight);
        }
    }
    if keys.windows(2).any(|pair| pair[0].time >= pair[1].time) {
        return Err(CurveError::DuplicateTime);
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
pub fn sample_linear_pairs<P: Copy + Into<(f32, f32)>>(samples: &[P], t: f32) -> f32 {
    let Some(&first) = samples.first() else {
        return 0.0;
    };
    let first = first.into();
    if samples.len() == 1 || t <= first.0 || t.is_nan() {
        return first.1;
    }
    let last = samples[samples.len() - 1].into();
    if t >= last.0 {
        return last.1;
    }
    for window in samples.windows(2) {
        let (x0, y0) = window[0].into();
        let (x1, y1) = window[1].into();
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
            CurveStorage::Compressed(_) => self.keys().collect(),
        };
        let interpolation = !human || self.interpolation != CurveInterpolation::Linear;
        let pre_extrapolation = !human || !self.pre_extrapolation.is_clamp();
        let post_extrapolation = !human || !self.post_extrapolation.is_clamp();
        let fields = 1 + usize::from(interpolation) + usize::from(pre_extrapolation) + usize::from(post_extrapolation);
        let mut s = serializer.serialize_struct("Curve", fields)?;
        s.serialize_field("keys", &keys)?;
        if interpolation {
            s.serialize_field("interpolation", &self.interpolation)?;
        }
        if pre_extrapolation {
            s.serialize_field("pre_extrapolation", &self.pre_extrapolation)?;
        }
        if post_extrapolation {
            s.serialize_field("post_extrapolation", &self.post_extrapolation)?;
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
            PreExtrapolation,
            PostExtrapolation,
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
                let pre_extrapolation = seq.next_element()?.unwrap_or_default();
                let post_extrapolation = seq.next_element()?.unwrap_or_default();
                validate_and_build(keys, interpolation, [pre_extrapolation, post_extrapolation])
            }

            fn visit_map<V: MapAccess<'de>>(self, mut map: V) -> Result<Curve<T>, V::Error> {
                let mut keys = None;
                let mut interpolation = None;
                let mut pre_extrapolation = None;
                let mut post_extrapolation = None;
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
                        Field::PreExtrapolation => {
                            if pre_extrapolation.is_some() {
                                return Err(de::Error::duplicate_field("pre_extrapolation"));
                            }
                            pre_extrapolation = Some(map.next_value()?);
                        }
                        Field::PostExtrapolation => {
                            if post_extrapolation.is_some() {
                                return Err(de::Error::duplicate_field("post_extrapolation"));
                            }
                            post_extrapolation = Some(map.next_value()?);
                        }
                    }
                }
                let keys: Vec<CurveKey<T>> = keys.ok_or_else(|| de::Error::missing_field("keys"))?;
                let interpolation = interpolation.unwrap_or_default();
                let extrapolation = [
                    pre_extrapolation.unwrap_or_default(),
                    post_extrapolation.unwrap_or_default(),
                ];
                validate_and_build(keys, interpolation, extrapolation)
            }
        }

        fn validate_and_build<T, E: de::Error>(
            keys: Vec<CurveKey<T>>,
            interpolation: CurveInterpolation,
            [pre_extrapolation, post_extrapolation]: [CurveExtrapolation; 2],
        ) -> Result<Curve<T>, E> {
            for (index, key) in keys.iter().enumerate() {
                if !key.time.is_finite() {
                    return Err(de::Error::custom(alloc::format!(
                        "curve key {index} has a non-finite time"
                    )));
                }
                if !key.has_valid_weights() {
                    return Err(de::Error::custom(alloc::format!(
                        "curve key {index} has a weight outside 0..=1"
                    )));
                }
            }
            let mut curve = Curve::from_unchecked_keys_internal(keys, interpolation);
            let shared = (1..curve.len()).find(|&index| curve.storage.time(index - 1) >= curve.storage.time(index));
            if let Some(index) = shared {
                let time = curve.storage.time(index);
                return Err(de::Error::custom(alloc::format!(
                    "{}: {time}",
                    CurveError::DuplicateTime
                )));
            }
            curve.pre_extrapolation = pre_extrapolation;
            curve.post_extrapolation = post_extrapolation;
            Ok(curve)
        }

        const FIELDS: &[&str] = &["keys", "interpolation", "pre_extrapolation", "post_extrapolation"];
        deserializer.deserialize_struct("Curve", FIELDS, CurveVisitor(PhantomData))
    }
}
