//! Multi-channel Spine-compatible 2D keyframe curves and stepped discrete tracks
//! evaluated through [`acacia_curve::engine::CubicSegment`], [`acacia_curve::find_segment_by`],
//! and [`acacia_curve::step_index_by`].

use acacia_curve::engine::CubicSegment;
use acacia_curve::{MAX_CURVE_KEYS, find_segment_by, step_index_by};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Outgoing interpolation shape from keyframe `k` (`t0`) to keyframe `k + 1` (`t1`)
/// across `N` scalar channels.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub enum CurveSegment2D<const N: usize> {
    #[default]
    Linear,
    Stepped,
    /// Per-channel 2D cubic Bezier handles `[cx1, cy1, cx2, cy2]` where
    /// `t0 <= cx1 <= t1` and `t0 <= cx2 <= t1`.
    Bezier([[f32; 4]; N]),
}

/// Single-channel outgoing segment alias used by scalar and FFD deform curves.
pub type ScalarCurveSegment2D = CurveSegment2D<1>;

impl ScalarCurveSegment2D {
    pub const fn bezier_1d(cx1: f32, cy1: f32, cx2: f32, cy2: f32) -> Self {
        Self::Bezier([[cx1, cy1, cx2, cy2]])
    }
}

impl<const N: usize> Serialize for CurveSegment2D<N> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        #[serde(rename_all = "snake_case")]
        enum Wire {
            Linear,
            Stepped,
            Bezier(Vec<[f32; 4]>),
        }
        let wire = match self {
            Self::Linear => Wire::Linear,
            Self::Stepped => Wire::Stepped,
            Self::Bezier(handles) => Wire::Bezier(handles.to_vec()),
        };
        wire.serialize(serializer)
    }
}

impl<'de, const N: usize> Deserialize<'de> for CurveSegment2D<N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(rename_all = "snake_case")]
        enum Wire {
            Linear,
            Stepped,
            Bezier(Vec<[f32; 4]>),
        }
        match Wire::deserialize(deserializer)? {
            Wire::Linear => Ok(Self::Linear),
            Wire::Stepped => Ok(Self::Stepped),
            Wire::Bezier(vec) => {
                let arr: [[f32; 4]; N] = vec
                    .try_into()
                    .map_err(|v: Vec<[f32; 4]>| serde::de::Error::invalid_length(v.len(), &"N Bezier channels"))?;
                Ok(Self::Bezier(arr))
            }
        }
    }
}

/// One multi-channel keyframe at non-negative timestamp `time` in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Keyframe2D<const N: usize> {
    pub time: f32,
    pub values: [f32; N],
    pub curve: CurveSegment2D<N>,
}

impl<const N: usize> Keyframe2D<N> {
    pub const fn linear(time: f32, values: [f32; N]) -> Self {
        Self {
            time,
            values,
            curve: CurveSegment2D::Linear,
        }
    }

    pub const fn stepped(time: f32, values: [f32; N]) -> Self {
        Self {
            time,
            values,
            curve: CurveSegment2D::Stepped,
        }
    }

    pub const fn bezier(time: f32, values: [f32; N], handles: [[f32; 4]; N]) -> Self {
        Self {
            time,
            values,
            curve: CurveSegment2D::Bezier(handles),
        }
    }
}

impl<const N: usize> Serialize for Keyframe2D<N> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        #[derive(Serialize)]
        struct Wire<'a, const M: usize> {
            time: f32,
            values: &'a [f32],
            curve: &'a CurveSegment2D<M>,
        }
        Wire {
            time: self.time,
            values: &self.values,
            curve: &self.curve,
        }
        .serialize(serializer)
    }
}

