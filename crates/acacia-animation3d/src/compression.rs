use glam::{Quat, Vec3};

use crate::curve::{AnimationCurve, Keyframe};

// ---------------------------------------------------------------------------
// f16 quantization
// ---------------------------------------------------------------------------

/// Quantize f32 to f16.
pub fn quantize_f32_to_f16(value: f32) -> half::f16 {
    half::f16::from_f32(value)
}

/// Dequantize f16 to f32.
pub fn dequantize_f16_to_f32(value: half::f16) -> f32 {
    value.to_f32()
}

// ---------------------------------------------------------------------------
// Smallest-3 quaternion encoding
// ---------------------------------------------------------------------------

/// The range of each non-dropped component is [-1/sqrt(2), 1/sqrt(2)].
const INV_SQRT2: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// Maximum value of a 15-bit unsigned integer.
const MAX_15BIT: f32 = 32767.0;

/// Quantize a float in [-1/sqrt(2), 1/sqrt(2)] to a 15-bit unsigned integer.
fn quantize_component(v: f32) -> u16 {
    let clamped = v.clamp(-INV_SQRT2, INV_SQRT2);
    let normalized = (clamped + INV_SQRT2) / (2.0 * INV_SQRT2);
    (normalized * MAX_15BIT + 0.5) as u16
}

/// Dequantize a 15-bit unsigned integer back to [-1/sqrt(2), 1/sqrt(2)].
fn dequantize_component(v: u16) -> f32 {
    let normalized = v as f32 / MAX_15BIT;
    normalized * 2.0 * INV_SQRT2 - INV_SQRT2
}

/// A quaternion compressed using smallest-3 encoding into 48 bits.
///
/// Drop the largest absolute component, store a 2-bit index identifying which
/// was dropped, plus 3 remaining components quantized to 15 bits each in the
/// range `[-1/sqrt(2), 1/sqrt(2)]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompressedQuat {
    /// Packed layout (48 bits used within a u64):
    /// - bits [47:46] = dropped component index (0=x, 1=y, 2=z, 3=w)
    /// - bits [45:31] = component A (15-bit)
    /// - bits [30:16] = component B (15-bit)
    /// - bits [15:1]  = component C (15-bit)
    /// - bit  [0]     = sign of dropped component (0=positive, 1=negative)
    pub data: u64,
}

impl CompressedQuat {
    /// Encode a normalized quaternion using smallest-3 encoding.
    ///
    /// Sign-aligns so the dropped component is positive (stores 1-bit sign for
    /// robustness).
    pub fn encode(q: Quat) -> Self {
        let components = [q.x, q.y, q.z, q.w];

        // Find the component with the largest absolute value.
        let mut max_idx = 0usize;
        let mut max_abs = components[0].abs();
        for (i, &c) in components.iter().enumerate().skip(1) {
            let a = c.abs();
            if a > max_abs {
                max_abs = a;
                max_idx = i;
            }
        }

        // If the largest component is negative, negate the entire quaternion
        // (equivalent rotation). This makes the dropped component positive.
        let sign_negative = components[max_idx] < 0.0;
        let q = if sign_negative { -q } else { q };
        let components = [q.x, q.y, q.z, q.w];

        // Collect the 3 remaining components (in order, skipping max_idx).
        let mut remaining = [0.0f32; 3];
        let mut ri = 0;
        for (i, &c) in components.iter().enumerate() {
            if i != max_idx {
                remaining[ri] = c;
                ri += 1;
            }
        }

        let a = quantize_component(remaining[0]) as u64;
        let b = quantize_component(remaining[1]) as u64;
        let c = quantize_component(remaining[2]) as u64;

        // The dropped component should be positive after negation, but store
        // sign bit for robustness.
        let sign_bit = if components[max_idx] < 0.0 {
            1u64
        } else {
            0u64
        };

        let data = ((max_idx as u64) << 46) | (a << 31) | (b << 16) | (c << 1) | sign_bit;

        CompressedQuat { data }
    }

