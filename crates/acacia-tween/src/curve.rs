use std::sync::Arc;

use crate::TweenError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TweenCurveInterpolation {
    Linear,
    CubicHermite,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TweenCurveKey {
    pub time: f32,
    pub value: f32,
    pub in_tangent: f32,
    pub out_tangent: f32,
}

/// Immutable, shared curve data. Times cover [0, 1]; values may overshoot.
#[derive(Clone, Debug, PartialEq)]
pub struct TweenCurve {
    keys: Arc<[TweenCurveKey]>,
    interpolation: TweenCurveInterpolation,
}

impl TweenCurve {
    pub fn create(
        keys: &[TweenCurveKey],
        interpolation: TweenCurveInterpolation,
    ) -> Result<Self, TweenError> {
        if !(2..=65_536).contains(&keys.len())
            || keys[0].time != 0.0
            || keys[keys.len() - 1].time != 1.0
            || keys.iter().any(|k| {
                [k.time, k.value, k.in_tangent, k.out_tangent]
                    .iter()
                    .any(|v| !v.is_finite())
            })
            || keys.windows(2).any(|k| k[0].time >= k[1].time)
        {
            return Err(TweenError::InvalidValue);
        }
        if interpolation == TweenCurveInterpolation::CubicHermite {
            for pair in keys.windows(2) {
                let [a, b, c, d] = coefficients(pair[0], pair[1]);
                let valid = |t: f64| {
                    !(0.0..=1.0).contains(&t)
                        || (((a * t + b) * t + c) * t + d).abs() <= f64::from(f32::MAX)
                };
                let discriminant = b * b - 3.0 * a * c;
                if (a == 0.0 && b != 0.0 && !valid(-c / (2.0 * b)))
                    || (a != 0.0
                        && discriminant >= 0.0
                        && (!valid((-b + discriminant.sqrt()) / (3.0 * a))
                            || !valid((-b - discriminant.sqrt()) / (3.0 * a))))
                {
                    return Err(TweenError::InvalidValue);
                }
            }
        }
        Ok(Self {
            keys: keys.into(),
            interpolation,
        })
    }

    /// Samples user code only during construction; evaluation never calls it.
    pub fn bake(
        mut function: impl FnMut(f32) -> f32,
        sample_count: usize,
    ) -> Result<Self, TweenError> {
        if !(2..=65_536).contains(&sample_count) {
            return Err(TweenError::InvalidValue);
        }
        let keys: Vec<_> = (0..sample_count)
            .map(|index| {
                let time = index as f32 / (sample_count - 1) as f32;
                TweenCurveKey {
                    time,
                    value: function(time),
                    in_tangent: 0.0,
                    out_tangent: 0.0,
                }
            })
            .collect();
        Self::create(&keys, TweenCurveInterpolation::Linear)
    }

    pub fn keys(&self) -> &[TweenCurveKey] {
        &self.keys
    }

    pub fn interpolation(&self) -> TweenCurveInterpolation {
        self.interpolation
    }

    /// Finite inputs are clamped to the curve's normalized time domain.
    pub fn evaluate(&self, normalized_time: f32) -> Result<f32, TweenError> {
        if !normalized_time.is_finite() {
            return Err(TweenError::InvalidTime);
        }
        Ok(self.sample(normalized_time.clamp(0.0, 1.0)))
    }

    pub(crate) fn sample(&self, time: f32) -> f32 {
        let index = self.keys.partition_point(|key| key.time <= time);
        if index == 0 {
            return self.keys[0].value;
        }
        if index == self.keys.len() {
            return self.keys[index - 1].value;
        }
        let left = self.keys[index - 1];
        let right = self.keys[index];
        let t = (f64::from(time) - f64::from(left.time))
            / (f64::from(right.time) - f64::from(left.time));
        match self.interpolation {
            TweenCurveInterpolation::Linear => {
                (f64::from(left.value) * (1.0 - t) + f64::from(right.value) * t) as f32
            }
            TweenCurveInterpolation::CubicHermite => {
                let [a, b, c, d] = coefficients(left, right);
                (((a * t + b) * t + c) * t + d) as f32
            }
        }
    }
}

pub(crate) fn coefficients(left: TweenCurveKey, right: TweenCurveKey) -> [f64; 4] {
    let span = f64::from(right.time) - f64::from(left.time);
    let (p, q) = (f64::from(left.value), f64::from(right.value));
    let (m, n) = (
        span * f64::from(left.out_tangent),
        span * f64::from(right.in_tangent),
    );
    [
        2.0 * p - 2.0 * q + m + n,
        -3.0 * p + 3.0 * q - 2.0 * m - n,
        m,
        p,
    ]
}
