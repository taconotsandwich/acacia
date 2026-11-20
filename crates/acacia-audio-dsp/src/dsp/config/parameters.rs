use super::*;

impl DspEffectConfig {}

pub trait DspEffectConfigInternal: Sized {
    fn with_parameters<T>(&self, visit: impl FnOnce(&[f32]) -> T) -> T;
}

impl DspEffectConfigInternal for DspEffectConfig {
    fn with_parameters<T>(&self, visit: impl FnOnce(&[f32]) -> T) -> T {
        match self {
            Self::MultibandDynamics {
                low_crossover_hz,
                high_crossover_hz,
                bands,
                lookahead_ms,
                top_crossover_hz,
                top_band,
                ..
            } => {
                let mut values = [0.0; 33];
                values[23] = *lookahead_ms;
                values[0] = *low_crossover_hz;
                values[1] = *high_crossover_hz;
                for (band, config) in bands.iter().enumerate() {
                    let base = 2 + band * 7;
                    values[base..base + 7].copy_from_slice(&config.values());
                }
                values[MultibandDynamics::TOP_CROSSOVER_HZ] = *top_crossover_hz;
                values[MultibandDynamics::TOP_UPPER_THRESHOLD_DB..MultibandDynamics::TOP_MIX]
                    .copy_from_slice(&top_band.unwrap_or_default().values());
                values[MultibandDynamics::TOP_MIX] = if top_band.is_some() { 1.0 } else { 0.0 };
                visit(&values)
            }
            Self::PitchShift { semitones, mix } => visit(&[*semitones, *mix]),
            Self::Harmonizer {
                voice_1_semitones,
                voice_1_level,
                voice_2_semitones,
                voice_2_level,
                mix,
            } => visit(&[
                *voice_1_semitones,
                *voice_1_level,
                *voice_2_semitones,
                *voice_2_level,
                *mix,
            ]),
            Self::Normalize {
                fade_ms,
                threshold,
                max_gain,
            } => visit(&[*fade_ms, *threshold, *max_gain]),
            Self::LowPass { cutoff, q } => visit(&[*cutoff, *q]),
            Self::HighPass { cutoff, q } => visit(&[*cutoff, *q]),
            Self::BandPass { cutoff, q } => visit(&[*cutoff, *q]),
            Self::Notch { cutoff, q } => visit(&[*cutoff, *q]),
            Self::LowShelf { cutoff, gain_db } => visit(&[*cutoff, *gain_db]),
            Self::HighShelf { cutoff, gain_db } => visit(&[*cutoff, *gain_db]),
            Self::Peaking { cutoff, q, gain_db } => visit(&[*cutoff, *q, *gain_db]),
            Self::Gain { gain_db } => visit(&[*gain_db]),
            Self::Pan { pan } => visit(&[*pan]),
            Self::Delay {
                time_ms,
                feedback,
                mix,
            } => visit(&[*time_ms, *feedback, *mix]),
            Self::Compressor {
                threshold_db,
                ratio,
                attack_ms,
                release_ms,
                makeup_db,
            } => visit(&[*threshold_db, *ratio, *attack_ms, *release_ms, *makeup_db]),
            Self::Limiter {
                ceiling_db,
                lookahead_ms,
                release_ms,
            } => visit(&[*ceiling_db, *lookahead_ms, *release_ms]),
            Self::Gate {
                threshold_db,
                attack_ms,
                release_ms,
                hold_ms,
            } => visit(&[*threshold_db, *attack_ms, *release_ms, *hold_ms]),
            Self::Reverb {
                room_size,
                damping,
                pre_delay_ms,
                mix,
                decay_seconds,
            } => visit(&[*room_size, *damping, *pre_delay_ms, *mix, *decay_seconds]),
            Self::Chorus {
                rate_hz,
                depth_ms,
                delay_ms,
                feedback,
                mix,
            } => visit(&[*rate_hz, *depth_ms, *delay_ms, *feedback, *mix]),
            Self::Flanger {
                rate_hz,
                depth_ms,
                delay_ms,
                feedback,
                mix,
            } => visit(&[*rate_hz, *depth_ms, *delay_ms, *feedback, *mix]),
            Self::Phaser {
                rate_hz,
                low_hz,
                high_hz,
                feedback,
                mix,
            } => visit(&[*rate_hz, *low_hz, *high_hz, *feedback, *mix]),
            Self::Tremolo { rate_hz, depth } => visit(&[*rate_hz, *depth]),
            Self::Distortion {
                drive_db,
                mix,
                output_db,
            } => visit(&[*drive_db, *mix, *output_db]),
            Self::Bitcrusher {
                bits,
                downsample,
                mix,
            } => visit(&[*bits, *downsample, *mix]),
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
                sub_frequency,
                sub_q,
                sub_gain_db,
                air_frequency,
                air_q,
                air_gain_db,
            } => visit(&[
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
                *sub_frequency,
                *sub_q,
                *sub_gain_db,
                *air_frequency,
                *air_q,
                *air_gain_db,
            ]),
            #[cfg(feature = "convolution")]
            Self::ConvolutionReverb { mix, gain_db, .. } => visit(&[*mix, *gain_db]),
        }
    }
}
