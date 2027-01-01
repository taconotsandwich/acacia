//! Scalar helpers for game code, the twin of C# `AcaciaMath`. Every angle is in
//! radians.

use core::f32::consts::{PI, TAU};

/// The smallest difference [`approximately`] tells apart near zero: eight
/// times the smallest subnormal `f32`, as C# `float.Epsilon * 8`.
const APPROXIMATELY_FLOOR: f32 = f32::from_bits(8);

/// Interpolates from `a` to `b`, with `t` clamped to `[0, 1]`.
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

/// Interpolates from `a` to `b`, and past either for a `t` outside `[0, 1]`.
pub fn lerp_unclamped(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// How far `value` lies from `a` towards `b`, clamped to `[0, 1]`; `0` when
/// `a` and `b` are equal.
pub fn inverse_lerp(a: f32, b: f32, value: f32) -> f32 {
    let range = b - a;
    if range == 0.0 {
        return 0.0;
    }
    ((value - a) / range).clamp(0.0, 1.0)
}

/// Maps `value` from `[in_min, in_max]` to `[out_min, out_max]`, clamped to
/// the output range.
pub fn remap(in_min: f32, in_max: f32, out_min: f32, out_max: f32, value: f32) -> f32 {
    lerp(out_min, out_max, inverse_lerp(in_min, in_max, value))
}

/// Interpolates from `from` to `to`, easing in and out: `t` is clamped to
/// `[0, 1]` and shaped by `3t^2 - 2t^3`.
pub fn smooth_step(from: f32, to: f32, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    from + (to - from) * (t * t * (3.0 - 2.0 * t))
}

/// Moves `current` toward `target` like a critically damped spring that
/// reaches it in about `smooth_time` seconds, at most `max_speed` units per
/// second. `velocity` carries the spring's speed from one call to the next.
pub fn smooth_damp(
    current: f32,
    target: f32,
    velocity: &mut f32,
    smooth_time: f32,
    max_speed: f32,
    delta_time: f32,
) -> f32 {
    let smooth_time = smooth_time.max(0.0001);
    let omega = 2.0 / smooth_time;
    let x = omega * delta_time;
    let exp = 1.0 / (1.0 + x + 0.48 * x * x + 0.235 * x * x * x);
    let max_change = max_speed * smooth_time;
    let change = (current - target).min(max_change).max(-max_change);
    let temp = (*velocity + omega * change) * delta_time;
    *velocity = (*velocity - omega * temp) * exp;
    let result = (current - change) + (change + temp) * exp;
    if (target - current > 0.0) == (result > target) {
        *velocity = 0.0;
        return target;
    }
    result
}

/// Moves `current` toward `target` by at most `max_delta`, without passing it.
pub fn move_towards(current: f32, target: f32, max_delta: f32) -> f32 {
    if (target - current).abs() <= max_delta {
        target
    } else {
        current + max_delta.copysign(target - current)
    }
}

/// Moves the angle `current` toward `target` by at most `max_delta`, the short
/// way round.
pub fn move_towards_angle(current: f32, target: f32, max_delta: f32) -> f32 {
    move_towards(current, current + delta_angle(current, target), max_delta)
}

/// The shortest signed turn from `current` to `target`, within `(-PI, PI]`.
pub fn delta_angle(current: f32, target: f32) -> f32 {
    let delta = repeat(target - current, TAU);
    if delta > PI { delta - TAU } else { delta }
}

/// Interpolates from the angle `a` to `b` the short way round, with `t`
/// clamped to `[0, 1]`.
pub fn lerp_angle(a: f32, b: f32, t: f32) -> f32 {
    a + delta_angle(a, b) * t.clamp(0.0, 1.0)
}

/// A triangle wave over `t` that climbs from `0` to `length` and back.
pub fn ping_pong(t: f32, length: f32) -> f32 {
    let t = repeat(t, length * 2.0);
    length - (t - length).abs()
}

/// Whether `a` and `b` differ by less than a millionth of the larger
/// magnitude.
pub fn approximately(a: f32, b: f32) -> bool {
    (b - a).abs() < (1e-6 * a.abs().max(b.abs())).max(APPROXIMATELY_FLOOR)
}

/// `t` wrapped into `[0, length)`.
pub fn repeat(t: f32, length: f32) -> f32 {
    t - libm::floorf(t / length) * length
}

#[cfg(test)]
#[path = "tests/acacia_math/mod.rs"]
mod tests;
