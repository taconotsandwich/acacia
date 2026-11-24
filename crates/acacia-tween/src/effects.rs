use crate::{
    TweenClip, TweenError, TweenSettings, TweenTarget, TweenType, TweenValue,
    clip::{ClipContent, ClipNode},
};
use std::sync::Arc;

pub trait TweenEffectValue: TweenType {}
impl TweenEffectValue for f32 {}
impl TweenEffectValue for glam::Vec2 {}
impl TweenEffectValue for glam::Vec3 {}
impl TweenEffectValue for glam::Vec4 {}
impl TweenEffectValue for crate::TweenColor {}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TweenShakeSettings {
    /// Noise samples per second.
    pub frequency: f32,
    /// Exponential attenuation per second.
    pub damping: f32,
    pub seed: u32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TweenPunchSettings {
    /// Oscillations per second.
    pub frequency: f32,
    pub damping: f32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Effect {
    Shake(TweenShakeSettings),
    Punch(TweenPunchSettings),
}

impl Effect {
    pub(crate) fn validate(self, duration: f64) -> Result<(), TweenError> {
        let (frequency, damping) = match self {
            Self::Shake(s) => (s.frequency, s.damping),
            Self::Punch(s) => (s.frequency, s.damping),
        };
        if !frequency.is_finite()
            || frequency <= 0.
            || !damping.is_finite()
            || damping < 0.
            || !(f64::from(frequency) * duration).is_finite()
            || !(f64::from(damping) * duration).is_finite()
        {
            return Err(TweenError::InvalidValue);
        }
        Ok(())
    }

    pub(crate) fn sample(
        self,
        baseline: TweenValue,
        amplitude: TweenValue,
        progress: f32,
        duration: f64,
    ) -> Option<TweenValue> {
        if baseline.kind() != amplitude.kind() || matches!(baseline, TweenValue::Quat(_)) {
            return None;
        }
        // Effect endpoints are exact, including overshooting ease curves.
        let progress = f64::from(progress).clamp(0., 1.);
        if progress == 0. || progress == 1. || duration == 0. {
            return Some(baseline);
        }
        let time = progress * duration;
        let wave = |channel| match self {
            Self::Punch(s) => {
                let phase = (time * f64::from(s.frequency)).fract();
                (phase * core::f64::consts::TAU).sin()
                    * (1. - progress)
                    * (-f64::from(s.damping) * time).exp()
            }
            Self::Shake(s) => {
                let phase = time * f64::from(s.frequency);
                let index = (phase.floor() % 4_294_967_296.) as u32;
                let fraction = phase.fract();
                let blend = fraction * fraction * (3. - 2. * fraction);
                let start = noise(s.seed, index, channel);
                let end = noise(s.seed, index.wrapping_add(1), channel);
                (start + (end - start) * blend)
                    * (core::f64::consts::PI * progress).sin()
                    * (-f64::from(s.damping) * time).exp()
            }
        };
        let mut parts = baseline.components();
        for (channel, (part, amplitude)) in parts.iter_mut().zip(amplitude.components()).enumerate()
        {
            *part = (f64::from(*part) + f64::from(amplitude) * wave(channel as u32)) as f32;
        }
        TweenValue::from_sample(baseline.kind() as u8, parts)
    }
}

fn noise(seed: u32, index: u32, channel: u32) -> f64 {
    let mut value = seed ^ index.wrapping_mul(0x9e37_79b9) ^ channel.wrapping_mul(0x85eb_ca6b);
    value ^= value >> 16;
    value = value.wrapping_mul(0x7feb_352d);
    value ^= value >> 15;
    value = value.wrapping_mul(0x846c_a68b);
    value ^= value >> 16;
    f64::from(value) / f64::from(u32::MAX) * 2. - 1.
}

/// Effects are reusable clips and share ordinary playback controls/lifecycle.
pub struct TweenEffects;
impl TweenEffects {
    pub fn shake<T: TweenEffectValue>(
        target: TweenTarget<T>,
        amplitude: T,
        duration: f64,
        settings: TweenShakeSettings,
    ) -> Result<TweenClip, TweenError> {
        Self::clip(target, amplitude, duration, Effect::Shake(settings))
    }
    pub fn punch<T: TweenEffectValue>(
        target: TweenTarget<T>,
        amplitude: T,
        duration: f64,
        settings: TweenPunchSettings,
    ) -> Result<TweenClip, TweenError> {
        Self::clip(target, amplitude, duration, Effect::Punch(settings))
    }
    fn clip<T: TweenEffectValue>(
        target: TweenTarget<T>,
        amplitude: T,
        duration: f64,
        effect: Effect,
    ) -> Result<TweenClip, TweenError> {
        crate::error::validate_time(duration)?;
        effect.validate(duration)?;
        let to = amplitude
            .into_value()
            .validated()
            .ok_or(TweenError::InvalidValue)?;
        Ok(TweenClip {
            node: Arc::new(ClipNode {
                prepared: Default::default(),
                settings: TweenSettings::default(),
                content: ClipContent::To {
                    target: target.binding,
                    kind: T::KIND,
                    from: None,
                    to,
                    duration,
                    effect: Some(effect),
                },
            }),
        })
    }
}
