//! Serializable effect descriptions and their game-thread constructors.

use serde::{Deserialize, Serialize};

#[cfg(feature = "convolution")]
use super::ConvolutionReverb;
use super::{
    AudioEffectKind, AudioEffectProcessor, BandPass, Bitcrusher, Chorus, Compressor, Delay, Distortion,
    DynamicsBandConfig, Eq, Flanger, Gain, Gate, Harmonizer, HighPass, HighShelf, Limiter, LowPass, LowShelf,
    MultibandDynamics, Normalize, Notch, Pan, Peaking, Phaser, PitchShift, Reverb, Tremolo,
};

mod defaults;
use defaults::*;
mod build;
mod construct;

pub(crate) mod parameters;

/// Construction-time descriptions for the effects implemented in this lane.
/// Every numeric parameter may be omitted when deserializing and then takes
/// its parameter table's default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum AudioEffectConfig {
    MultibandDynamics {
        #[serde(default = "multiband_low_crossover_default")]
        low_crossover_hz: f32,
        #[serde(default = "multiband_high_crossover_default")]
        high_crossover_hz: f32,
        #[serde(default)]
        bands: [DynamicsBandConfig; 3],
        #[serde(default)]
        lookahead_ms: f32,
        #[serde(default)]
        sidechain: Option<acacia_audio_core::AudioBusId>,
        #[serde(
            default = "multiband_top_crossover_default",
            skip_serializing_if = "multiband_top_crossover_is_default"
        )]
        top_crossover_hz: f32,
        /// The fourth band. Present means fully mixed in; absent means the
        /// three-band signal path.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        top_band: Option<DynamicsBandConfig>,
    },
    LowPass {
        #[serde(default = "low_pass_cutoff_default")]
        cutoff: f32,
        #[serde(default = "low_pass_q_default")]
        q: f32,
    },
    HighPass {
        #[serde(default = "high_pass_cutoff_default")]
        cutoff: f32,
        #[serde(default = "high_pass_q_default")]
        q: f32,
    },
    BandPass {
        #[serde(default = "band_pass_cutoff_default")]
        cutoff: f32,
        #[serde(default = "band_pass_q_default")]
        q: f32,
    },
    Notch {
        #[serde(default = "notch_cutoff_default")]
        cutoff: f32,
        #[serde(default = "notch_q_default")]
        q: f32,
    },
    LowShelf {
        #[serde(default = "low_shelf_cutoff_default")]
        cutoff: f32,
        #[serde(default = "low_shelf_gain_default")]
        gain_db: f32,
    },
    HighShelf {
        #[serde(default = "high_shelf_cutoff_default")]
        cutoff: f32,
        #[serde(default = "high_shelf_gain_default")]
        gain_db: f32,
    },
    Peaking {
        #[serde(default = "peaking_cutoff_default")]
        cutoff: f32,
        #[serde(default = "peaking_q_default")]
        q: f32,
        #[serde(default = "peaking_gain_default")]
        gain_db: f32,
    },
    Gain {
        #[serde(default = "gain_db_default")]
        gain_db: f32,
    },
    Pan {
        #[serde(default = "pan_default")]
        pan: f32,
    },
    Delay {
        #[serde(default = "delay_time_default")]
        time_ms: f32,
        #[serde(default = "delay_feedback_default")]
        feedback: f32,
        #[serde(default = "delay_mix_default")]
        mix: f32,
    },
    Compressor {
        #[serde(default = "compressor_threshold_default")]
        threshold_db: f32,
        #[serde(default = "compressor_ratio_default")]
        ratio: f32,
        #[serde(default = "compressor_attack_default")]
        attack_ms: f32,
        #[serde(default = "compressor_release_default")]
        release_ms: f32,
        #[serde(default = "compressor_makeup_default")]
        makeup_db: f32,
    },
    Limiter {
        #[serde(default = "limiter_ceiling_default")]
        ceiling_db: f32,
        #[serde(default = "limiter_lookahead_default")]
        lookahead_ms: f32,
        #[serde(default = "limiter_release_default")]
        release_ms: f32,
    },
    Gate {
        #[serde(default = "gate_threshold_default")]
        threshold_db: f32,
        #[serde(default = "gate_attack_default")]
        attack_ms: f32,
        #[serde(default = "gate_release_default")]
        release_ms: f32,
        #[serde(default = "gate_hold_default")]
        hold_ms: f32,
    },
    Reverb {
        #[serde(default = "reverb_room_size_default")]
        room_size: f32,
        #[serde(default = "reverb_damping_default")]
        damping: f32,
        #[serde(default = "reverb_pre_delay_default")]
        pre_delay_ms: f32,
        #[serde(default = "reverb_mix_default")]
        mix: f32,
        #[serde(default = "reverb_decay_default")]
        decay_seconds: f32,
    },
    Chorus {
        #[serde(default = "chorus_rate_hz_default")]
        rate_hz: f32,
        #[serde(default = "chorus_depth_ms_default")]
        depth_ms: f32,
        #[serde(default = "chorus_delay_ms_default")]
        delay_ms: f32,
        #[serde(default = "chorus_feedback_default")]
        feedback: f32,
        #[serde(default = "chorus_mix_default")]
        mix: f32,
    },
    Flanger {
        #[serde(default = "flanger_rate_hz_default")]
        rate_hz: f32,
        #[serde(default = "flanger_depth_ms_default")]
        depth_ms: f32,
        #[serde(default = "flanger_delay_ms_default")]
        delay_ms: f32,
        #[serde(default = "flanger_feedback_default")]
        feedback: f32,
        #[serde(default = "flanger_mix_default")]
        mix: f32,
    },
    Phaser {
        #[serde(default = "phaser_rate_hz_default")]
        rate_hz: f32,
        #[serde(default = "phaser_low_hz_default")]
        low_hz: f32,
        #[serde(default = "phaser_high_hz_default")]
        high_hz: f32,
        #[serde(default = "phaser_feedback_default")]
        feedback: f32,
        #[serde(default = "phaser_mix_default")]
        mix: f32,
    },
    Tremolo {
        #[serde(default = "tremolo_rate_hz_default")]
        rate_hz: f32,
        #[serde(default = "tremolo_depth_default")]
        depth: f32,
    },
    Distortion {
        #[serde(default = "distortion_drive_db_default")]
        drive_db: f32,
        #[serde(default = "distortion_mix_default")]
        mix: f32,
        #[serde(default = "distortion_output_db_default")]
        output_db: f32,
    },
    Bitcrusher {
        #[serde(default = "bitcrusher_bits_default")]
        bits: f32,
        #[serde(default = "bitcrusher_downsample_default")]
        downsample: f32,
        #[serde(default = "bitcrusher_mix_default")]
        mix: f32,
    },
    Eq {
        #[serde(default = "eq_low_frequency_default")]
        low_frequency: f32,
        #[serde(default = "eq_low_q_default")]
        low_q: f32,
        #[serde(default = "eq_low_gain_db_default")]
        low_gain_db: f32,
        #[serde(default = "eq_low_mid_frequency_default")]
        low_mid_frequency: f32,
        #[serde(default = "eq_low_mid_q_default")]
        low_mid_q: f32,
        #[serde(default = "eq_low_mid_gain_db_default")]
        low_mid_gain_db: f32,
        #[serde(default = "eq_high_mid_frequency_default")]
        high_mid_frequency: f32,
        #[serde(default = "eq_high_mid_q_default")]
        high_mid_q: f32,
        #[serde(default = "eq_high_mid_gain_db_default")]
        high_mid_gain_db: f32,
        #[serde(default = "eq_high_frequency_default")]
        high_frequency: f32,
        #[serde(default = "eq_high_q_default")]
        high_q: f32,
        #[serde(default = "eq_high_gain_db_default")]
        high_gain_db: f32,
        #[serde(
            default = "eq_sub_frequency_default",
            skip_serializing_if = "eq_is_default::<{ Eq::SUB_FREQUENCY }>"
        )]
        sub_frequency: f32,
        #[serde(default = "eq_sub_q_default", skip_serializing_if = "eq_is_default::<{ Eq::SUB_Q }>")]
        sub_q: f32,
        #[serde(
            default = "eq_sub_gain_db_default",
            skip_serializing_if = "eq_is_default::<{ Eq::SUB_GAIN_DB }>"
        )]
        sub_gain_db: f32,
        #[serde(
            default = "eq_air_frequency_default",
            skip_serializing_if = "eq_is_default::<{ Eq::AIR_FREQUENCY }>"
        )]
        air_frequency: f32,
        #[serde(default = "eq_air_q_default", skip_serializing_if = "eq_is_default::<{ Eq::AIR_Q }>")]
        air_q: f32,
        #[serde(
            default = "eq_air_gain_db_default",
            skip_serializing_if = "eq_is_default::<{ Eq::AIR_GAIN_DB }>"
        )]
        air_gain_db: f32,
    },
    #[cfg(feature = "convolution")]
    ConvolutionReverb {
        ir: String,
        #[serde(default = "convolution_mix_default")]
        mix: f32,
        #[serde(default = "convolution_gain_default")]
        gain_db: f32,
    },
    PitchShift {
        #[serde(default = "pitch_semitones_default")]
        semitones: f32,
        #[serde(default = "pitch_mix_default")]
        mix: f32,
    },
    Harmonizer {
        #[serde(default = "harmonizer_voice_1_semitones_default")]
        voice_1_semitones: f32,
        #[serde(default = "harmonizer_voice_1_level_default")]
        voice_1_level: f32,
        #[serde(default = "harmonizer_voice_2_semitones_default")]
        voice_2_semitones: f32,
        #[serde(default = "harmonizer_voice_2_level_default")]
        voice_2_level: f32,
        #[serde(default = "harmonizer_mix_default")]
        mix: f32,
    },
    Normalize {
        #[serde(default = "normalize_fade_ms_default")]
        fade_ms: f32,
        #[serde(default = "normalize_threshold_default")]
        threshold: f32,
        #[serde(default = "normalize_max_gain_default")]
        max_gain: f32,
    },
}

