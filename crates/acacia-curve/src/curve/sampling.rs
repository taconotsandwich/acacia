//! Sampling keys: the segment a time falls in, its interpolation and ease, and how the curve
//! continues outside its keys.

use core::cmp::Ordering;

use super::{CurveExtrapolation, CurveInterpolation, CurveKey, CurveValue, find_segment_by, segment_fraction};
use crate::Ease;

/// The keys a curve samples, read by index: a [`super::Curve`]'s own storage, or keys a caller
/// keeps in its own layout. Key times are sorted under IEEE total order.
pub trait CurveKeySource<T> {
    /// What reading a key can fail with.
    type Error;

    /// The number of keys.
    fn len(&self) -> usize;

    /// Whether there are no keys.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The time of the key at `index`.
    fn time(&self, index: usize) -> f32;

    /// The value of the key at `index`.
    fn value(&self, index: usize) -> T;

    /// The ease of the key at `index`, which shapes the segment the key starts.
    fn ease(&self, index: usize) -> Result<Option<Ease>, Self::Error>;

    /// The key at `index`, with its tangents and ease.
    fn key(&self, index: usize) -> Result<CurveKey<T>, Self::Error>;

    /// A binary search of the key times for `time` under IEEE total order.
    fn search_time(&self, time: f32) -> Result<usize, usize>;

    /// How many keys sit at or before `time` under IEEE total order.
    fn count_at_or_before(&self, time: f32) -> usize;
}

/// The segment a read of a curve found, for the next read at a time close by. It is checked
/// against the keys before it is used, so one left by other keys costs a search and never
/// changes a value.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CurveSegmentHint(u32);

impl CurveSegmentHint {
    fn remember(&mut self, index: usize) {
        // An index past `u32` is cut short, and the next read searches.
        self.0 = index as u32;
    }

    /// The segment a search for `time` finds and the fraction `time` lies at in it, when that
    /// is the remembered segment or one beside it. `None` where only a search tells: at or
    /// before the first key, at or past the last, further away, or on a time keys share.
    fn segment_at<T, K: CurveKeySource<T> + ?Sized>(&mut self, keys: &K, time: f32) -> Option<(usize, f32)> {
        let last = keys.len().checked_sub(1)?;
        let mut index = self.0 as usize;
        if index >= last {
            return None;
        }
        let (mut start, mut end) = (keys.time(index), keys.time(index + 1));
        if time.total_cmp(&end).is_gt() {
            index += 1;
            if index == last {
                return None;
            }
            (start, end) = (end, keys.time(index + 1));
            self.remember(index);
        } else if time.total_cmp(&start).is_le() {
            index = index.checked_sub(1)?;
            (start, end) = (keys.time(index), start);
            self.remember(index);
        }
        let inside = time.total_cmp(&start).is_gt()
            && match time.total_cmp(&end) {
                Ordering::Less => true,
                Ordering::Equal => index + 1 < last && keys.time(index + 2).total_cmp(&time).is_gt(),
                Ordering::Greater => false,
            };
        inside.then(|| (index, segment_fraction(start, end, time)))
    }
}

/// Sample `keys` at `time` the way a [`super::Curve`] with this interpolation and these
/// extrapolations samples its own keys.
///
/// Inside the keys, the segment around `time` is read at its eased fraction. Outside them,
/// `pre` continues the curve before the first key and `post` after the last: `Clamp` holds
/// the end value, `Loop` and `PingPong` read the keyed range again, `LoopWithOffset` also
/// shifts each repeat by the change from the first key to the last, and `Linear` follows the
/// slope at the end key, holding the end value where that slope is infinite. A non-finite
/// `time`, or keys that all share one time, hold the end values.
///
/// A `Step` read takes one value. A `Linear` or `CubicSpline` read takes the values it blends
/// and the ease of both keys of its segment, so either ease failing fails the read. Only
/// `CubicHermite` and the slope a `Linear` side follows read whole keys.
pub fn sample_keys<T: CurveValue, K: CurveKeySource<T> + ?Sized>(
    keys: &K,
    interpolation: CurveInterpolation,
    pre: CurveExtrapolation,
    post: CurveExtrapolation,
    time: f32,
) -> Result<T, K::Error> {
    sample_searching(keys, interpolation, pre, post, time, &mut CurveSegmentHint::default())
}

