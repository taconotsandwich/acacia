//! How fast each ease rises: the derivative of [`Ease::evaluate`] with respect to progress.

use core::f32::consts::{LN_2, PI};

use libm::{asin, cos, cosf, expf, pow, powf, sin, sinf, sqrtf};

use super::{
    BACK_C1, BACK_C2, BACK_C3, BOUNCE_D1, BOUNCE_N1, ELASTIC_C4, ELASTIC_C5, Ease, EaseDirection, spring_wave,
};
use crate::segment::CubicSegment;

impl Ease {
    /// The slope of the ease at normalized progress `t`, clamped to `[0, 1]`: how much its
    /// output rises per unit of progress. At a joint between pieces the slope is the one of
    /// the piece `t` falls in, a staircase is flat between its jumps, and the slope is
    /// infinite where the ease rises vertically.
    pub(crate) fn slope(self, t: f32) -> f32 {
        if !t.is_finite() {
            return 0.0;
        }
        self.slope_unit(t.clamp(0.0, 1.0))
    }

    fn slope_unit(self, t: f32) -> f32 {
        match self {
            Self::Linear => 1.0,
            Self::InSine => PI / 2.0 * sinf(t * PI / 2.0),
            Self::OutSine => PI / 2.0 * cosf(t * PI / 2.0),
            Self::InOutSine => PI / 2.0 * sinf(PI * t),
            Self::InQuad => power_slope(EaseDirection::In, 2.0, t),
            Self::OutQuad => power_slope(EaseDirection::Out, 2.0, t),
            Self::InOutQuad => power_slope(EaseDirection::InOut, 2.0, t),
            Self::InCubic => power_slope(EaseDirection::In, 3.0, t),
            Self::OutCubic => power_slope(EaseDirection::Out, 3.0, t),
            Self::InOutCubic => power_slope(EaseDirection::InOut, 3.0, t),
            Self::InQuart => power_slope(EaseDirection::In, 4.0, t),
            Self::OutQuart => power_slope(EaseDirection::Out, 4.0, t),
            Self::InOutQuart => power_slope(EaseDirection::InOut, 4.0, t),
            Self::InQuint => power_slope(EaseDirection::In, 5.0, t),
            Self::OutQuint => power_slope(EaseDirection::Out, 5.0, t),
            Self::InOutQuint => power_slope(EaseDirection::InOut, 5.0, t),
            Self::InExpo => 10.0 * LN_2 * powf(2.0, 10.0 * t - 10.0),
            Self::OutExpo => 10.0 * LN_2 * powf(2.0, -10.0 * t),
            Self::InOutExpo if t < 0.5 => 10.0 * LN_2 * powf(2.0, 20.0 * t - 10.0),
            Self::InOutExpo => 10.0 * LN_2 * powf(2.0, -20.0 * t + 10.0),
            Self::InCirc => circle_slope(t),
            Self::OutCirc => circle_slope(1.0 - t),
            Self::InOutCirc if t < 0.5 => circle_slope(2.0 * t),
            Self::InOutCirc => circle_slope(2.0 - 2.0 * t),
            Self::InBack => 3.0 * BACK_C3 * t * t - 2.0 * BACK_C1 * t,
            Self::OutBack => {
                let u = t - 1.0;
                3.0 * BACK_C3 * u * u + 2.0 * BACK_C1 * u
            }
            Self::InOutBack if t < 0.5 => {
                let x = 2.0 * t;
                3.0 * (BACK_C2 + 1.0) * x * x - 2.0 * BACK_C2 * x
            }
            Self::InOutBack => {
                let x = 2.0 * t - 2.0;
                3.0 * (BACK_C2 + 1.0) * x * x + 2.0 * BACK_C2 * x
            }
            Self::InElastic => -wave_slope(
                10.0 * t - 10.0,
                10.0,
                10.0 * ELASTIC_C4,
                (10.0 * t - 10.75) * ELASTIC_C4,
            ),
            Self::OutElastic => wave_slope(-10.0 * t, -10.0, 10.0 * ELASTIC_C4, (10.0 * t - 0.75) * ELASTIC_C4),
            Self::InOutElastic if t < 0.5 => {
                -wave_slope(
                    20.0 * t - 10.0,
                    20.0,
                    20.0 * ELASTIC_C5,
                    (20.0 * t - 11.125) * ELASTIC_C5,
                ) / 2.0
            }
            Self::InOutElastic => {
                wave_slope(
                    -20.0 * t + 10.0,
                    -20.0,
                    20.0 * ELASTIC_C5,
                    (20.0 * t - 11.125) * ELASTIC_C5,
                ) / 2.0
            }
            Self::InBounce => bounce_slope(1.0 - t),
            Self::OutBounce => bounce_slope(t),
            Self::InOutBounce if t < 0.5 => bounce_slope(1.0 - 2.0 * t),
            Self::InOutBounce => bounce_slope(2.0 * t - 1.0),
            Self::Spring => spring_slope(t),
            Self::Back { direction, overshoot } => back_slope(direction, overshoot, t),
            Self::Elastic {
                direction,
                amplitude,
                period,
            } => elastic_slope(direction, amplitude, period, t),
            Self::CubicBezier { x1, y1, x2, y2 } => cubic_bezier_slope(x1, y1, x2, y2, t),
            Self::Steps { .. } => 0.0,
        }
    }
}

