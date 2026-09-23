use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::math::slerp_shortest;

mod quantization;
mod storage;
mod value;
pub use quantization::CurveCompressionError;
use storage::CurveKeys;
pub use value::CurveValue;

// ---------------------------------------------------------------------------
// Catmull-Rom helpers
// ---------------------------------------------------------------------------

/// Catmull-Rom spline interpolation for f32 values.
/// `p0`, `p1`, `p2`, `p3` are four consecutive control points; `t` is in [0,1]
/// interpolating between `p1` and `p2`.
fn catmull_rom_f32(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

/// Catmull-Rom spline interpolation for Vec3 values.
fn catmull_rom_vec3(p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, t: f32) -> Vec3 {
    let t2 = t * t;
    let t3 = t2 * t;
    ((p1 * 2.0)
        + (-p0 + p2) * t
        + (p0 * 2.0 - p1 * 5.0 + p2 * 4.0 - p3) * t2
        + (-p0 + p1 * 3.0 - p2 * 3.0 + p3) * t3)
        * 0.5
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Keyframe<T>
where
    T: Serialize,
{
    pub time: f32,
    pub value: T,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InterpolationMode {
    Step,
    Linear,
    CubicSpline,
}

#[derive(Debug, Clone)]
pub struct AnimationCurve<T>
where
    T: Serialize,
{
    keys: CurveKeys<T>,
    pub interpolation: InterpolationMode,
}

impl<T: Serialize> AnimationCurve<T> {
    pub fn new(mut keyframes: Vec<Keyframe<T>>, interpolation: InterpolationMode) -> Self {
        // Keep curve construction total even for malformed imported data. NaN
        // times sort by IEEE total order instead of panicking during sampling.
        keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
        Self {
            keys: CurveKeys::Lossless(keyframes),
            interpolation,
        }
    }

    /// Duration of the curve: last keyframe's time, or 0 if empty.
    pub fn duration(&self) -> f32 {
        if self.is_empty() {
            0.0
        } else {
            self.keys.time(self.len() - 1)
        }
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn is_compressed(&self) -> bool {
        matches!(self.keys, CurveKeys::Quantized(_))
    }

    /// Binary search for the segment containing `time`.
    ///
    /// Returns `(index_of_lower_keyframe, alpha)` where alpha is the
    /// interpolation factor within the segment `[lower, upper]`.
    ///
    /// Clamps time to `[first, last]`. If time is at or past the last
    /// keyframe, returns `(len - 2, 1.0)`. If before the first, returns
    /// `(0, 0.0)`.
    pub fn find_segment(&self, time: f32) -> (usize, f32) {
        let len = self.len();
        if len <= 1 {
            return (0, 0.0);
        }

        let first = self.keys.time(0);
        let last = self.keys.time(len - 1);

        if !matches!(time.total_cmp(&first), std::cmp::Ordering::Greater) {
            return (0, 0.0);
        }
        if !matches!(time.total_cmp(&last), std::cmp::Ordering::Less) {
            return (len - 2, 1.0);
        }

        // Binary search: find the first keyframe with time > t.
        let upper = match self.keys.search(time) {
            Ok(i) => i,
            Err(i) => i,
        };

        // upper is the index of the first keyframe whose time >= time (from Err)
        // or exactly == time (from Ok). We want the segment [upper-1, upper].
        let lower = if upper == 0 {
            0
        } else if upper >= len {
            len - 2
        } else {
            upper - 1
        };
        let upper = lower + 1;

        let seg_start = self.keys.time(lower);
        let seg_end = self.keys.time(upper);
        let seg_len = seg_end - seg_start;

        let alpha = if seg_len > 0.0 {
            (time - seg_start) / seg_len
        } else {
            0.0
        };

        (lower, alpha)
    }

    /// Index of the key a stepped curve holds at `time`: the last key at or
    /// before it under total order (glTF STEP), else the first key.
    fn step_index(&self, time: f32) -> usize {
        self.keys.count_at_or_before(time).saturating_sub(1)
    }
}

impl<T: CurveValue> AnimationCurve<T> {
    /// Preserve interpolation neighbors and exact quantized codes at a segment
    /// boundary. This is import-time slicing, not a second sampling path.
    #[cfg(all(feature = "runtime", any(feature = "authoring", test)))]
    pub(crate) fn window(&self, start: f32, end: f32) -> Result<Self, String> {
        self.keys.validate()?;
        if !start.is_finite() || !end.is_finite() || start < 0.0 || end < start {
            return Err("invalid curve window".into());
        }
        if self.len() <= 1 {
            return Ok(self.clone());
        }
        let first = self.find_segment(start).0.saturating_sub(1);
        let last = (self.find_segment(end).0 + 3).min(self.len());
        Ok(Self {
            keys: self.keys.window(first..last),
            interpolation: self.interpolation,
        })
    }

    /// Decode one key without materializing the curve. An out-of-range request
    /// returns None for both storage forms.
    pub fn key(&self, index: usize) -> Option<Keyframe<T>> {
        (index < self.len()).then(|| Keyframe {
            time: self.keys.time(index),
            value: self.keys.value(index),
        })
    }

    pub fn keyframes(&self) -> impl ExactSizeIterator<Item = Keyframe<T>> + '_ {
        (0..self.len()).map(|index| self.key(index).expect("index is in curve range"))
    }

    fn key_value(&self, index: usize) -> T {
        self.keys.value(index)
    }
}

const CURVE_MAGIC: u32 = 0x4355_5256;
const CURVE_FORMAT: u16 = 1;

#[derive(Serialize, Deserialize)]
struct CurvePayload<T: Serialize> {
    magic: u32,
    version: u16,
    keys: CurveKeys<T>,
    interpolation: InterpolationMode,
}

impl<T: Serialize> Serialize for AnimationCurve<T> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut fields = serializer.serialize_struct("AnimationCurve", 4)?;
        fields.serialize_field("magic", &CURVE_MAGIC)?;
        fields.serialize_field("version", &CURVE_FORMAT)?;
        fields.serialize_field("keys", &self.keys)?;
        fields.serialize_field("interpolation", &self.interpolation)?;
        fields.end()
    }
}

impl<'de, T: CurveValue + Deserialize<'de>> Deserialize<'de> for AnimationCurve<T> {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let payload = CurvePayload::<T>::deserialize(deserializer)?;
        if payload.magic != CURVE_MAGIC || payload.version != CURVE_FORMAT {
            return Err(serde::de::Error::custom(
                "unsupported animation curve header",
            ));
        }
        payload.keys.validate().map_err(serde::de::Error::custom)?;
        Ok(Self {
            keys: payload.keys,
            interpolation: payload.interpolation,
        })
    }
}