/// [`sample_keys`], without a search when `time` falls in the segment `hint` remembers or in
/// one beside it. `hint` then remembers the segment this read found.
pub(crate) fn sample_keys_near<T: CurveValue, K: CurveKeySource<T> + ?Sized>(
    keys: &K,
    interpolation: CurveInterpolation,
    pre: CurveExtrapolation,
    post: CurveExtrapolation,
    time: f32,
    hint: &mut CurveSegmentHint,
) -> Result<T, K::Error> {
    let Some((index, alpha)) = hint.segment_at(keys, time) else {
        return sample_searching(keys, interpolation, pre, post, time, hint);
    };
    if interpolation == CurveInterpolation::Step {
        let reached = usize::from(keys.time(index + 1).total_cmp(&time).is_le());
        return Ok(keys.value(index + reached));
    }
    sample_segment(keys, interpolation, index, alpha)
}

/// [`sample_keys`], leaving the segment it searched for in `found`.
fn sample_searching<T: CurveValue, K: CurveKeySource<T> + ?Sized>(
    keys: &K,
    interpolation: CurveInterpolation,
    pre: CurveExtrapolation,
    post: CurveExtrapolation,
    time: f32,
    found: &mut CurveSegmentHint,
) -> Result<T, K::Error> {
    match keys.len() {
        0 => return Ok(T::zero()),
        1 => return Ok(keys.value(0)),
        _ => {}
    }
    let (first, last) = (keys.time(0), keys.time(keys.len() - 1));
    let Some((extrapolation, end)) = outside(first, last, pre, post, time) else {
        return sample_inside(keys, interpolation, time, found);
    };
    match place_outside(first, last, extrapolation, end, time) {
        Placement::Held { time } => sample_inside(keys, interpolation, time, found),
        Placement::Keys { time, cycles, .. } => {
            let value = sample_inside(keys, interpolation, time, found)?;
            if cycles == 0.0 {
                return Ok(value);
            }
            let last = keys.len() - 1;
            let first_key = CurveKey::new(keys.time(0), keys.value(0));
            let last_key = CurveKey::new(keys.time(last), keys.value(last));
            let climb = T::segment_rate(
                CurveInterpolation::Linear,
                [&first_key.value, &last_key.value],
                &first_key,
                &last_key,
                0.0,
                1.0,
            );
            Ok(T::advance(&value, &climb, cycles))
        }
        Placement::Line { end, distance } => {
            let (index, alpha, end_time) = match end {
                End::First => (0, 0.0, first),
                End::Last => (keys.len() - 2, 1.0, last),
            };
            let value = sample_inside(keys, interpolation, end_time, found)?;
            let rate = segment_rate(keys, interpolation, index, alpha, 1.0)?;
            Ok(T::advance(&value, &rate, distance))
        }
    }
}

/// How fast `keys` change per unit of time at `time`: the derivative of [`sample_keys`]
/// with the same interpolation and extrapolations.
///
/// Inside the keys it is the slope of the segment around `time` through its ease. A `Step`
/// curve, a `Clamp` side, a single key, keys that all share one time and a non-finite `time`
/// do not change. A `PingPong` repeat running backwards changes the other way, and `Linear`
/// keeps the slope at the end key.
pub fn sample_keys_derivative<T: CurveValue, K: CurveKeySource<T> + ?Sized>(
    keys: &K,
    interpolation: CurveInterpolation,
    pre: CurveExtrapolation,
    post: CurveExtrapolation,
    time: f32,
) -> Result<T::Rate, K::Error> {
    let still = |value: T| {
        let key = CurveKey::new(0.0, value);
        T::segment_rate(CurveInterpolation::Step, [&key.value; 2], &key, &key, 0.0, 0.0)
    };
    if keys.len() < 2 || !time.is_finite() || interpolation == CurveInterpolation::Step {
        return Ok(still(if keys.is_empty() { T::zero() } else { keys.value(0) }));
    }
    let (first, last) = (keys.time(0), keys.time(keys.len() - 1));
    match place(first, last, pre, post, time) {
        Placement::Held { .. } => Ok(still(keys.value(0))),
        Placement::Keys { time, backwards, .. } => {
            let (index, alpha) = find_segment_by(keys.len(), |i| keys.time(i), |t| keys.search_time(t), time);
            segment_rate(keys, interpolation, index, alpha, if backwards { -1.0 } else { 1.0 })
        }
        Placement::Line { end: End::First, .. } => segment_rate(keys, interpolation, 0, 0.0, 1.0),
        Placement::Line { end: End::Last, .. } => segment_rate(keys, interpolation, keys.len() - 2, 1.0, 1.0),
    }
}

