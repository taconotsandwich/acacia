use super::{DspEffect, DspEffectConfig, PreparedEffect, RenderLimits};
use crate::AudioError;
use serde::{Deserialize, Serialize};

/// Construction inputs retained outside the processor's mutable DSP history.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EffectPreparation {
    pub config: DspEffectConfig,
    pub max_frames: usize,
    pub channels: usize,
    pub sample_rate: u32,
    pub impulse: Option<EffectImpulse>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EffectImpulse {
    pub samples: Vec<f32>,
    pub channels: usize,
}

impl EffectPreparation {
    pub(crate) fn validate(&self) -> Result<(), AudioError> {
        let invalid = || AudioError::InvalidParameter {
            name: "effect preparation",
            reason: "invalid recorded construction inputs",
        };
        if self.max_frames == 0
            || self.max_frames > 8192
            || self.channels == 0
            || self.channels > crate::MAX_AUDIO_CHANNELS
            || self.sample_rate == 0
            || self.sample_rate > 384000
            || !self
                .config
                .with_parameters(|values| values.iter().all(|v| v.is_finite()))
        {
            return Err(invalid());
        }
        if let Some(impulse) = &self.impulse
            && (self.config.kind() != crate::DspEffectKind::ConvolutionReverb
                || (impulse.channels != 1 && impulse.channels != self.channels)
                || impulse.samples.is_empty()
                || !impulse.samples.len().is_multiple_of(impulse.channels)
                || impulse.samples.iter().any(|sample| !sample.is_finite()))
        {
            return Err(invalid());
        }
        Ok(())
    }

    pub(crate) fn build(self) -> Result<PreparedEffect, AudioError> {
        self.validate()?;
        let effect = if let Some(impulse) = &self.impulse {
            #[cfg(feature = "convolution")]
            {
                let (effect, error) = self.config.build_with_ir(
                    self.max_frames,
                    self.channels,
                    self.sample_rate,
                    Some((&impulse.samples, impulse.channels)),
                );
                if let Some(error) = error {
                    return Err(error);
                }
                effect
            }
            #[cfg(not(feature = "convolution"))]
            {
                let _ = impulse;
                return Err(AudioError::UnsupportedFormat(
                    "convolution support is disabled".into(),
                ));
            }
        } else {
            self.config
                .build(self.max_frames, self.channels, self.sample_rate)
        };
        Ok(PreparedEffect {
            preparation: Some(Box::new(self)),
            ..PreparedEffect::new(effect)
        })
    }
}

impl PreparedEffect {
    pub(crate) fn configured(
        effect: Box<dyn DspEffect>,
        config: &DspEffectConfig,
        limits: RenderLimits,
        rate: u32,
    ) -> Self {
        Self {
            preparation: Some(Box::new(EffectPreparation {
                config: config.clone(),
                max_frames: limits.max_frames,
                channels: limits.out_channels,
                sample_rate: rate,
                impulse: None,
            })),
            ..Self::new(effect)
        }
    }

    pub(crate) fn from_config(config: &DspEffectConfig, limits: RenderLimits, rate: u32) -> Self {
        Self::configured(
            config.build(limits.max_frames, limits.out_channels, rate),
            config,
            limits,
            rate,
        )
    }

    #[cfg(feature = "convolution")]
    pub(crate) fn with_impulse(mut self, samples: &[f32], channels: usize) -> Self {
        self.preparation
            .as_mut()
            .expect("configured convolution")
            .impulse = Some(EffectImpulse {
            samples: samples.to_vec(),
            channels,
        });
        self
    }
}