/// The slope of the `In`, `Out` or `InOut` ease built from `t^power`.
fn power_slope(direction: EaseDirection, power: f32, t: f32) -> f32 {
    let rise = |x: f32| power * powf(x, power - 1.0);
    match direction {
        EaseDirection::In => rise(t),
        EaseDirection::Out => rise(1.0 - t),
        EaseDirection::InOut if t < 0.5 => powf(2.0, power - 1.0) * rise(t),
        EaseDirection::InOut => rise(2.0 - 2.0 * t),
    }
}

/// The slope of the quarter circle `1 - sqrt(1 - x * x)` at `x`, infinite at `x = 1`.
fn circle_slope(x: f32) -> f32 {
    x / sqrtf((1.0 - x * x).max(0.0))
}

/// The slope of `2^exponent * sin(angle)`, where the exponent and the angle rise at the
/// given rates.
fn wave_slope(exponent: f32, exponent_rate: f32, angle_rate: f32, angle: f32) -> f32 {
    powf(2.0, exponent) * (exponent_rate * LN_2 * sinf(angle) + angle_rate * cosf(angle))
}

/// The slope of the out-bounce at `t`: each bounce is a parabola around its own peak.
fn bounce_slope(t: f32) -> f32 {
    let peak = if t < 1.0 / BOUNCE_D1 {
        0.0
    } else if t < 2.0 / BOUNCE_D1 {
        1.5 / BOUNCE_D1
    } else if t < 2.5 / BOUNCE_D1 {
        2.25 / BOUNCE_D1
    } else {
        2.625 / BOUNCE_D1
    };
    2.0 * BOUNCE_N1 * (t - peak)
}

fn spring_slope(t: f32) -> f32 {
    let w = PI * 4.5;
    let wave_slope = (w * sinf(t * w) + 6.0 * cosf(t * w)) * expf(-t * 6.0);
    wave_slope / (spring_wave(1.0) - spring_wave(0.0))
}

fn back_slope(direction: EaseDirection, overshoot: f32, time: f32) -> f32 {
    let t = f64::from(time);
    let s = f64::from(overshoot);
    let back = |t: f64, s: f64| 3.0 * (s + 1.0) * t * t - 2.0 * s * t;
    (match direction {
        EaseDirection::In => back(t, s),
        EaseDirection::Out => back(1.0 - t, s),
        EaseDirection::InOut if t < 0.5 => back(2.0 * t, s * 1.525),
        EaseDirection::InOut => back(2.0 - 2.0 * t, s * 1.525),
    }) as f32
}

fn elastic_slope(direction: EaseDirection, amplitude: f32, period: f32, time: f32) -> f32 {
    let t = f64::from(time);
    let a = f64::from(amplitude).max(1.0);
    let rate = core::f64::consts::TAU / f64::from(period);
    let phase = asin(1.0 / a);
    let elastic = |t: f64| {
        let angle = (t - 1.0) * rate - phase;
        -a * pow(2.0, 10.0 * (t - 1.0)) * (10.0 * core::f64::consts::LN_2 * sin(angle) + rate * cos(angle))
    };
    (match direction {
        EaseDirection::In => elastic(t),
        EaseDirection::Out => elastic(1.0 - t),
        EaseDirection::InOut if t < 0.5 => elastic(2.0 * t),
        EaseDirection::InOut => elastic(2.0 - 2.0 * t),
    }) as f32
}

/// The slope of the CSS cubic-bezier ease where its time axis reaches `t`: the rise of the
/// value axis over the rise of the time axis. Where both axes pause together, the first
/// higher derivatives that do not both vanish give it.
fn cubic_bezier_slope(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let time = CubicSegment::new([0.0, x1, x2, 1.0]);
    let rise = CubicSegment::new([0.0, y1, y2, 1.0]);
    let u = time.parameter_at(t);
    let ratio = |dx: f32, dy: f32| (dx != 0.0 || dy != 0.0).then(|| dy / dx);
    ratio(time.derivative(u), rise.derivative(u))
        .or_else(|| ratio(time.second_derivative(u), rise.second_derivative(u)))
        .unwrap_or_else(|| rise.third_derivative() / time.third_derivative())
}