/// The end of the keyed range a curve continues from.
enum End {
    First,
    Last,
}

/// Where a sample time lands once the curve's extrapolation applies.
enum Placement {
    /// Hold the keys at `time`, which a `Clamp` side, a non-finite time or keys without a
    /// span leave where it is.
    Held { time: f32 },
    /// Read the keys at `time`, then shift the value by `cycles` repeats of the change from
    /// the first key to the last. A repeat running `backwards` reads the keys in reverse.
    Keys { time: f32, cycles: f32, backwards: bool },
    /// Continue from an end key along the curve's slope there for `distance` units of time.
    Line { end: End, distance: f32 },
}

/// The time inside the keyed range `first..=last` a stepped read of keys at `time` holds:
/// `Loop`, `PingPong` and `LoopWithOffset` read the keyed range again, and `Clamp` and
/// `Linear` hold the end key.
pub fn wrap_time(first: f32, last: f32, pre: CurveExtrapolation, post: CurveExtrapolation, time: f32) -> f32 {
    match place(first, last, pre, post, time) {
        Placement::Held { time } | Placement::Keys { time, .. } => time.clamp(first, last),
        Placement::Line { end: End::First, .. } => first,
        Placement::Line { end: End::Last, .. } => last,
    }
}

/// The end of the keyed range `first..=last` that `time` lies past and the extrapolation
/// that continues the curve there, or `None` for a time the keys cover.
fn outside(
    first: f32,
    last: f32,
    pre: CurveExtrapolation,
    post: CurveExtrapolation,
    time: f32,
) -> Option<(CurveExtrapolation, End)> {
    if time < first {
        Some((pre, End::First))
    } else if time > last {
        Some((post, End::Last))
    } else {
        None
    }
}

fn place(first: f32, last: f32, pre: CurveExtrapolation, post: CurveExtrapolation, time: f32) -> Placement {
    match outside(first, last, pre, post, time) {
        Some((extrapolation, end)) => place_outside(first, last, extrapolation, end, time),
        None => Placement::Keys {
            time,
            cycles: 0.0,
            backwards: false,
        },
    }
}

/// Where a `time` past the `end` of the keyed range lands under `extrapolation`.
fn place_outside(first: f32, last: f32, extrapolation: CurveExtrapolation, end: End, time: f32) -> Placement {
    let span = f64::from(last) - f64::from(first);
    if !time.is_finite() || span <= 0.0 {
        return Placement::Held { time };
    }
    match extrapolation {
        CurveExtrapolation::Clamp => Placement::Held { time },
        CurveExtrapolation::Linear => {
            let distance = match end {
                End::First => time - first,
                End::Last => time - last,
            };
            Placement::Line { end, distance }
        }
        CurveExtrapolation::Loop | CurveExtrapolation::PingPong | CurveExtrapolation::LoopWithOffset => {
            let offset = f64::from(time) - f64::from(first);
            let cycles = libm::floor(offset / span);
            let into_cycle = offset - cycles * span;
            let backwards = extrapolation == CurveExtrapolation::PingPong && libm::fmod(cycles, 2.0) != 0.0;
            let inside = if backwards {
                f64::from(last) - into_cycle
            } else {
                f64::from(first) + into_cycle
            };
            let cycles = if extrapolation == CurveExtrapolation::LoopWithOffset {
                cycles as f32
            } else {
                0.0
            };
            Placement::Keys {
                time: (inside as f32).clamp(first, last),
                cycles,
                backwards,
            }
        }
    }
}

