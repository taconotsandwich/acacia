//! Keyframed curves and gradients with linear interpolation.
//!
//! [`Curve<T>`] and [`Gradient<T>`] are thin wrappers over a list of keys
//! sorted by their normalized time `t` in `[0, 1]`. They back the
//! "*-over-lifetime" modifiers (size, color, velocity, ...) described in the
//! particle spec.
//!
//! Evaluation clamps `t` to `[0, 1]`, returns the first/last key value when
//! `t` falls outside the key range, and otherwise linearly interpolates
//! between the two bracketing keys. For the common case of `<= 4` keys a
//! linear scan is used (cheaper than binary search and branch-prediction
//! friendly); larger key sets fall back to binary search.

use glam::{Vec2, Vec3, Vec4};
use serde::{Deserialize, Serialize};

/// Threshold below which a linear scan is used instead of binary search.
const LINEAR_SCAN_MAX_KEYS: usize = 4;

/// Linear interpolation between two values of the same type.
///
/// `t` is expected in `[0, 1]` but implementations must not panic for values
/// outside that range (they simply extrapolate).
pub trait Lerp {
    /// Interpolate from `self` (at `t = 0`) toward `other` (at `t = 1`).
    fn lerp(self, other: Self, t: f32) -> Self;
}

impl Lerp for f32 {
    #[inline]
    fn lerp(self, other: Self, t: f32) -> Self {
        self + (other - self) * t
    }
}

impl Lerp for Vec2 {
    #[inline]
    fn lerp(self, other: Self, t: f32) -> Self {
        Vec2::lerp(self, other, t)
    }
}

impl Lerp for Vec3 {
    #[inline]
    fn lerp(self, other: Self, t: f32) -> Self {
        Vec3::lerp(self, other, t)
    }
}

impl Lerp for Vec4 {
    #[inline]
    fn lerp(self, other: Self, t: f32) -> Self {
        Vec4::lerp(self, other, t)
    }
}

/// A single keyframe: a value anchored at normalized time `t`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CurveKey<T> {
    /// Normalized time in `[0, 1]`.
    pub t: f32,
    /// The value at this key.
    pub value: T,
}

impl<T> CurveKey<T> {
    /// Construct a key at time `t` with `value`.
    pub fn new(t: f32, value: T) -> Self {
        Self { t, value }
    }
}

/// Shared interpolation routine over a slice of keys sorted by `t`.
///
/// Returns `T::default()` for an empty slice (see [`Curve::sample`] for the
/// documented behavior), the single value for a one-key slice, and otherwise
/// the clamped / interpolated value.
fn sample_keys<T: Lerp + Copy + Default>(keys: &[CurveKey<T>], t: f32) -> T {
    match keys.first() {
        None => return T::default(),
        Some(first) if keys.len() == 1 => return first.value,
        _ => {}
    }

    let t = t.clamp(0.0, 1.0);

    // Endpoints: before the first key or at/after the last key.
    let first = &keys[0];
    let last = &keys[keys.len() - 1];
    if t <= first.t {
        return first.value;
    }
    if t >= last.t {
        return last.value;
    }

    // Find the first key whose time is strictly greater than `t`; the pair
    // (hi - 1, hi) brackets `t`.
    let hi = if keys.len() <= LINEAR_SCAN_MAX_KEYS {
        // Linear scan.
        let mut idx = keys.len() - 1;
        for (i, key) in keys.iter().enumerate() {
            if key.t > t {
                idx = i;
                break;
            }
        }
        idx
    } else {
        // Binary search for the partition point.
        keys.partition_point(|key| key.t <= t)
    };

    let a = &keys[hi - 1];
    let b = &keys[hi];
    let span = b.t - a.t;
    if span <= f32::EPSILON {
        // Coincident keys: avoid division by zero, prefer the later value.
        return b.value;
    }
    let local = (t - a.t) / span;
    a.value.lerp(b.value, local)
}

/// Sort keys ascending by `t`, using a stable sort to preserve the relative
/// order of keys that share a time.
///
/// Comparison uses [`f32::total_cmp`], a *total* order over all `f32` values
/// (including NaN), so the comparator is always well-defined. A
/// `partial_cmp(...).unwrap_or(Equal)` comparator is non-total when a `t` is
/// NaN, which can scramble the ordering and panic under some `slice::sort`
/// implementations; `total_cmp` keeps the sort deterministic and NaN-safe
/// (a NaN `t` sorts to one end rather than corrupting the order).
fn sort_keys<T>(keys: &mut [CurveKey<T>]) {
    keys.sort_by(|a, b| a.t.total_cmp(&b.t));
}

/// The serialized form of a [`Curve`] or [`Gradient`]: the key list exactly as
/// authored. Deserialization goes through [`sorted_keys`], so a hand-edited
/// document with keys out of order samples the same as a sorted one.
#[derive(Deserialize)]
struct KeysRepr<T> {
    keys: Vec<CurveKey<T>>,
}