    /// Decode back to a normalized quaternion.
    pub fn decode(&self) -> Quat {
        let idx = ((self.data >> 46) & 0x3) as usize;
        let a_raw = ((self.data >> 31) & 0x7FFF) as u16;
        let b_raw = ((self.data >> 16) & 0x7FFF) as u16;
        let c_raw = ((self.data >> 1) & 0x7FFF) as u16;
        let sign_bit = (self.data & 1) as u32;

        let a = dequantize_component(a_raw);
        let b = dequantize_component(b_raw);
        let c = dequantize_component(c_raw);

        // Reconstruct the dropped component.
        let sum_sq = a * a + b * b + c * c;
        let dropped = (1.0 - sum_sq).max(0.0).sqrt();
        let dropped = if sign_bit != 0 { -dropped } else { dropped };

        // Assemble quaternion: insert dropped component at idx.
        let mut components = [0.0f32; 4];
        let mut ri = 0;
        let remaining = [a, b, c];
        for (i, slot) in components.iter_mut().enumerate() {
            if i == idx {
                *slot = dropped;
            } else {
                *slot = remaining[ri];
                ri += 1;
            }
        }

        Quat::from_xyzw(components[0], components[1], components[2], components[3]).normalize()
    }
}

// ---------------------------------------------------------------------------
// Keyframe reduction
// ---------------------------------------------------------------------------

/// Remove redundant keyframes that can be reconstructed within `error_threshold`
/// by linear interpolation of remaining keyframes.
///
/// Uses iterative point-removal: removes keyframes whose removal causes
/// less than `error_threshold` deviation.
pub fn reduce_keyframes_f32(
    curve: &AnimationCurve<f32>,
    error_threshold: f32,
) -> AnimationCurve<f32> {
    let reduced = reduce_keyframes_generic(
        &curve.keyframes,
        error_threshold,
        |a, b, t| a + (b - a) * t,
        |a, b| (*a - *b).abs(),
    );
    AnimationCurve::new(reduced, curve.interpolation)
}

/// Remove redundant keyframes from a Vec3 curve.
pub fn reduce_keyframes_vec3(
    curve: &AnimationCurve<Vec3>,
    error_threshold: f32,
) -> AnimationCurve<Vec3> {
    let reduced = reduce_keyframes_generic(
        &curve.keyframes,
        error_threshold,
        |a, b, t| a.lerp(*b, t),
        |a, b| (*a - *b).length(),
    );
    AnimationCurve::new(reduced, curve.interpolation)
}

