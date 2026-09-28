use super::*;

impl DspEffectConfig {
    pub fn build(
        &self,
        _max_frames: usize,
        channels: usize,
        sample_rate: u32,
    ) -> Box<dyn DspEffect> {
        let mut effect: Box<dyn DspEffect> = match self {
            Self::MultibandDynamics { .. } => Box::new(MultibandDynamics::new(sample_rate)),
            Self::PitchShift { .. } => Box::new(PitchShift::new(channels, sample_rate)),
            Self::Normalize { .. } => Box::new(Normalize::new(sample_rate)),
            Self::LowPass { .. } => Box::new(LowPass::new(sample_rate)),
            Self::HighPass { .. } => Box::new(HighPass::new(sample_rate)),
            Self::BandPass { .. } => Box::new(BandPass::new(sample_rate)),
            Self::Notch { .. } => Box::new(Notch::new(sample_rate)),
            Self::LowShelf { .. } => Box::new(LowShelf::new(sample_rate)),
            Self::HighShelf { .. } => Box::new(HighShelf::new(sample_rate)),
            Self::Peaking { .. } => Box::new(Peaking::new(sample_rate)),
            Self::Compressor { .. } => Box::new(Compressor::new(sample_rate)),
            Self::Gate { .. } => Box::new(Gate::new(sample_rate)),
            Self::Phaser { .. } => Box::new(Phaser::new(sample_rate)),
            Self::Eq { .. } => Box::new(Eq::new(sample_rate)),
            Self::Gain { .. } => Box::new(Gain::new()),
            Self::Pan { .. } => Box::new(Pan::new()),
            Self::Tremolo { .. } => Box::new(Tremolo::new()),
            Self::Distortion { .. } => Box::new(Distortion::new()),
            Self::Bitcrusher { .. } => Box::new(Bitcrusher::new()),
            Self::Delay { .. } => Box::new(Delay::new(channels, sample_rate)),
            Self::Limiter { .. } => Box::new(Limiter::new(channels, sample_rate)),
            Self::Reverb { .. } => Box::new(Reverb::new(channels, sample_rate)),
            Self::Chorus { .. } => Box::new(Chorus::new(channels, sample_rate)),
            Self::Flanger { .. } => Box::new(Flanger::new(channels, sample_rate)),
            #[cfg(feature = "convolution")]
            Self::ConvolutionReverb { .. } => {
                Box::new(ConvolutionReverb::new(_max_frames, channels))
            }
        };
        self.with_parameters(|values| {
            for (index, &value) in values.iter().enumerate() {
                let configured = effect.set_param(index, value.into());
                debug_assert!(configured);
            }
        });
        effect
    }

    /// Builds with an already buffered impulse response. A failed or missing
    /// IR leaves the returned convolution effect empty and therefore exactly
    /// pass-through while the caller receives the diagnostic to surface.
    #[cfg(feature = "convolution")]
    pub fn build_with_ir(
        &self,
        max_frames: usize,
        channels: usize,
        sample_rate: u32,
        impulse_response: Option<(&[f32], usize)>,
    ) -> (Box<dyn DspEffect>, Option<AudioError>) {
        let Self::ConvolutionReverb { ir, mix, gain_db } = self else {
            return (self.build(max_frames, channels, sample_rate), None);
        };

        let mut effect = ConvolutionReverb::new(max_frames, channels);
        let configured_mix = effect.set_param(ConvolutionReverb::MIX, (*mix).into());
        let configured_gain = effect.set_param(ConvolutionReverb::GAIN_DB, (*gain_db).into());
        debug_assert!(configured_mix && configured_gain);
        let error = match impulse_response {
            Some((samples, ir_channels)) => effect.set_impulse_response(samples, ir_channels).err(),
            None => Some(AudioError::Decode(format!(
                "convolution impulse response asset `{ir}` was not resolved"
            ))),
        };
        (Box::new(effect), error)
    }
}