impl<'de, const N: usize> Deserialize<'de> for Keyframe2D<N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire<const M: usize> {
            time: f32,
            values: Vec<f32>,
            curve: CurveSegment2D<M>,
        }
        let wire = Wire::<N>::deserialize(deserializer)?;
        let values: [f32; N] = wire
            .values
            .try_into()
            .map_err(|v: Vec<f32>| serde::de::Error::invalid_length(v.len(), &"N channel values"))?;
        Ok(Self {
            time: wire.time,
            values,
            curve: wire.curve,
        })
    }
}

/// Evaluates one scalar 2D Bezier segment `(t0, v0) -> (t1, v1)` with handles
/// `[cx1, cy1, cx2, cy2]` through [`CubicSegment::parameter_at`] and `f64` [`CubicSegment::value`].
pub fn evaluate_bezier_2d(t0: f32, v0: f32, handles: [f32; 4], t1: f32, v1: f32, time: f32) -> f32 {
    let [cx1, cy1, cx2, cy2] = handles;
    let u = CubicSegment::new([t0, cx1, cx2, t1]).parameter_at(time);
    CubicSegment::new([f64::from(v0), f64::from(cy1), f64::from(cy2), f64::from(v1)]).value(f64::from(u)) as f32
}

/// Validates that `handles` `[cx1, cy1, cx2, cy2]` are finite and keep X handles
/// within `t0..=t1` so `x(u)` is monotonically non-decreasing over `u in 0..=1`.
pub fn validate_bezier_handles_2d(t0: f32, t1: f32, handles: [f32; 4]) -> Result<(), &'static str> {
    let [cx1, cy1, cx2, cy2] = handles;
    if !cx1.is_finite() || !cy1.is_finite() || !cx2.is_finite() || !cy2.is_finite() {
        return Err("Bezier handle coordinates must be finite");
    }
    if !(t0..=t1).contains(&cx1) || !(t0..=t1).contains(&cx2) {
        return Err("Bezier time handles cx1 and cx2 must lie within [t0, t1]");
    }
    Ok(())
}

/// Validated non-empty sequence of strictly ascending `N`-channel keyframes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Curve2D<const N: usize> {
    keys: Vec<Keyframe2D<N>>,
}

impl<const N: usize> Curve2D<N> {
    pub fn new(keys: Vec<Keyframe2D<N>>) -> Result<Self, &'static str> {
        let curve = Self { keys };
        curve.validate()?;
        Ok(curve)
    }

    pub fn keys(&self) -> &[Keyframe2D<N>] {
        &self.keys
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    pub fn first_time(&self) -> f32 {
        self.keys[0].time
    }

    pub fn last_time(&self) -> f32 {
        self.keys[self.keys.len() - 1].time
    }

    /// Validates key count, finite non-negative strictly ascending timestamps,
    /// finite channel values, and monotonic Bezier X handles, returning `last_time`.
    pub fn validate(&self) -> Result<f32, &'static str> {
        if self.keys.is_empty() {
            return Err("curve must hold at least one keyframe");
        }
        if self.keys.len() > MAX_CURVE_KEYS {
            return Err("curve exceeds MAX_CURVE_KEYS");
        }
        for key in &self.keys {
            if !key.time.is_finite() || key.time < 0.0 {
                return Err("keyframe timestamp must be finite and >= 0");
            }
            if key.values.iter().any(|v| !v.is_finite()) {
                return Err("keyframe channel values must be finite");
            }
        }
        for pair in self.keys.windows(2) {
            let (k0, k1) = (&pair[0], &pair[1]);
            if k0.time >= k1.time {
                return Err("keyframe timestamps must be strictly ascending");
            }
            if let CurveSegment2D::Bezier(handles) = &k0.curve {
                for &ch_handles in handles {
                    validate_bezier_handles_2d(k0.time, k1.time, ch_handles)?;
                }
            }
        }
        if let CurveSegment2D::Bezier(handles) = &self.keys[self.keys.len() - 1].curve
            && handles.iter().flatten().any(|v| !v.is_finite())
        {
            return Err("trailing keyframe Bezier handle coordinates must be finite");
        }
        Ok(self.last_time())
    }

    /// Evaluates at `time`, clamping outside `[first_time, last_time]`.
    pub fn sample(&self, time: f32) -> [f32; N] {
        let len = self.keys.len();
        if len == 1 || !time.is_finite() || time <= self.keys[0].time {
            return self.keys[0].values;
        }
        let last = &self.keys[len - 1];
        if time >= last.time {
            return last.values;
        }

        let (idx, alpha) = find_segment_by(
            len,
            |i| self.keys[i].time,
            |t| self.keys.binary_search_by(|k| k.time.total_cmp(&t)),
            time,
        );
        let k0 = &self.keys[idx];
        let k1 = &self.keys[idx + 1];
        match &k0.curve {
            CurveSegment2D::Stepped => k0.values,
            CurveSegment2D::Linear => core::array::from_fn(|c| k0.values[c] + (k1.values[c] - k0.values[c]) * alpha),
            CurveSegment2D::Bezier(handles) => core::array::from_fn(|c| {
                evaluate_bezier_2d(k0.time, k0.values[c], handles[c], k1.time, k1.values[c], time)
            }),
        }
    }

    /// Evaluates at `time` if `time >= first_time()`, or returns `None` prior to the first key.
    pub fn sample_if_active(&self, time: f32) -> Option<[f32; N]> {
        if !time.is_finite() || time < self.first_time() {
            None
        } else {
            Some(self.sample(time))
        }
    }
}

