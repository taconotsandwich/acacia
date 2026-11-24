use crate::{
    TweenCurveInterpolation, TweenEase, TweenError,
    ease::EaseKind,
    tween_ease::{Direction, EaseDefinition},
};

/// Critical points split a sequence's easing into monotonic spans. Values use
/// the original ease, so scheduling and sampling share the same function.
#[derive(Debug)]
pub(crate) struct TimeWarp {
    points: Vec<f64>,
}

impl TimeWarp {
    pub fn compile(ease: &TweenEase) -> Result<Option<Self>, TweenError> {
        if *ease == TweenEase::default() {
            return Ok(None);
        }
        let mut points = vec![0., 0.5, 1.];
        critical_points(ease, &mut points)?;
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

    pub fn sample(ease: &TweenEase, time: f64, mirror: bool) -> f64 {
        if time <= 0. {
            return 0.;
        }
        if time >= 1. {
            return 1.;
        }
        let value = if mirror {
            1. - ease.sample((1. - time) as f32)
        } else {
            ease.sample(time as f32)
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

    pub fn inverse(
        ease: &TweenEase,
        value: f64,
        mirror: bool,
        mut left: f64,
        mut right: f64,
    ) -> f64 {
        let low = Self::sample(ease, left, mirror);
        let high = Self::sample(ease, right, mirror);
        if value == low || low == high {
            return left;
        }
        let ascending = high > low;
        for _ in 0..64 {
            let middle = left + (right - left) * 0.5;
            if middle == left || middle == right {
                break;
            }
            if (Self::sample(ease, middle, mirror) < value) == ascending {
                left = middle;
            } else {
                right = middle;
            }
        }
        right
    }

    pub fn first_crossing(&self, ease: &TweenEase, value: f64) -> f64 {
        if value <= 0. {
            return 0.;
        }
        if value > 1. {
            return f64::INFINITY;
        }
        for segment in self.points.windows(2) {
            if Self::sample(ease, segment[1], false) >= value {
                return Self::inverse(ease, value, false, segment[0], segment[1]);
            }
        }
        f64::INFINITY
    }
}

fn critical_points(ease: &TweenEase, points: &mut Vec<f64>) -> Result<(), TweenError> {
    use Direction::{In, InOut, Out};
    match &ease.0 {
        EaseDefinition::Curve(curve) => {
            for pair in curve.keys().windows(2) {
                points.push(f64::from(pair[0].time));
                if curve.interpolation() == TweenCurveInterpolation::CubicHermite {
                    let [a, b, c, _] = crate::curve::coefficients(pair[0], pair[1]);
                    let mut root = |time: f64| {
                        if time > 0. && time < 1. {
                            points.push(
                                f64::from(pair[0].time)
                                    + time * (f64::from(pair[1].time) - f64::from(pair[0].time)),
                            );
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
        }
        EaseDefinition::Back(direction, overshoot) => {
            back(*direction, f64::from(*overshoot), points)
        }
        EaseDefinition::Elastic(direction, amplitude, period) => elastic(
            *direction,
            f64::from(*amplitude),
            f64::from(*period),
            points,
        )?,
        EaseDefinition::BuiltIn(kind) => match kind {
            EaseKind::InBack => back(In, 1.70158, points),
            EaseKind::OutBack => back(Out, 1.70158, points),
            EaseKind::InOutBack => back(InOut, 1.70158, points),
            EaseKind::InElastic => elastic(In, 1., 0.3, points)?,
            EaseKind::OutElastic => elastic(Out, 1., 0.3, points)?,
            EaseKind::InOutElastic => elastic(InOut, 1., 0.45, points)?,
            EaseKind::InBounce | EaseKind::OutBounce | EaseKind::InOutBounce => {
                for value in [1., 1.5, 2., 2.25, 2.5, 2.625] {
                    let t = value / 2.75;
                    match kind {
                        EaseKind::InBounce => points.push(1. - t),
                        EaseKind::OutBounce => points.push(t),
                        _ => {
                            points.push((1. - t) * 0.5);
                            points.push((1. + t) * 0.5);
                        }
                    }
                }
            }
            EaseKind::Spring => {
                let w = core::f64::consts::PI * 4.5;
                for n in 0..6 {
                    points.push(((-6_f64).atan2(w) + n as f64 * core::f64::consts::PI) / w);
                }
            }
            _ => {}
        },
    }
    Ok(())
}

fn directional(direction: Direction, time: f64, points: &mut Vec<f64>) {
    match direction {
        Direction::In => points.push(time),
        Direction::Out => points.push(1. - time),
        Direction::InOut => {
            points.push(time * 0.5);
            points.push(1. - time * 0.5);
        }
    }
}

fn back(direction: Direction, mut overshoot: f64, points: &mut Vec<f64>) {
    if direction == Direction::InOut {
        overshoot *= 1.525;
    }
    directional(direction, 2. * overshoot / (3. * (overshoot + 1.)), points);
}

fn elastic(
    direction: Direction,
    amplitude: f64,
    period: f64,
    points: &mut Vec<f64>,
) -> Result<(), TweenError> {
    let w = core::f64::consts::TAU / period;
    let phase = (1. / amplitude.max(1.)).asin();
    let theta = (-w).atan2(10. * core::f64::consts::LN_2);
    let lower = ((-w - phase - theta) / core::f64::consts::PI).ceil();
    let upper = ((-phase - theta) / core::f64::consts::PI).floor();
    if upper - lower > 65_536. {
        return Err(TweenError::CapacityExceeded);
    }
    for index in 0..=(upper - lower).max(0.) as usize {
        let t = 1. + (theta + (lower + index as f64) * core::f64::consts::PI + phase) / w;
        if t > 0. && t < 1. {
            directional(direction, t, points);
        }
    }
    Ok(())
}
