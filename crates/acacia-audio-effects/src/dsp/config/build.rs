use super::*;
use crate::dsp::config::parameters::DspEffectConfigInternal;
use acacia_audio_core::AudioError;

impl DspEffectConfig {
    pub fn build(
        &self,
        max_frames: usize,
        channels: usize,
        sample_rate: u32,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Box<dyn DspEffect>, AudioError> {
        let mut effect: Box<dyn DspEffect> = match self {
            Self::MultibandDynamics { .. } => crate::dsp::owned::build(memory, || {
                MultibandDynamics::new(max_frames, channels, sample_rate, memory)
            })?,
            Self::PitchShift { .. } => {
                crate::dsp::owned::build(memory, || PitchShift::new(channels, sample_rate, memory))?
            }
            Self::Harmonizer { .. } => {
                crate::dsp::owned::build(memory, || Harmonizer::new(channels, sample_rate, memory))?
            }
            Self::Normalize { .. } => {
                crate::dsp::owned::build(memory, || Ok(Normalize::new(sample_rate)))?
            }
            Self::LowPass { .. } => {
                crate::dsp::owned::build(memory, || Ok(LowPass::new(sample_rate)))?
            }
            Self::HighPass { .. } => {
                crate::dsp::owned::build(memory, || Ok(HighPass::new(sample_rate)))?
            }
            Self::BandPass { .. } => {
                crate::dsp::owned::build(memory, || Ok(BandPass::new(sample_rate)))?
            }
            Self::Notch { .. } => crate::dsp::owned::build(memory, || Ok(Notch::new(sample_rate)))?,
            Self::LowShelf { .. } => {
                crate::dsp::owned::build(memory, || Ok(LowShelf::new(sample_rate)))?
            }
            Self::HighShelf { .. } => {
                crate::dsp::owned::build(memory, || Ok(HighShelf::new(sample_rate)))?
            }
            Self::Peaking { .. } => {
                crate::dsp::owned::build(memory, || Ok(Peaking::new(sample_rate)))?
            }
            Self::Compressor { .. } => {
                crate::dsp::owned::build(memory, || Ok(Compressor::new(sample_rate)))?
            }
            Self::Gate { .. } => crate::dsp::owned::build(memory, || Ok(Gate::new(sample_rate)))?,
            Self::Phaser { .. } => {
                crate::dsp::owned::build(memory, || Ok(Phaser::new(sample_rate)))?
            }
            Self::Eq { .. } => crate::dsp::owned::build(memory, || Ok(Eq::new(sample_rate)))?,
            Self::Gain { .. } => crate::dsp::owned::build(memory, || Ok(Gain::new()))?,
            Self::Pan { .. } => crate::dsp::owned::build(memory, || Ok(Pan::new()))?,
            Self::Tremolo { .. } => crate::dsp::owned::build(memory, || Ok(Tremolo::new()))?,
            Self::Distortion { .. } => crate::dsp::owned::build(memory, || Ok(Distortion::new()))?,
            Self::Bitcrusher { .. } => crate::dsp::owned::build(memory, || Ok(Bitcrusher::new()))?,
            Self::Delay { .. } => {
                crate::dsp::owned::build(memory, || Delay::new(channels, sample_rate, memory))?
            }
            Self::Limiter { .. } => {
                crate::dsp::owned::build(memory, || Limiter::new(channels, sample_rate, memory))?
            }
            Self::Reverb { .. } => {
                crate::dsp::owned::build(memory, || Reverb::new(channels, sample_rate, memory))?
            }
            Self::Chorus { .. } => {
                crate::dsp::owned::build(memory, || Chorus::new(channels, sample_rate, memory))?
            }
            Self::Flanger { .. } => {
                crate::dsp::owned::build(memory, || Flanger::new(channels, sample_rate, memory))?
            }
            #[cfg(feature = "convolution")]
            Self::ConvolutionReverb { .. } => crate::dsp::owned::build(memory, || {
                ConvolutionReverb::new(max_frames, channels, memory)
            })?,
        };
        self.with_parameters(|values| {
            for (index, &value) in values.iter().enumerate() {
                let configured = effect.set_param(index, value.into());
                debug_assert!(configured);
            }
        });
        if let Self::MultibandDynamics { sidechain, .. } = self {
            let configured = effect.set_sidechain(*sidechain);
            debug_assert!(configured);
        }
        Ok(effect)
    }

    /// Builds with a buffered impulse. Invalid or missing impulse data leaves
    /// the convolution effect empty; budget refusal aborts construction.
    #[cfg(feature = "convolution")]
    pub fn build_with_ir(
        &self,
        max_frames: usize,
        channels: usize,
        sample_rate: u32,
        impulse_response: Option<(&[f32], usize)>,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<(Box<dyn DspEffect>, Option<AudioError>), AudioError> {
        let Self::ConvolutionReverb { ir, mix, gain_db } = self else {
            return Ok((self.build(max_frames, channels, sample_rate, memory)?, None));
        };
        let mut diagnostic = None;
        let effect = crate::dsp::owned::build(memory, || {
            let mut effect = ConvolutionReverb::new(max_frames, channels, memory)?;
            let configured_mix = effect.set_param(ConvolutionReverb::MIX, (*mix).into());
            let configured_gain = effect.set_param(ConvolutionReverb::GAIN_DB, (*gain_db).into());
            debug_assert!(configured_mix && configured_gain);
            diagnostic = match impulse_response {
                Some((samples, ir_channels)) => {
                    match effect.set_impulse_response(samples, ir_channels) {
                        Err(error @ AudioError::MemoryBudget { .. }) => return Err(error),
                        result => result.err(),
                    }
                }
                None => Some(AudioError::Decode(format!(
                    "convolution impulse response asset `{ir}` was not resolved"
                ))),
            };
            Ok(effect)
        })?;
        Ok((effect, diagnostic))
    }
}
