use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

use crate::math::slerp_shortest;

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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimationCurve<T>
where
    T: Serialize,
{
    /// Keyframes sorted by `f32::total_cmp` time order, non-empty.
    pub keyframes: Vec<Keyframe<T>>,
    pub interpolation: InterpolationMode,
}

impl<T: Serialize> AnimationCurve<T> {
    pub fn new(mut keyframes: Vec<Keyframe<T>>, interpolation: InterpolationMode) -> Self {
        // Keep curve construction total even for malformed imported data. NaN
        // times sort by IEEE total order instead of panicking during sampling.
        keyframes.sort_by(|a, b| a.time.total_cmp(&b.time));
        Self {
            keyframes,
            interpolation,
        }
    }

    /// Duration of the curve: last keyframe's time, or 0 if empty.
    pub fn duration(&self) -> f32 {
        self.keyframes.last().map_or(0.0, |kf| kf.time)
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
        let len = self.keyframes.len();
        if len <= 1 {
            return (0, 0.0);
        }

        let first = self.keyframes[0].time;
        let last = self.keyframes[len - 1].time;

        if !matches!(time.total_cmp(&first), std::cmp::Ordering::Greater) {
            return (0, 0.0);
        }
        if !matches!(time.total_cmp(&last), std::cmp::Ordering::Less) {
            return (len - 2, 1.0);
        }

        // Binary search: find the first keyframe with time > t.
        let upper = match self
            .keyframes
            .binary_search_by(|kf| kf.time.total_cmp(&time))
        {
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

        let seg_start = self.keyframes[lower].time;
        let seg_end = self.keyframes[upper].time;
        let seg_len = seg_end - seg_start;

        let alpha = if seg_len > 0.0 {
            (time - seg_start) / seg_len
        } else {
            0.0
        };

        (lower, alpha)
    }
}

// ---------------------------------------------------------------------------
// Sampling: f32
// ---------------------------------------------------------------------------

impl AnimationCurve<f32> {
    pub fn sample(&self, time: f32) -> f32 {
        if self.keyframes.is_empty() {
            return 0.0;
        }
        if self.keyframes.len() == 1 {
            return self.keyframes[0].value;
        }

        let (idx, alpha) = self.find_segment(time);
        let a = self.keyframes[idx].value;
        let b = self.keyframes[idx + 1].value;

        match self.interpolation {
            InterpolationMode::Step => a,
            InterpolationMode::Linear => a + (b - a) * alpha,
            InterpolationMode::CubicSpline => {
                // Catmull-Rom: derive tangents from neighboring keyframes.
                let p0 = if idx > 0 {
                    self.keyframes[idx - 1].value
                } else {
                    a
                };
                let p3 = if idx + 2 < self.keyframes.len() {
                    self.keyframes[idx + 2].value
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
        if self.keyframes.is_empty() {
            return Vec3::ZERO;
        }
        if self.keyframes.len() == 1 {
            return self.keyframes[0].value;
        }

        let (idx, alpha) = self.find_segment(time);
        let a = self.keyframes[idx].value;
        let b = self.keyframes[idx + 1].value;

        match self.interpolation {
            InterpolationMode::Step => a,
            InterpolationMode::Linear => a.lerp(b, alpha),
            InterpolationMode::CubicSpline => {
                let p0 = if idx > 0 {
                    self.keyframes[idx - 1].value
                } else {
                    a
                };
                let p3 = if idx + 2 < self.keyframes.len() {
                    self.keyframes[idx + 2].value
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
        if self.keyframes.is_empty() {
            return Quat::IDENTITY;
        }
        if self.keyframes.len() == 1 {
            return self.keyframes[0].value;
        }

        let (idx, alpha) = self.find_segment(time);
        let a = self.keyframes[idx].value;
        let b = self.keyframes[idx + 1].value;

        match self.interpolation {
            InterpolationMode::Step => a,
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
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    fn kf<T>(time: f32, value: T) -> Keyframe<T>
    where
        T: Serialize,
    {
        Keyframe { time, value }
    }

    #[test]
    fn test_find_segment_basic() {
        let curve = AnimationCurve::new(
            vec![kf(0.0, 0.0_f32), kf(1.0, 1.0), kf(2.0, 2.0)],
            InterpolationMode::Linear,
        );

        // At start
        let (idx, alpha) = curve.find_segment(0.0);
        assert_eq!(idx, 0);
        assert!((alpha - 0.0).abs() < 1e-6);

        // Mid first segment
        let (idx, alpha) = curve.find_segment(0.5);
        assert_eq!(idx, 0);
        assert!((alpha - 0.5).abs() < 1e-6);

        // At second keyframe
        let (idx, alpha) = curve.find_segment(1.0);
        assert_eq!(idx, 0);
        assert!((alpha - 1.0).abs() < 1e-6);

        // Mid second segment
        let (idx, alpha) = curve.find_segment(1.5);
        assert_eq!(idx, 1);
        assert!((alpha - 0.5).abs() < 1e-6);

        // At last keyframe
        let (idx, alpha) = curve.find_segment(2.0);
        assert_eq!(idx, 1);
        assert!((alpha - 1.0).abs() < 1e-6);
    }

    #[test]
    fn test_find_segment_clamp() {
        let curve = AnimationCurve::new(
            vec![kf(1.0, 0.0_f32), kf(2.0, 1.0), kf(3.0, 2.0)],
            InterpolationMode::Linear,
        );

        // Before first
        let (idx, alpha) = curve.find_segment(0.0);
        assert_eq!(idx, 0);
        assert!((alpha - 0.0).abs() < 1e-6);

        // After last
        let (idx, alpha) = curve.find_segment(99.0);
        assert_eq!(idx, 1);
        assert!((alpha - 1.0).abs() < 1e-6);
    }

    #[test]
    fn test_new_sorts_keyframes_by_total_time_order() {
        let curve = AnimationCurve::new(
            vec![kf(2.0, 2.0_f32), kf(0.0, 0.0), kf(1.0, 1.0)],
            InterpolationMode::Linear,
        );

        assert_eq!(curve.keyframes[0].time, 0.0);
        assert_eq!(curve.keyframes[1].time, 1.0);
        assert_eq!(curve.keyframes[2].time, 2.0);
        assert!((curve.sample(0.5) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn test_nan_time_does_not_panic_segment_lookup() {
        let curve = AnimationCurve::new(
            vec![kf(0.0, 0.0_f32), kf(1.0, 1.0), kf(f32::NAN, 10.0)],
            InterpolationMode::Linear,
        );

        let (idx, alpha) = curve.find_segment(f32::NAN);
        assert_eq!(idx, 1);
        assert_eq!(alpha, 1.0);
        assert!((curve.sample(0.5) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn test_negative_nan_time_uses_total_order_without_panic() {
        let negative_nan = f32::from_bits(0xffc0_0000);
        let curve = AnimationCurve::new(
            vec![kf(1.0, 1.0_f32), kf(negative_nan, -1.0), kf(0.0, 0.0)],
            InterpolationMode::Linear,
        );

        assert!(curve.keyframes[0].time.is_nan());
        assert!((curve.sample(0.5) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn test_sample_f32_linear() {
        let curve = AnimationCurve::new(
            vec![kf(0.0, 1.0_f32), kf(1.0, 2.0)],
            InterpolationMode::Linear,
        );

        let v = curve.sample(0.5);
        assert!((v - 1.5).abs() < 1e-6);
    }

    #[test]
    fn test_sample_f32_step() {
        let curve = AnimationCurve::new(
            vec![kf(0.0, 10.0_f32), kf(1.0, 20.0)],
            InterpolationMode::Step,
        );

        // Before second keyframe: holds previous value
        assert!((curve.sample(0.0) - 10.0).abs() < 1e-6);
        assert!((curve.sample(0.5) - 10.0).abs() < 1e-6);
        assert!((curve.sample(0.99) - 10.0).abs() < 1e-6);
        // At or past last keyframe: still the lower value (step holds)
        assert!((curve.sample(1.0) - 10.0).abs() < 1e-6);
    }

    #[test]
    fn test_sample_vec3_linear() {
        let curve = AnimationCurve::new(
            vec![
                kf(0.0, Vec3::new(0.0, 0.0, 0.0)),
                kf(1.0, Vec3::new(2.0, 4.0, 6.0)),
            ],
            InterpolationMode::Linear,
        );

        let v = curve.sample(0.5);
        assert!((v.x - 1.0).abs() < 1e-6);
        assert!((v.y - 2.0).abs() < 1e-6);
        assert!((v.z - 3.0).abs() < 1e-6);
    }

    #[test]
    fn test_sample_quat_shortest_path() {
        // Two quaternions where dot product < 0 (representing the same
        // rotation but through the long path).
        let a = Quat::IDENTITY;
        // Rotate 90 degrees around Y, then negate to force dot < 0.
        let b_positive = Quat::from_rotation_y(FRAC_PI_2);
        let b = -b_positive; // dot(a, b) < 0

        assert!(a.dot(b) < 0.0, "precondition: dot should be negative");

        let curve = AnimationCurve::new(vec![kf(0.0, a), kf(1.0, b)], InterpolationMode::Linear);

        let mid = curve.sample(0.5);
        // The shortest-path slerp at t=0.5 should give the same result as
        // slerping towards the positive equivalent.
        let expected = a.slerp(b_positive, 0.5);
        let dot = mid.dot(expected).abs();
        assert!(
            dot > 0.999,
            "mid-point should match shortest-path slerp, dot={dot}"
        );
    }

    #[test]
    fn test_single_keyframe() {
        let f32_curve = AnimationCurve::new(vec![kf(0.5, 42.0_f32)], InterpolationMode::Linear);
        assert!((f32_curve.sample(0.0) - 42.0).abs() < 1e-6);
        assert!((f32_curve.sample(1.0) - 42.0).abs() < 1e-6);

        let vec_curve = AnimationCurve::new(vec![kf(0.0, Vec3::ONE)], InterpolationMode::Linear);
        let v = vec_curve.sample(999.0);
        assert!((v - Vec3::ONE).length() < 1e-6);

        let quat_curve =
            AnimationCurve::new(vec![kf(0.0, Quat::IDENTITY)], InterpolationMode::Step);
        let q = quat_curve.sample(5.0);
        assert!(q.dot(Quat::IDENTITY).abs() > 0.999);
    }
}