/// Generic iterative keyframe reduction.
///
/// Repeatedly removes the interior keyframe whose removal introduces the
/// smallest error, as long as that error is below `error_threshold`.
fn reduce_keyframes_generic<T: Clone + serde::Serialize>(
    keyframes: &[Keyframe<T>],
    error_threshold: f32,
    lerp: impl Fn(&T, &T, f32) -> T,
    distance: impl Fn(&T, &T) -> f32,
) -> Vec<Keyframe<T>> {
    if keyframes.len() <= 2 {
        return keyframes.to_vec();
    }

    let mut kfs: Vec<Keyframe<T>> = keyframes.to_vec();

    loop {
        if kfs.len() <= 2 {
            break;
        }

        // Find the interior keyframe whose removal causes the smallest error.
        let mut min_error = f32::MAX;
        let mut min_idx = 0usize;

        for i in 1..kfs.len() - 1 {
            let prev = &kfs[i - 1];
            let next = &kfs[i + 1];
            let curr = &kfs[i];

            let seg_len = next.time - prev.time;
            let alpha = if seg_len > 0.0 {
                (curr.time - prev.time) / seg_len
            } else {
                0.0
            };

            let interpolated = lerp(&prev.value, &next.value, alpha);
            let error = distance(&curr.value, &interpolated);

            if error < min_error {
                min_error = error;
                min_idx = i;
            }
        }

        if min_error < error_threshold {
            kfs.remove(min_idx);
        } else {
            break;
        }
    }

    kfs
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve::InterpolationMode;

    fn kf<T: serde::Serialize>(time: f32, value: T) -> Keyframe<T> {
        Keyframe { time, value }
    }

    #[test]
    fn test_f16_roundtrip() {
        let values = [0.0f32, 1.0, -1.0, 0.5, -0.5, 100.0, -100.0, 0.001];
        for &v in &values {
            let encoded = quantize_f32_to_f16(v);
            let decoded = dequantize_f16_to_f32(encoded);
            let tolerance = if v.abs() > 10.0 {
                v.abs() * 0.002 // relative tolerance for large values
            } else {
                0.001
            };
            assert!(
                (decoded - v).abs() < tolerance,
                "f16 roundtrip failed for {v}: got {decoded}"
            );
        }
    }

    #[test]
    fn test_smallest_three_identity() {
        let q = Quat::IDENTITY; // (0, 0, 0, 1)
        let compressed = CompressedQuat::encode(q);
        let decoded = compressed.decode();

        let dot = q.dot(decoded).abs();
        assert!(
            dot > 0.9999,
            "identity roundtrip failed: dot = {dot}, decoded = {decoded:?}"
        );
    }

    #[test]
    fn test_smallest_three_roundtrip() {
        let test_quats = [
            Quat::IDENTITY,
            Quat::from_rotation_x(1.0),
            Quat::from_rotation_y(0.5),
            Quat::from_rotation_z(2.0),
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_4),
            Quat::from_axis_angle(Vec3::new(1.0, 1.0, 1.0).normalize(), 1.2),
            Quat::from_axis_angle(Vec3::new(0.3, 0.7, 0.1).normalize(), 2.5),
        ];

        for &q in &test_quats {
            let compressed = CompressedQuat::encode(q);
            let decoded = compressed.decode();
            let dot = q.dot(decoded).abs();
            assert!(
                dot > 0.9999,
                "roundtrip failed for {q:?}: dot = {dot}, decoded = {decoded:?}"
            );
        }
    }

    #[test]
    fn test_smallest_three_negative_quat() {
        // -Q and Q represent the same rotation.
        let q = Quat::from_rotation_y(1.0);
        let neg_q = -q;

        let c1 = CompressedQuat::encode(q);
        let c2 = CompressedQuat::encode(neg_q);

        let d1 = c1.decode();
        let d2 = c2.decode();

        // Both should decode to equivalent rotations.
        let dot = d1.dot(d2).abs();
        assert!(
            dot > 0.9999,
            "negative quat equivalence failed: dot = {dot}"
        );
    }

    #[test]
    fn test_keyframe_reduction_constant() {
        let curve = AnimationCurve::new(
            vec![
                kf(0.0, 5.0f32),
                kf(0.5, 5.0),
                kf(1.0, 5.0),
                kf(1.5, 5.0),
                kf(2.0, 5.0),
            ],
            InterpolationMode::Linear,
        );

        let reduced = reduce_keyframes_f32(&curve, 0.001);
        assert_eq!(
            reduced.keyframes.len(),
            2,
            "constant curve should reduce to 2 keyframes, got {}",
            reduced.keyframes.len()
        );
    }

    #[test]
    fn test_keyframe_reduction_preserves_endpoints() {
        let curve = AnimationCurve::new(
            vec![
                kf(0.0, 0.0f32),
                kf(0.5, 0.3),
                kf(1.0, 0.5),
                kf(1.5, 0.8),
                kf(2.0, 1.0),
            ],
            InterpolationMode::Linear,
        );

        let reduced = reduce_keyframes_f32(&curve, 0.001);
        assert!(
            (reduced.keyframes.first().unwrap().time - 0.0).abs() < 1e-6,
            "first keyframe should be preserved"
        );
        assert!(
            (reduced.keyframes.last().unwrap().time - 2.0).abs() < 1e-6,
            "last keyframe should be preserved"
        );
    }

    #[test]
    fn test_keyframe_reduction_linear() {
        // Perfectly linear: y = 2*t
        let curve = AnimationCurve::new(
            vec![
                kf(0.0, 0.0f32),
                kf(0.25, 0.5),
                kf(0.5, 1.0),
                kf(0.75, 1.5),
                kf(1.0, 2.0),
            ],
            InterpolationMode::Linear,
        );

        let reduced = reduce_keyframes_f32(&curve, 0.001);
        assert_eq!(
            reduced.keyframes.len(),
            2,
            "perfectly linear curve should reduce to 2 keyframes, got {}",
            reduced.keyframes.len()
        );
        assert!((reduced.keyframes[0].value - 0.0).abs() < 1e-6);
        assert!((reduced.keyframes[1].value - 2.0).abs() < 1e-6);
    }
}
