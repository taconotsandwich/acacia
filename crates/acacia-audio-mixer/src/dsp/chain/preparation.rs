use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_effects::DspEffectConfigInternal;
use std::ops::Deref;

use serde::{Deserialize, Serialize};

use super::{DspEffect, DspEffectConfig, PreparedEffect, RenderLimits};

use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};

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
test_access! {

#[derive(Debug)]
pub(crate) struct RetainedPreparation {
    value: Box<EffectPreparation>,
    _storage: MemoryReservation,
    _impulse_storage: Option<MemoryReservation>,
}
}

impl Deref for RetainedPreparation {
    type Target = EffectPreparation;
    fn deref(&self) -> &EffectPreparation {
        &self.value
    }
}

impl RetainedPreparation {
    fn metadata(
        config: &DspEffectConfig,
        capacity: bool,
        memory: &AudioMemory,
    ) -> Result<MemoryReservation, AudioError> {
        let string_bytes = match config {
            #[cfg(feature = "convolution")]
            DspEffectConfig::ConvolutionReverb { ir, .. } => {
                if capacity {
                    ir.capacity()
                } else {
                    ir.len()
                }
            }
            _ => {
                let _ = capacity;
                0
            }
        };
        let bytes = size_of::<EffectPreparation>()
            .checked_add(string_bytes)
            .filter(|bytes| *bytes <= isize::MAX as usize)
            .ok_or_else(capacity_error)?;
        memory.reserve(AudioMemoryCategory::Dsp, bytes as u64)
    }
    test_access! {

        fn from_config(
            config: &DspEffectConfig,
            limits: RenderLimits,
            rate: u32,
            memory: &AudioMemory,
        ) -> Result<Self, AudioError> {
            let storage = Self::metadata(config, false, memory)?;
            Ok(Self {
                value: Box::new(EffectPreparation {
                    config: config.clone(),
                    max_frames: limits.max_frames,
                    channels: limits.out_channels,
                    sample_rate: rate,
                    impulse: None,
                }),
                _storage: storage,
                _impulse_storage: None,
            })
        }
    }

    test_access! {

        fn from_owned(value: EffectPreparation, memory: &AudioMemory) -> Result<Self, AudioError> {
            let storage = Self::metadata(&value.config, true, memory)?;
            let impulse_storage = value
                .impulse
                .as_ref()
                .map(|impulse| storage.reserve_additional(impulse_bytes(impulse.samples.capacity())?))
                .transpose()?;
            Ok(Self {
                value: Box::new(value),
                _storage: storage,
                _impulse_storage: impulse_storage,
            })
        }
    }

    test_access! {

        #[cfg(feature = "convolution")]
        fn set_impulse(&mut self, samples: &[f32], channels: usize) -> Result<(), AudioError> {
            let storage = self
                ._storage
                .reserve_additional(impulse_bytes(samples.len())?)?;
            let impulse = EffectImpulse {
                samples: samples.to_vec(),
                channels,
            };
            self.value.impulse = Some(impulse);
            self._impulse_storage = Some(storage);
            Ok(())
        }
    }
}

fn capacity_error() -> AudioError {
    AudioError::InvalidParameter {
        name: "effect preparation",
        reason: "storage exceeds the addressable range",
    }
}

fn impulse_bytes(samples: usize) -> Result<u64, AudioError> {
    let bytes = samples
        .checked_mul(size_of::<f32>())
        .filter(|bytes| *bytes <= isize::MAX as usize)
        .ok_or_else(capacity_error)?;
    Ok(bytes as u64)
}

impl EffectPreparation {
    test_access! {
        pub(crate) fn validate(&self) -> Result<(), AudioError> {
            let invalid = || AudioError::InvalidParameter {
                name: "effect preparation",
                reason: "invalid recorded construction inputs",
            };
            if self.max_frames == 0
                || self.max_frames > 8192
                || self.channels == 0
                || self.channels > acacia_audio_core::MAX_AUDIO_CHANNELS
                || self.sample_rate == 0
                || self.sample_rate > 384000
                || !self
                    .config
                    .with_parameters(|values| values.iter().all(|v| v.is_finite()))
            {
                return Err(invalid());
            }
            if let Some(impulse) = &self.impulse
                && (self.config.kind() != acacia_audio_effects::DspEffectKind::ConvolutionReverb
                    || (impulse.channels != 1 && impulse.channels != self.channels)
                    || impulse.samples.is_empty()
                    || !impulse.samples.len().is_multiple_of(impulse.channels)
                    || impulse.samples.iter().any(|sample| !sample.is_finite()))
            {
                return Err(invalid());
            }
            Ok(())
        }
    }

    pub(crate) fn build(self, memory: &AudioMemory) -> Result<PreparedEffect, AudioError> {
        self.validate()?;
        let preparation = RetainedPreparation::from_owned(self, memory)?;
        let effect = if let Some(impulse) = &preparation.impulse {
            #[cfg(feature = "convolution")]
            {
                let (effect, error) = preparation.config.build_with_ir(
                    preparation.max_frames,
                    preparation.channels,
                    preparation.sample_rate,
                    Some((&impulse.samples, impulse.channels)),
                    memory,
                )?;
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
            preparation.config.build(
                preparation.max_frames,
                preparation.channels,
                preparation.sample_rate,
                memory,
            )?
        };
        Ok(PreparedEffect {
            preparation: Some(preparation),
            ..PreparedEffect::new(effect, memory)?
        })
    }
}

impl PreparedEffect {
    test_access! {

        #[cfg(feature = "convolution")]
        pub(crate) fn with_impulse(
            mut self,
            samples: &[f32],
            channels: usize,
        ) -> Result<Self, AudioError> {
            self.preparation
                .as_mut()
                .expect("configured convolution")
                .set_impulse(samples, channels)?;
            Ok(self)
        }
    }
}

pub trait PreparedEffectInternal: Sized {
    fn configured(
        effect: Box<dyn DspEffect>,
        config: &DspEffectConfig,
        limits: RenderLimits,
        rate: u32,
        memory: &AudioMemory,
    ) -> Result<Self, AudioError>;

    fn from_config(
        config: &DspEffectConfig,
        limits: RenderLimits,
        rate: u32,
        memory: &AudioMemory,
    ) -> Result<Self, AudioError>;
}

impl PreparedEffectInternal for PreparedEffect {
    fn configured(
        effect: Box<dyn DspEffect>,
        config: &DspEffectConfig,
        limits: RenderLimits,
        rate: u32,
        memory: &AudioMemory,
    ) -> Result<Self, AudioError> {
        let preparation = RetainedPreparation::from_config(config, limits, rate, memory)?;
        Ok(Self {
            preparation: Some(preparation),
            ..Self::new(effect, memory)?
        })
    }

    fn from_config(
        config: &DspEffectConfig,
        limits: RenderLimits,
        rate: u32,
        memory: &AudioMemory,
    ) -> Result<Self, AudioError> {
        let preparation = RetainedPreparation::from_config(config, limits, rate, memory)?;
        Ok(Self {
            preparation: Some(preparation),
            ..Self::new(
                config.build(limits.max_frames, limits.out_channels, rate, memory)?,
                memory,
            )?
        })
    }
}
