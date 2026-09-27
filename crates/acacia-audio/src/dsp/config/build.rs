use super::*;

impl DspEffectConfig {
    pub fn build(
        &self,
        _max_frames: usize,
        channels: usize,
        sample_rate: u32,
    ) -> Box<dyn DspEffect> {
        match self {
            Self::MultibandDynamics {
                low_crossover_hz,
                high_crossover_hz,
                bands,
            } => {
                let mut values = [0.0; 23];
                values[0] = *low_crossover_hz;
                values[1] = *high_crossover_hz;
                for (band, config) in bands.iter().enumerate() {
                    let base = 2 + band * 7;
                    values[base..base + 7].copy_from_slice(&config.values());
                }
                configured(MultibandDynamics::new(sample_rate), &values)
            }
            Self::PitchShift { semitones, mix } => {
                configured(PitchShift::new(channels), &[*semitones, *mix])
            }
            Self::Normalize {
                fade_ms,
                threshold,
                max_gain,
            } => configured(
                Normalize::new(sample_rate),
                &[*fade_ms, *threshold, *max_gain],
            ),
            Self::LowPass { cutoff, q } => configured(LowPass::new(sample_rate), &[*cutoff, *q]),
            Self::HighPass { cutoff, q } => configured(HighPass::new(sample_rate), &[*cutoff, *q]),
            Self::BandPass { cutoff, q } => configured(BandPass::new(sample_rate), &[*cutoff, *q]),
            Self::Notch { cutoff, q } => configured(Notch::new(sample_rate), &[*cutoff, *q]),
            Self::LowShelf { cutoff, gain_db } => {
                configured(LowShelf::new(sample_rate), &[*cutoff, *gain_db])
            }
            Self::HighShelf { cutoff, gain_db } => {
                configured(HighShelf::new(sample_rate), &[*cutoff, *gain_db])
            }
            Self::Peaking { cutoff, q, gain_db } => {
                configured(Peaking::new(sample_rate), &[*cutoff, *q, *gain_db])
            }
            Self::Gain { gain_db } => configured(Gain::new(), &[*gain_db]),
            Self::Pan { pan } => configured(Pan::new(), &[*pan]),
            Self::Delay {
                time_ms,
                feedback,
                mix,
            } => configured(
                Delay::new(channels, sample_rate),
                &[*time_ms, *feedback, *mix],
            ),
            Self::Compressor {
                threshold_db,
                ratio,
                attack_ms,
                release_ms,
                makeup_db,
            } => configured(
                Compressor::new(sample_rate),
                &[*threshold_db, *ratio, *attack_ms, *release_ms, *makeup_db],
            ),
            Self::Limiter {
                ceiling_db,
                lookahead_ms,
                release_ms,
            } => configured(
                Limiter::new(channels, sample_rate),
                &[*ceiling_db, *lookahead_ms, *release_ms],
            ),
            Self::Gate {
                threshold_db,
                attack_ms,
                release_ms,
                hold_ms,
            } => configured(
                Gate::new(sample_rate),
                &[*threshold_db, *attack_ms, *release_ms, *hold_ms],
            ),
            Self::Reverb {
                room_size,
                damping,
                pre_delay_ms,
                mix,
                decay_seconds,
            } => configured(
                Reverb::new(channels, sample_rate),
                &[*room_size, *damping, *pre_delay_ms, *mix, *decay_seconds],
            ),
            Self::Chorus {
                rate_hz,
                depth_ms,
                delay_ms,
                feedback,
                mix,
            } => configured(
                Chorus::new(channels, sample_rate),
                &[*rate_hz, *depth_ms, *delay_ms, *feedback, *mix],
            ),
            Self::Flanger {
                rate_hz,
                depth_ms,
                delay_ms,
                feedback,
                mix,
            } => configured(
                Flanger::new(channels, sample_rate),
                &[*rate_hz, *depth_ms, *delay_ms, *feedback, *mix],
            ),
            Self::Phaser {
                rate_hz,
                low_hz,
                high_hz,
                feedback,
                mix,
            } => configured(
                Phaser::new(sample_rate),
                &[*rate_hz, *low_hz, *high_hz, *feedback, *mix],
            ),
            Self::Tremolo { rate_hz, depth } => configured(Tremolo::new(), &[*rate_hz, *depth]),
            Self::Distortion {
                drive_db,
                mix,
                output_db,
            } => configured(Distortion::new(), &[*drive_db, *mix, *output_db]),
            Self::Bitcrusher {
                bits,
                downsample,
                mix,
            } => configured(Bitcrusher::new(), &[*bits, *downsample, *mix]),
            Self::Eq {
                low_frequency,
                low_q,
                low_gain_db,
                low_mid_frequency,
                low_mid_q,
                low_mid_gain_db,
                high_mid_frequency,
                high_mid_q,
                high_mid_gain_db,
                high_frequency,
                high_q,
                high_gain_db,
            } => configured(
                Eq::new(sample_rate),
                &[
                    *low_frequency,
                    *low_q,
                    *low_gain_db,
                    *low_mid_frequency,
                    *low_mid_q,
                    *low_mid_gain_db,
                    *high_mid_frequency,
                    *high_mid_q,
                    *high_mid_gain_db,
                    *high_frequency,
                    *high_q,
                    *high_gain_db,
                ],
            ),
            #[cfg(feature = "convolution")]
            Self::ConvolutionReverb { mix, gain_db, .. } => configured(
                ConvolutionReverb::new(_max_frames, channels),
                &[*mix, *gain_db],
            ),
        }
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
        let configured_mix = effect.set_param(ConvolutionReverb::MIX, *mix);
        let configured_gain = effect.set_param(ConvolutionReverb::GAIN_DB, *gain_db);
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