/// Validate and sort deserialized keys: every `t` must be finite (a NaN or
/// infinite time has no place on a normalized lifetime), then keys are sorted
/// ascending by `t` like every constructor does.
fn sorted_keys<T>(repr: KeysRepr<T>) -> Result<Vec<CurveKey<T>>, String> {
    let mut keys = repr.keys;
    if let Some(key) = keys.iter().find(|key| !key.t.is_finite()) {
        return Err(format!("curve key time must be finite, found {}", key.t));
    }
    sort_keys(&mut keys);
    Ok(keys)
}

/// A keyframed scalar/vector curve evaluated over normalized lifetime.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "KeysRepr<T>")]
pub struct Curve<T: Lerp + Copy> {
    keys: Vec<CurveKey<T>>,
}

impl<T: Lerp + Copy> TryFrom<KeysRepr<T>> for Curve<T> {
    type Error = String;

    fn try_from(repr: KeysRepr<T>) -> Result<Self, Self::Error> {
        sorted_keys(repr).map(|keys| Self { keys })
    }
}

impl<T: Lerp + Copy> Curve<T> {
    /// Build a curve from `(t, value)` pairs. The keys are sorted by `t`.
    ///
    /// Construction never fails; an empty input yields an empty curve whose
    /// [`sample`](Self::sample) returns `T::default()`.
    pub fn from_pairs(pairs: impl IntoIterator<Item = (f32, T)>) -> Self {
        let mut keys: Vec<CurveKey<T>> = pairs
            .into_iter()
            .map(|(t, value)| CurveKey::new(t, value))
            .collect();
        sort_keys(&mut keys);
        Self { keys }
    }

    /// Build a curve from pre-built keys, sorting them by `t`.
    pub fn from_keys(mut keys: Vec<CurveKey<T>>) -> Self {
        sort_keys(&mut keys);
        Self { keys }
    }

    /// Build a constant curve with a single key at `t = 0`.
    pub fn constant(value: T) -> Self {
        Self {
            keys: vec![CurveKey::new(0.0, value)],
        }
    }

    /// The (sorted) keys backing this curve.
    pub fn keys(&self) -> &[CurveKey<T>] {
        &self.keys
    }

    /// Returns `true` if the curve has no keys.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Sample the curve at normalized time `t`.
    ///
    /// `t` is clamped to `[0, 1]`. For `t` before the first key the first
    /// value is returned; for `t` at or after the last key the last value is
    /// returned; otherwise the two bracketing keys are linearly interpolated.
    ///
    /// An empty curve returns `T::default()` (the zero value). Constructors do
    /// not guarantee a key is present, so this is the documented fallback
    /// rather than a panic.
    pub fn sample(&self, t: f32) -> T
    where
        T: Default,
    {
        sample_keys(&self.keys, t)
    }
}

/// A keyframed gradient (e.g. color over lifetime). Identical in behavior to
/// [`Curve`]; the distinct type documents intent at call sites.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "KeysRepr<T>")]
pub struct Gradient<T: Lerp + Copy> {
    keys: Vec<CurveKey<T>>,
}

impl<T: Lerp + Copy> TryFrom<KeysRepr<T>> for Gradient<T> {
    type Error = String;

    fn try_from(repr: KeysRepr<T>) -> Result<Self, Self::Error> {
        sorted_keys(repr).map(|keys| Self { keys })
    }
}

impl<T: Lerp + Copy> Gradient<T> {
    /// Build a gradient from `(t, value)` pairs. The keys are sorted by `t`.
    pub fn from_pairs(pairs: impl IntoIterator<Item = (f32, T)>) -> Self {
        let mut keys: Vec<CurveKey<T>> = pairs
            .into_iter()
            .map(|(t, value)| CurveKey::new(t, value))
            .collect();
        sort_keys(&mut keys);
        Self { keys }
    }

    /// Build a gradient from pre-built keys, sorting them by `t`.
    pub fn from_keys(mut keys: Vec<CurveKey<T>>) -> Self {
        sort_keys(&mut keys);
        Self { keys }
    }

    /// Build a constant gradient with a single key at `t = 0`.
    pub fn constant(value: T) -> Self {
        Self {
            keys: vec![CurveKey::new(0.0, value)],
        }
    }

    /// The (sorted) keys backing this gradient.
    pub fn keys(&self) -> &[CurveKey<T>] {
        &self.keys
    }

    /// Returns `true` if the gradient has no keys.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Sample the gradient at normalized time `t`. See [`Curve::sample`] for
    /// the clamping and empty-gradient semantics.
    pub fn sample(&self, t: f32) -> T
    where
        T: Default,
    {
        sample_keys(&self.keys, t)
    }
}

#[cfg(test)]
#[path = "tests/curve/mod.rs"]
mod tests;