/// Sample the keys at `time`, clamped into the keyed range, leaving the segment in `found`.
fn sample_inside<T: CurveValue, K: CurveKeySource<T> + ?Sized>(
    keys: &K,
    interpolation: CurveInterpolation,
    time: f32,
    found: &mut CurveSegmentHint,
) -> Result<T, K::Error> {
    if interpolation == CurveInterpolation::Step {
        let held = keys.count_at_or_before(time).saturating_sub(1);
        found.remember(held);
        return Ok(keys.value(held));
    }
    let (index, alpha) = find_segment_by(keys.len(), |i| keys.time(i), |t| keys.search_time(t), time);
    found.remember(index);
    sample_segment(keys, interpolation, index, alpha)
}

/// The value at the fraction `alpha` of segment `index`, through the ease of the key that
/// starts it.
fn sample_segment<T: CurveValue, K: CurveKeySource<T> + ?Sized>(
    keys: &K,
    interpolation: CurveInterpolation,
    index: usize,
    alpha: f32,
) -> Result<T, K::Error> {
    if interpolation == CurveInterpolation::CubicHermite {
        let k0 = keys.key(index)?;
        let k1 = keys.key(index + 1)?;
        return Ok(T::cubic_hermite(&k0, &k1, eased(k0.ease, alpha)));
    }
    let ease = keys.ease(index)?;
    keys.ease(index + 1)?;
    let alpha = eased(ease, alpha);
    let (start, end) = (keys.value(index), keys.value(index + 1));
    if interpolation == CurveInterpolation::Linear {
        return Ok(T::lerp_value(&start, &end, alpha));
    }
    let before = if index > 0 {
        keys.value(index - 1)
    } else {
        start.clone()
    };
    let after = if index + 2 < keys.len() {
        keys.value(index + 2)
    } else {
        end.clone()
    };
    Ok(T::catmull_rom(&before, &start, &end, &after, alpha))
}

/// The fraction of a segment `alpha` reads at through the ease of the key that starts it.
#[inline]
fn eased(ease: Option<Ease>, alpha: f32) -> f32 {
    match ease {
        Some(ease) => ease.evaluate(alpha),
        None => alpha,
    }
}

/// How fast segment `index` changes per unit of time at its fraction `alpha`, through the
/// first key's ease, times `direction`. A segment without length, or whose ease rises
/// vertically there, does not change.
fn segment_rate<T: CurveValue, K: CurveKeySource<T> + ?Sized>(
    keys: &K,
    interpolation: CurveInterpolation,
    index: usize,
    alpha: f32,
    direction: f64,
) -> Result<T::Rate, K::Error> {
    let k0 = keys.key(index)?;
    let k1 = keys.key(index + 1)?;
    let [p0, p3] = neighbours(keys, interpolation, index);
    let (alpha, slope) = match k0.ease {
        Some(ease) => (ease.evaluate(alpha), ease.slope(alpha)),
        None => (alpha, 1.0),
    };
    let scale = direction * f64::from(slope) / (f64::from(k1.time) - f64::from(k0.time));
    let scale = if scale.is_finite() { scale } else { 0.0 };
    let neighbours = [p0.as_ref().unwrap_or(&k0.value), p3.as_ref().unwrap_or(&k1.value)];
    Ok(T::segment_rate(interpolation, neighbours, &k0, &k1, alpha, scale))
}

/// The values before and after segment `index` a `CubicSpline` bends through, where the
/// keys have them: at the ends the segment's own keys stand in.
fn neighbours<T: CurveValue, K: CurveKeySource<T> + ?Sized>(
    keys: &K,
    interpolation: CurveInterpolation,
    index: usize,
) -> [Option<T>; 2] {
    if interpolation != CurveInterpolation::CubicSpline {
        return [None, None];
    }
    let before = (index > 0).then(|| keys.value(index - 1));
    let after = (index + 2 < keys.len()).then(|| keys.value(index + 2));
    [before, after]
}
