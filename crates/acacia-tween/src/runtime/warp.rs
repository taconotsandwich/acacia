use acacia_curve::{CurveInterpolation, Ease};

use crate::{TweenError, TweenSettings};

/// Critical points split a sequence's easing into monotonic spans. Values use
/// the original ease, so scheduling and sampling share the same function.
#[derive(Debug)]
pub(crate) struct TimeWarp {
    points: Vec<f64>,
}

impl TimeWarp {
    pub fn compile(settings: &TweenSettings) -> Result<Option<Self>, TweenError> {
        if settings.ease == Ease::Linear && settings.curve.is_none() {
            return Ok(None);
        }
        let mut points = vec![0., 0.5, 1.];
        critical_points(settings, &mut points)?;
        // Sequence playheads start at zero and end at one, including curves
        // whose authored endpoint values differ. Retain the adjacent values to
        // represent endpoint jumps as separate traversal segments.
        points.push(f64::from(f32::from_bits(1)));
        points.push(f64::from(1_f32.next_down()));
        points.retain(|point| point.is_finite() && (0.0..=1.0).contains(point));
        points.sort_unstable_by(f64::total_cmp);
        points.dedup();
        Ok(Some(Self { points }))
    }

    pub fn sample(settings: &TweenSettings, time: f64, mirror: bool) -> f64 {
        if time <= 0. {
            return 0.;
        }
        if time >= 1. {
            return 1.;
        }
        let value = if mirror {
            1. - settings.evaluate((1. - time) as f32)
        } else {
            settings.evaluate(time as f32)
        };
        f64::from(value).clamp(0., 1.)
    }

    pub fn spans(&self) -> usize {
        self.points.len() - 1
    }

    pub fn span(&self, index: usize, mirror: bool) -> (f64, f64) {
        if mirror {
            let end = self.points.len() - index - 1;
            (1. - self.points[end], 1. - self.points[end - 1])
        } else {
            (self.points[index], self.points[index + 1])
        }
    }

    pub fn inverse(settings: &TweenSettings, value: f64, mirror: bool, mut left: f64, mut right: f64) -> f64 {
        let low = Self::sample(settings, left, mirror);
        let high = Self::sample(settings, right, mirror);
        if value == low || low == high {
            return left;
        }
        let ascending = high > low;
        for _ in 0..64 {
            let middle = left + (right - left) * 0.5;
            if middle == left || middle == right {
                break;
            }
            if (Self::sample(settings, middle, mirror) < value) == ascending {
                left = middle;
            } else {
                right = middle;
            }
        }
        right
    }

    pub fn first_crossing(&self, settings: &TweenSettings, value: f64) -> f64 {
        if value <= 0. {
            return 0.;
        }
        if value > 1. {
            return f64::INFINITY;
        }
        for segment in self.points.windows(2) {
            if Self::sample(settings, segment[1], false) >= value {
                return Self::inverse(settings, value, false, segment[0], segment[1]);
            }
        }
        f64::INFINITY
    }
}

fn critical_points(settings: &TweenSettings, points: &mut Vec<f64>) -> Result<(), TweenError> {
    if let Some(curve) = &settings.curve {
        let Some(keys) = curve.as_keys() else {
            return Ok(());
        };
        for pair in keys.windows(2) {
            points.push(f64::from(pair[0].time));
            if curve.interpolation == CurveInterpolation::CubicHermite {
                let [a, b, c, _] = acacia_curve::hermite_coefficients(
                    pair[0].time,
                    pair[1].time,
                    pair[0].value,
                    pair[1].value,
                    pair[0].out_tangent.unwrap_or(0.0),
                    pair[1].in_tangent.unwrap_or(0.0),
                );
                let mut root = |time: f64| {
                    if time > 0. && time < 1. {
                        points
                            .push(f64::from(pair[0].time) + time * (f64::from(pair[1].time) - f64::from(pair[0].time)));
                    }
                };
                let discriminant = b * b - 3. * a * c;
                if a == 0. && b != 0. {
                    root(-c / (2. * b));
                } else if a != 0. && discriminant >= 0. {
                    root((-b + discriminant.sqrt()) / (3. * a));
                    root((-b - discriminant.sqrt()) / (3. * a));
                }
            }
        }
        return Ok(());
    }
    acacia_curve::engine::ease_push_critical_points(settings.ease, points).map_err(|_| TweenError::CapacityExceeded)
}