// ---------------------------------------------------------------------------
// Sampling: f32
// ---------------------------------------------------------------------------

impl AnimationCurve<f32> {
    pub fn sample(&self, time: f32) -> f32 {
        if self.is_empty() {
            return 0.0;
        }
        if self.len() == 1 {
            return self.key_value(0);
        }

        let (idx, alpha) = self.find_segment(time);
        let a = self.key_value(idx);
        let b = self.key_value(idx + 1);

        match self.interpolation {
            InterpolationMode::Step => self.key_value(self.step_index(time)),
            InterpolationMode::Linear => a + (b - a) * alpha,
            InterpolationMode::CubicSpline => {
                // Catmull-Rom: derive tangents from neighboring keyframes.
                let p0 = if idx > 0 { self.key_value(idx - 1) } else { a };
                let p3 = if idx + 2 < self.len() {
                    self.key_value(idx + 2)
                } else {
                    b
                };
                catmull_rom_f32(p0, a, b, p3, alpha)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Sampling: Vec3
// ---------------------------------------------------------------------------

impl AnimationCurve<Vec3> {
    pub fn sample(&self, time: f32) -> Vec3 {
        if self.is_empty() {
            return Vec3::ZERO;
        }
        if self.len() == 1 {
            return self.key_value(0);
        }

        let (idx, alpha) = self.find_segment(time);
        let a = self.key_value(idx);
        let b = self.key_value(idx + 1);

        match self.interpolation {
            InterpolationMode::Step => self.key_value(self.step_index(time)),
            InterpolationMode::Linear => a.lerp(b, alpha),
            InterpolationMode::CubicSpline => {
                let p0 = if idx > 0 { self.key_value(idx - 1) } else { a };
                let p3 = if idx + 2 < self.len() {
                    self.key_value(idx + 2)
                } else {
                    b
                };
                catmull_rom_vec3(p0, a, b, p3, alpha)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Sampling: Quat
// ---------------------------------------------------------------------------

impl AnimationCurve<Quat> {
    pub fn sample(&self, time: f32) -> Quat {
        if self.is_empty() {
            return Quat::IDENTITY;
        }
        if self.len() == 1 {
            return self.key_value(0);
        }

        let (idx, alpha) = self.find_segment(time);
        let a = self.key_value(idx);
        let b = self.key_value(idx + 1);

        match self.interpolation {
            InterpolationMode::Step => self.key_value(self.step_index(time)),
            InterpolationMode::Linear => slerp_shortest(a, b, alpha),
            InterpolationMode::CubicSpline => {
                // For quaternions, Catmull-Rom on the tangent space would
                // require a SQUAD implementation. Fall back to slerp which
                // produces C1-smooth results for most animation data.
                slerp_shortest(a, b, alpha)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/curve/mod.rs"]
mod tests;