/// One discrete stepped keyframe `(time, value)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SteppedKey2D<T> {
    pub time: f32,
    pub value: T,
}

impl<T> SteppedKey2D<T> {
    pub const fn new(time: f32, value: T) -> Self {
        Self { time, value }
    }
}

/// Non-empty strictly ascending stepped discrete timeline evaluated via [`step_index_by`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SteppedCurve2D<T> {
    times: Vec<f32>,
    values: Vec<T>,
}

impl<T> SteppedCurve2D<T> {
    pub fn from_keys(keys: Vec<SteppedKey2D<T>>) -> Result<Self, &'static str> {
        let mut times = Vec::with_capacity(keys.len());
        let mut values = Vec::with_capacity(keys.len());
        for key in keys {
            times.push(key.time);
            values.push(key.value);
        }
        let curve = Self { times, values };
        curve.validate()?;
        Ok(curve)
    }

    pub fn times(&self) -> &[f32] {
        &self.times
    }

    pub fn values(&self) -> &[T] {
        &self.values
    }

    pub fn len(&self) -> usize {
        self.times.len()
    }

    pub fn is_empty(&self) -> bool {
        self.times.is_empty()
    }

    pub fn first_time(&self) -> f32 {
        self.times[0]
    }

    pub fn last_time(&self) -> f32 {
        self.times[self.times.len() - 1]
    }

    pub fn validate(&self) -> Result<f32, &'static str> {
        if self.times.is_empty() || self.times.len() != self.values.len() {
            return Err("stepped curve must hold at least one key with matching time/value lengths");
        }
        if self.times.len() > MAX_CURVE_KEYS {
            return Err("stepped curve exceeds MAX_CURVE_KEYS");
        }
        if self.times.iter().any(|t| !t.is_finite() || *t < 0.0) {
            return Err("stepped key timestamp must be finite and >= 0");
        }
        if self.times.windows(2).any(|pair| pair[0] >= pair[1]) {
            return Err("stepped key timestamps must be strictly ascending");
        }
        Ok(self.last_time())
    }

    pub fn sample_clamped(&self, time: f32) -> &T {
        let idx = step_index_by(&self.times, time);
        &self.values[idx]
    }

    pub fn sample_if_active(&self, time: f32) -> Option<&T> {
        if !time.is_finite() || time < self.first_time() {
            None
        } else {
            Some(self.sample_clamped(time))
        }
    }
}
