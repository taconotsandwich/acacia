//! Sampling keys: the segment a time falls in, its interpolation and ease, and how the curve
//! continues outside its keys.

use super::{CurveExtrapolation, CurveInterpolation, CurveKey, CurveValue, find_segment_by};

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

    /// The key at `index`, with its tangents and ease.
    fn key(&self, index: usize) -> Result<CurveKey<T>, Self::Error>;

    /// A binary search of the key times for `time` under IEEE total order.
    fn search_time(&self, time: f32) -> Result<usize, usize>;

    /// How many keys sit at or before `time` under IEEE total order.
    fn count_at_or_before(&self, time: f32) -> usize;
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
pub fn sample_keys<T: CurveValue, K: CurveKeySource<T> + ?Sized>(
    keys: &K,
    interpolation: CurveInterpolation,
    pre: CurveExtrapolation,
    post: CurveExtrapolation,
    time: f32,
) -> Result<T, K::Error> {
    match keys.len() {
        0 => return Ok(T::zero()),
        1 => return Ok(keys.value(0)),
        _ => {}
    }
    let (first, last) = (keys.time(0), keys.time(keys.len() - 1));
    match place(first, last, pre, post, time) {
        Placement::Held { time } => sample_inside(keys, interpolation, time),
        Placement::Keys { time, cycles, .. } => {
            let value = sample_inside(keys, interpolation, time)?;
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
            let value = sample_inside(keys, interpolation, end_time)?;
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

fn place(first: f32, last: f32, pre: CurveExtrapolation, post: CurveExtrapolation, time: f32) -> Placement {
    let (extrapolation, end) = if time < first {
        (pre, End::First)
    } else if time > last {
        (post, End::Last)
    } else {
        return Placement::Keys {
            time,
            cycles: 0.0,
            backwards: false,
        };
    };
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

/// Sample the keys at `time`, clamped into the keyed range.
fn sample_inside<T: CurveValue, K: CurveKeySource<T> + ?Sized>(
    keys: &K,
    interpolation: CurveInterpolation,
    time: f32,
) -> Result<T, K::Error> {
    if interpolation == CurveInterpolation::Step {
        return Ok(keys.value(keys.count_at_or_before(time).saturating_sub(1)));
    }
    let (index, alpha) = find_segment_by(keys.len(), |i| keys.time(i), |t| keys.search_time(t), time);
    let k0 = keys.key(index)?;
    let k1 = keys.key(index + 1)?;
    let [p0, p3] = neighbours(keys, interpolation, index);
    let alpha = match k0.ease {
        Some(ease) => ease.evaluate(alpha),
        None => alpha,
    };
    Ok(match interpolation {
        CurveInterpolation::Step => k0.value,
        CurveInterpolation::Linear => T::lerp_value(&k0.value, &k1.value, alpha),
        CurveInterpolation::CubicSpline => T::catmull_rom(
            p0.as_ref().unwrap_or(&k0.value),
            &k0.value,
            &k1.value,
            p3.as_ref().unwrap_or(&k1.value),
            alpha,
        ),
        CurveInterpolation::CubicHermite => T::cubic_hermite(&k0, &k1, alpha),
    })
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
