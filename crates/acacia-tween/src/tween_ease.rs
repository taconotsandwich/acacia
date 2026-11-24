use crate::{TweenError, curve::TweenCurve, ease::EaseKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Direction {
    In,
    Out,
    InOut,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum EaseDefinition {
    BuiltIn(EaseKind),
    Back(Direction, f32),
    Elastic(Direction, f32, f32),
    Curve(TweenCurve),
}

#[derive(Clone, Debug, PartialEq)]
pub struct TweenEase(pub(crate) EaseDefinition);

impl Default for TweenEase {
    fn default() -> Self {
        EaseKind::Linear.into()
    }
}

impl From<EaseKind> for TweenEase {
    fn from(value: EaseKind) -> Self {
        Self::built_in(value)
    }
}

impl TweenEase {
    pub fn built_in(ease: EaseKind) -> Self {
        Self(EaseDefinition::BuiltIn(ease))
    }
    pub fn curve(curve: TweenCurve) -> Self {
        Self(EaseDefinition::Curve(curve))
    }
    pub fn in_back(overshoot: f32) -> Result<Self, TweenError> {
        Self::back(Direction::In, overshoot)
    }
    pub fn out_back(overshoot: f32) -> Result<Self, TweenError> {
        Self::back(Direction::Out, overshoot)
    }
    pub fn in_out_back(overshoot: f32) -> Result<Self, TweenError> {
        Self::back(Direction::InOut, overshoot)
    }
    pub fn in_elastic(amplitude: f32, period: f32) -> Result<Self, TweenError> {
        Self::elastic(Direction::In, amplitude, period)
    }
    pub fn out_elastic(amplitude: f32, period: f32) -> Result<Self, TweenError> {
        Self::elastic(Direction::Out, amplitude, period)
    }
    pub fn in_out_elastic(amplitude: f32, period: f32) -> Result<Self, TweenError> {
        Self::elastic(Direction::InOut, amplitude, period)
    }

    fn back(direction: Direction, overshoot: f32) -> Result<Self, TweenError> {
        if !overshoot.is_finite() || overshoot < 0.0 {
            return Err(TweenError::InvalidValue);
        }
        Ok(Self(EaseDefinition::Back(direction, overshoot)))
    }

    fn elastic(direction: Direction, amplitude: f32, period: f32) -> Result<Self, TweenError> {
        if !amplitude.is_finite() || amplitude <= 0.0 || !period.is_finite() || period <= 0.0 {
            return Err(TweenError::InvalidValue);
        }
        Ok(Self(EaseDefinition::Elastic(direction, amplitude, period)))
    }

    pub fn evaluate(&self, normalized_time: f32) -> Result<f32, TweenError> {
        if !normalized_time.is_finite() {
            return Err(TweenError::InvalidTime);
        }
        Ok(self.sample(normalized_time.clamp(0.0, 1.0)))
    }

    #[inline(always)]
    pub(crate) fn sample(&self, time: f32) -> f32 {
        if let EaseDefinition::BuiltIn(EaseKind::Linear) = self.0 {
            return time;
        }
        self.sample_shaped(time)
    }

    fn sample_shaped(&self, time: f32) -> f32 {
        let t = f64::from(time);
        match &self.0 {
            EaseDefinition::BuiltIn(ease) => ease.func()(time),
            EaseDefinition::Curve(curve) => curve.sample(time),
            EaseDefinition::Back(direction, overshoot) => {
                if time == 0.0 || time == 1.0 {
                    return time;
                }
                let s = f64::from(*overshoot);
                let back = |t: f64, s: f64| t * t * ((s + 1.0) * t - s);
                (match direction {
                    Direction::In => back(t, s),
                    Direction::Out => 1.0 - back(1.0 - t, s),
                    Direction::InOut if t < 0.5 => back(2.0 * t, s * 1.525) / 2.0,
                    Direction::InOut => 1.0 - back(2.0 - 2.0 * t, s * 1.525) / 2.0,
                }) as f32
            }
            EaseDefinition::Elastic(direction, amplitude, period) => {
                if time == 0.0 || time == 1.0 {
                    return time;
                }
                let a = f64::from(*amplitude).max(1.0);
                let p = f64::from(*period);
                let phase = (1.0 / a).asin();
                let elastic = |t: f64| {
                    -a * 2.0_f64.powf(10.0 * (t - 1.0))
                        * ((t - 1.0) * core::f64::consts::TAU / p - phase).sin()
                };
                (match direction {
                    Direction::In => elastic(t),
                    Direction::Out => 1.0 - elastic(1.0 - t),
                    Direction::InOut if t < 0.5 => elastic(2.0 * t) / 2.0,
                    Direction::InOut => 1.0 - elastic(2.0 - 2.0 * t) / 2.0,
                }) as f32
            }
        }
    }
}
