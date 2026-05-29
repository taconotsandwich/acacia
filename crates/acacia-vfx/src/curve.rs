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

/// A keyframed scalar/vector curve evaluated over normalized lifetime.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Curve<T: Lerp + Copy> {
    keys: Vec<CurveKey<T>>,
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
pub struct Gradient<T: Lerp + Copy> {
    keys: Vec<CurveKey<T>>,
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
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn empty_curve_returns_default() {
        let c: Curve<f32> = Curve::from_pairs(std::iter::empty());
        assert!(c.is_empty());
        assert_eq!(c.sample(0.5), 0.0);
        let v: Curve<Vec3> = Curve::from_pairs(std::iter::empty());
        assert_eq!(v.sample(0.5), Vec3::ZERO);
    }

    #[test]
    fn constant_curve() {
        let c = Curve::constant(2.5_f32);
        assert_eq!(c.sample(0.0), 2.5);
        assert_eq!(c.sample(0.5), 2.5);
        assert_eq!(c.sample(1.0), 2.5);
    }

    #[test]
    fn sampling_at_keys_returns_key_values() {
        let c = Curve::from_pairs([(0.0, 0.0_f32), (0.5, 10.0), (1.0, 20.0)]);
        assert_eq!(c.sample(0.0), 0.0);
        assert_eq!(c.sample(0.5), 10.0);
        assert_eq!(c.sample(1.0), 20.0);
    }

    #[test]
    fn sampling_between_keys_interpolates() {
        let c = Curve::from_pairs([(0.0, 0.0_f32), (1.0, 10.0)]);
        assert!((c.sample(0.25) - 2.5).abs() < 1e-6);
        assert!((c.sample(0.5) - 5.0).abs() < 1e-6);
        assert!((c.sample(0.75) - 7.5).abs() < 1e-6);
    }

    #[test]
    fn clamps_outside_range() {
        let c = Curve::from_pairs([(0.25, 3.0_f32), (0.75, 9.0)]);
        // Before first key -> first value.
        assert_eq!(c.sample(-1.0), 3.0);
        assert_eq!(c.sample(0.0), 3.0);
        // After last key -> last value.
        assert_eq!(c.sample(2.0), 9.0);
        assert_eq!(c.sample(1.0), 9.0);
    }

    #[test]
    fn from_pairs_sorts_unsorted_input() {
        let c = Curve::from_pairs([(1.0, 20.0_f32), (0.0, 0.0), (0.5, 10.0)]);
        let ts: Vec<f32> = c.keys().iter().map(|k| k.t).collect();
        assert_eq!(ts, vec![0.0, 0.5, 1.0]);
        assert_eq!(c.sample(0.5), 10.0);
    }

    #[test]
    fn sort_keys_is_nan_safe_and_deterministic() {
        // `sort_keys` (via `from_pairs`) must not panic when a key time is NaN
        // and must keep every key. With the old `partial_cmp(...).unwrap_or`
        // comparator a NaN makes the order non-total (and can panic under some
        // std sorts); `total_cmp` defines a total order, so the finite keys
        // stay sorted ascending and the NaN sorts to one end.
        let c = Curve::from_pairs([(1.0, 20.0_f32), (f32::NAN, 99.0), (0.0, 0.0), (0.5, 10.0)]);
        let ts: Vec<f32> = c.keys().iter().map(|k| k.t).collect();
        assert_eq!(ts.len(), 4, "no keys dropped");
        // The finite times, in resulting order, are ascending.
        let finite: Vec<f32> = ts.into_iter().filter(|t| t.is_finite()).collect();
        assert_eq!(finite, vec![0.0, 0.5, 1.0], "finite keys stay sorted");
    }

    #[test]
    fn binary_search_path_many_keys() {
        // 8 keys forces the binary-search branch (> 4).
        let pairs: Vec<(f32, f32)> = (0..8).map(|i| (i as f32 / 7.0, i as f32)).collect();
        let c = Curve::from_pairs(pairs);
        // Exact keys.
        for i in 0..8 {
            let t = i as f32 / 7.0;
            assert!((c.sample(t) - i as f32).abs() < 1e-4);
        }
        // Midpoint between key 2 and 3.
        let mid_t = (2.0 / 7.0 + 3.0 / 7.0) / 2.0;
        assert!((c.sample(mid_t) - 2.5).abs() < 1e-4);
    }

    #[test]
    fn vector_curve_interpolates_componentwise() {
        let c = Curve::from_pairs([
            (0.0, Vec3::new(0.0, 0.0, 0.0)),
            (1.0, Vec3::new(2.0, 4.0, 6.0)),
        ]);
        let mid = c.sample(0.5);
        assert!(mid.abs_diff_eq(Vec3::new(1.0, 2.0, 3.0), 1e-6));
    }

    #[test]
    fn gradient_behaves_like_curve() {
        let g = Gradient::from_pairs([
            (0.0, Vec4::new(0.0, 0.0, 0.0, 1.0)),
            (1.0, Vec4::new(1.0, 1.0, 1.0, 1.0)),
        ]);
        let mid = g.sample(0.5);
        assert!(mid.abs_diff_eq(Vec4::new(0.5, 0.5, 0.5, 1.0), 1e-6));
        let empty: Gradient<Vec4> = Gradient::from_keys(Vec::new());
        assert_eq!(empty.sample(0.3), Vec4::ZERO);
    }

    #[test]
    fn serde_round_trip() {
        let c = Curve::from_pairs([(0.0, 1.0_f32), (1.0, 2.0)]);
        let json = serde_json::to_string(&c).expect("serialize");
        let back: Curve<f32> = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(c, back);
    }

    proptest! {
        /// Sampling exactly at a key returns that key's value (for distinct
        /// strictly-increasing times).
        #[test]
        fn sample_at_key_returns_value(
            values in proptest::collection::vec(-100.0f32..100.0, 1..8),
        ) {
            let pairs: Vec<(f32, f32)> = values
                .iter()
                .enumerate()
                .map(|(i, &v)| (i as f32 / (values.len().max(1)) as f32, v))
                .collect();
            let curve = Curve::from_pairs(pairs.clone());
            for (t, v) in &pairs {
                prop_assert!((curve.sample(*t) - v).abs() < 1e-3);
            }
        }

        /// For a monotonically increasing key set, an in-between sample lies
        /// between the bracketing key values, and out-of-range clamps.
        #[test]
        fn monotonic_interpolation_stays_in_bounds(
            start in -50.0f32..0.0,
            step in 0.1f32..50.0,
            t in 0.0f32..1.0,
        ) {
            // Four increasing keys at t = 0, 1/3, 2/3, 1.
            let pairs = [
                (0.0, start),
                (1.0 / 3.0, start + step),
                (2.0 / 3.0, start + 2.0 * step),
                (1.0, start + 3.0 * step),
            ];
            let curve = Curve::from_pairs(pairs);
            let v = curve.sample(t);
            let lo = start;
            let hi = start + 3.0 * step;
            prop_assert!(v >= lo - 1e-3 && v <= hi + 1e-3);
            // Clamping behavior.
            prop_assert!((curve.sample(-1.0) - lo).abs() < 1e-3);
            prop_assert!((curve.sample(2.0) - hi).abs() < 1e-3);
        }
    }
}
