use super::*;

impl AudioEffectConfig {
    pub fn for_kind(kind: AudioEffectKind) -> Result<Self, acacia_audio_core::AudioError> {
        Ok(match kind {
            AudioEffectKind::MultibandDynamics => Self::MultibandDynamics {
                low_crossover_hz: multiband_low_crossover_default(),
                high_crossover_hz: multiband_high_crossover_default(),
                bands: [DynamicsBandConfig::default(); 3],
                lookahead_ms: 0.0,
                sidechain: None,
                top_crossover_hz: multiband_top_crossover_default(),
                top_band: None,
            },
            AudioEffectKind::LowPass => Self::LowPass {
                cutoff: low_pass_cutoff_default(),
                q: low_pass_q_default(),
            },
            AudioEffectKind::HighPass => Self::HighPass {
                cutoff: high_pass_cutoff_default(),
                q: high_pass_q_default(),
            },
            AudioEffectKind::BandPass => Self::BandPass {
                cutoff: band_pass_cutoff_default(),
                q: band_pass_q_default(),
            },
            AudioEffectKind::Notch => Self::Notch {
                cutoff: notch_cutoff_default(),
                q: notch_q_default(),
            },
            AudioEffectKind::LowShelf => Self::LowShelf {
                cutoff: low_shelf_cutoff_default(),
                gain_db: low_shelf_gain_default(),
            },
            AudioEffectKind::HighShelf => Self::HighShelf {
                cutoff: high_shelf_cutoff_default(),
                gain_db: high_shelf_gain_default(),
            },
            AudioEffectKind::Peaking => Self::Peaking {
                cutoff: peaking_cutoff_default(),
                q: peaking_q_default(),
                gain_db: peaking_gain_default(),
            },
            AudioEffectKind::Gain => Self::Gain {
                gain_db: gain_db_default(),
            },
            AudioEffectKind::Pan => Self::Pan { pan: pan_default() },
            AudioEffectKind::Delay => Self::Delay {
                time_ms: delay_time_default(),
                feedback: delay_feedback_default(),
                mix: delay_mix_default(),
            },
            AudioEffectKind::Compressor => Self::Compressor {
                threshold_db: compressor_threshold_default(),
                ratio: compressor_ratio_default(),
                attack_ms: compressor_attack_default(),
                release_ms: compressor_release_default(),
                makeup_db: compressor_makeup_default(),
            },
            AudioEffectKind::Limiter => Self::Limiter {
                ceiling_db: limiter_ceiling_default(),
                lookahead_ms: limiter_lookahead_default(),
                release_ms: limiter_release_default(),
            },
            AudioEffectKind::Gate => Self::Gate {
                threshold_db: gate_threshold_default(),
                attack_ms: gate_attack_default(),
                release_ms: gate_release_default(),
                hold_ms: gate_hold_default(),
            },
            AudioEffectKind::Reverb => Self::Reverb {
                room_size: reverb_room_size_default(),
                damping: reverb_damping_default(),
                pre_delay_ms: reverb_pre_delay_default(),
                mix: reverb_mix_default(),
                decay_seconds: reverb_decay_default(),
            },
            #[cfg(feature = "convolution")]
            AudioEffectKind::ConvolutionReverb => Self::ConvolutionReverb {
                ir: String::new(),
                mix: convolution_mix_default(),
                gain_db: convolution_gain_default(),
            },
            #[cfg(not(feature = "convolution"))]
            AudioEffectKind::ConvolutionReverb => {
                return Err(acacia_audio_core::AudioError::UnsupportedFormat(
                    "convolution support is disabled".into(),
                ));
            }
            AudioEffectKind::Eq => Self::Eq {
                low_frequency: eq_low_frequency_default(),
                low_q: eq_low_q_default(),
                low_gain_db: eq_low_gain_db_default(),
                low_mid_frequency: eq_low_mid_frequency_default(),
                low_mid_q: eq_low_mid_q_default(),
                low_mid_gain_db: eq_low_mid_gain_db_default(),
                high_mid_frequency: eq_high_mid_frequency_default(),
                high_mid_q: eq_high_mid_q_default(),
                high_mid_gain_db: eq_high_mid_gain_db_default(),
                high_frequency: eq_high_frequency_default(),
                high_q: eq_high_q_default(),
                high_gain_db: eq_high_gain_db_default(),
                sub_frequency: eq_sub_frequency_default(),
                sub_q: eq_sub_q_default(),
                sub_gain_db: eq_sub_gain_db_default(),
                air_frequency: eq_air_frequency_default(),
                air_q: eq_air_q_default(),
                air_gain_db: eq_air_gain_db_default(),
            },
            AudioEffectKind::Chorus => Self::Chorus {
                rate_hz: chorus_rate_hz_default(),
                depth_ms: chorus_depth_ms_default(),
                delay_ms: chorus_delay_ms_default(),
                feedback: chorus_feedback_default(),
                mix: chorus_mix_default(),
            },
            AudioEffectKind::Flanger => Self::Flanger {
                rate_hz: flanger_rate_hz_default(),
                depth_ms: flanger_depth_ms_default(),
                delay_ms: flanger_delay_ms_default(),
                feedback: flanger_feedback_default(),
                mix: flanger_mix_default(),
            },
            AudioEffectKind::Phaser => Self::Phaser {
                rate_hz: phaser_rate_hz_default(),
                low_hz: phaser_low_hz_default(),
                high_hz: phaser_high_hz_default(),
                feedback: phaser_feedback_default(),
                mix: phaser_mix_default(),
            },
            AudioEffectKind::Tremolo => Self::Tremolo {
                rate_hz: tremolo_rate_hz_default(),
                depth: tremolo_depth_default(),
            },
            AudioEffectKind::Distortion => Self::Distortion {
                drive_db: distortion_drive_db_default(),
                mix: distortion_mix_default(),
                output_db: distortion_output_db_default(),
            },
            AudioEffectKind::Bitcrusher => Self::Bitcrusher {
                bits: bitcrusher_bits_default(),
                downsample: bitcrusher_downsample_default(),
                mix: bitcrusher_mix_default(),
            },
            AudioEffectKind::PitchShift => Self::PitchShift {
                semitones: pitch_semitones_default(),
                mix: pitch_mix_default(),
            },
            AudioEffectKind::Harmonizer => Self::Harmonizer {
                voice_1_semitones: harmonizer_voice_1_semitones_default(),
                voice_1_level: harmonizer_voice_1_level_default(),
                voice_2_semitones: harmonizer_voice_2_semitones_default(),
                voice_2_level: harmonizer_voice_2_level_default(),
                mix: harmonizer_mix_default(),
            },
            AudioEffectKind::Normalize => Self::Normalize {
                fade_ms: normalize_fade_ms_default(),
                threshold: normalize_threshold_default(),
                max_gain: normalize_max_gain_default(),
            },
            AudioEffectKind::Custom => {
                return Err(acacia_audio_core::AudioError::InvalidParameter {
                    name: "effect kind",
                    reason: "custom effects are inserted from Rust",
                });
            }
        })
    }
}