impl AudioEffectConfig {
    pub const fn sidechain(&self) -> Option<acacia_audio_core::AudioBusId> {
        match self {
            Self::MultibandDynamics { sidechain, .. } => *sidechain,
            _ => None,
        }
    }

    pub const fn kind(&self) -> AudioEffectKind {
        match self {
            Self::MultibandDynamics { .. } => AudioEffectKind::MultibandDynamics,
            Self::LowPass { .. } => AudioEffectKind::LowPass,
            Self::HighPass { .. } => AudioEffectKind::HighPass,
            Self::BandPass { .. } => AudioEffectKind::BandPass,
            Self::Notch { .. } => AudioEffectKind::Notch,
            Self::LowShelf { .. } => AudioEffectKind::LowShelf,
            Self::HighShelf { .. } => AudioEffectKind::HighShelf,
            Self::Peaking { .. } => AudioEffectKind::Peaking,
            Self::Gain { .. } => AudioEffectKind::Gain,
            Self::Pan { .. } => AudioEffectKind::Pan,
            Self::Delay { .. } => AudioEffectKind::Delay,
            Self::Compressor { .. } => AudioEffectKind::Compressor,
            Self::Limiter { .. } => AudioEffectKind::Limiter,
            Self::Gate { .. } => AudioEffectKind::Gate,
            Self::Reverb { .. } => AudioEffectKind::Reverb,
            Self::PitchShift { .. } => AudioEffectKind::PitchShift,
            Self::Harmonizer { .. } => AudioEffectKind::Harmonizer,
            Self::Normalize { .. } => AudioEffectKind::Normalize,
            Self::Chorus { .. } => AudioEffectKind::Chorus,
            Self::Flanger { .. } => AudioEffectKind::Flanger,
            Self::Phaser { .. } => AudioEffectKind::Phaser,
            Self::Tremolo { .. } => AudioEffectKind::Tremolo,
            Self::Distortion { .. } => AudioEffectKind::Distortion,
            Self::Bitcrusher { .. } => AudioEffectKind::Bitcrusher,
            Self::Eq { .. } => AudioEffectKind::Eq,
            #[cfg(feature = "convolution")]
            Self::ConvolutionReverb { .. } => AudioEffectKind::ConvolutionReverb,
        }
    }
}

#[cfg(test)]
#[path = "../tests/effects/config/mod.rs"]
mod tests;
