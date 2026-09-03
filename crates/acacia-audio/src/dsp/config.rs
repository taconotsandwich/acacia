//! Serializable effect descriptions and their game-thread constructors.

use serde::{Deserialize, Serialize};

#[cfg(feature = "convolution")]
use crate::AudioError;

#[cfg(feature = "convolution")]
use super::ConvolutionReverb;
use super::{
    BandPass, Compressor, Delay, DspEffect, DspEffectKind, Gain, Gate, HighPass, HighShelf,
    Limiter, LowPass, LowShelf, Notch, Pan, Peaking, Reverb,
};

fn low_pass_cutoff_default() -> f32 {
    LowPass::PARAMS[LowPass::CUTOFF].default
}

fn high_pass_cutoff_default() -> f32 {
    HighPass::PARAMS[HighPass::CUTOFF].default
}

fn band_pass_cutoff_default() -> f32 {
    BandPass::PARAMS[BandPass::CUTOFF].default
}

fn notch_cutoff_default() -> f32 {
    Notch::PARAMS[Notch::CUTOFF].default
}

fn low_shelf_cutoff_default() -> f32 {
    LowShelf::PARAMS[LowShelf::CUTOFF].default
}

fn high_shelf_cutoff_default() -> f32 {
    HighShelf::PARAMS[HighShelf::CUTOFF].default
}

fn peaking_cutoff_default() -> f32 {
    Peaking::PARAMS[Peaking::CUTOFF].default
}

fn low_pass_q_default() -> f32 {
    LowPass::PARAMS[LowPass::Q].default
}

fn high_pass_q_default() -> f32 {
    HighPass::PARAMS[HighPass::Q].default
}

fn band_pass_q_default() -> f32 {
    BandPass::PARAMS[BandPass::Q].default
}

fn notch_q_default() -> f32 {
    Notch::PARAMS[Notch::Q].default
}

fn peaking_q_default() -> f32 {
    Peaking::PARAMS[Peaking::Q].default
}

fn gain_db_default() -> f32 {
    Gain::PARAMS[Gain::GAIN_DB].default
}

fn low_shelf_gain_default() -> f32 {
    LowShelf::PARAMS[LowShelf::GAIN_DB].default
}

fn high_shelf_gain_default() -> f32 {
    HighShelf::PARAMS[HighShelf::GAIN_DB].default
}

fn peaking_gain_default() -> f32 {
    Peaking::PARAMS[Peaking::GAIN_DB].default
}

fn pan_default() -> f32 {
    Pan::PARAMS[Pan::PAN].default
}

fn delay_time_default() -> f32 {
    Delay::PARAMS[Delay::TIME_MS].default
}

fn delay_feedback_default() -> f32 {
    Delay::PARAMS[Delay::FEEDBACK].default
}

fn delay_mix_default() -> f32 {
    Delay::PARAMS[Delay::MIX].default
}

fn compressor_threshold_default() -> f32 {
    Compressor::PARAMS[Compressor::THRESHOLD_DB].default
}

fn compressor_ratio_default() -> f32 {
    Compressor::PARAMS[Compressor::RATIO].default
}

fn compressor_attack_default() -> f32 {
    Compressor::PARAMS[Compressor::ATTACK_MS].default
}

fn compressor_release_default() -> f32 {
    Compressor::PARAMS[Compressor::RELEASE_MS].default
}

fn compressor_makeup_default() -> f32 {
    Compressor::PARAMS[Compressor::MAKEUP_DB].default
}

fn limiter_ceiling_default() -> f32 {
    Limiter::PARAMS[Limiter::CEILING_DB].default
}

fn limiter_lookahead_default() -> f32 {
    Limiter::PARAMS[Limiter::LOOKAHEAD_MS].default
}

fn limiter_release_default() -> f32 {
    Limiter::PARAMS[Limiter::RELEASE_MS].default
}

fn gate_threshold_default() -> f32 {
    Gate::PARAMS[Gate::THRESHOLD_DB].default
}

fn gate_attack_default() -> f32 {
    Gate::PARAMS[Gate::ATTACK_MS].default
}

fn gate_release_default() -> f32 {
    Gate::PARAMS[Gate::RELEASE_MS].default
}

fn gate_hold_default() -> f32 {
    Gate::PARAMS[Gate::HOLD_MS].default
}

fn reverb_room_size_default() -> f32 {
    Reverb::PARAMS[Reverb::ROOM_SIZE].default
}

fn reverb_damping_default() -> f32 {
    Reverb::PARAMS[Reverb::DAMPING].default
}

fn reverb_pre_delay_default() -> f32 {
    Reverb::PARAMS[Reverb::PRE_DELAY_MS].default
}

fn reverb_mix_default() -> f32 {
    Reverb::PARAMS[Reverb::MIX].default
}

fn reverb_decay_default() -> f32 {
    Reverb::PARAMS[Reverb::DECAY_SECONDS].default
}

#[cfg(feature = "convolution")]
fn convolution_mix_default() -> f32 {
    ConvolutionReverb::PARAMS[ConvolutionReverb::MIX].default
}

#[cfg(feature = "convolution")]
fn convolution_gain_default() -> f32 {
    ConvolutionReverb::PARAMS[ConvolutionReverb::GAIN_DB].default
}

fn configured<E: DspEffect>(mut effect: E, values: &[f32]) -> Box<dyn DspEffect> {
    for (index, value) in values.iter().copied().enumerate() {
        let configured = effect.set_param(index, value);
        debug_assert!(configured);
    }
    Box::new(effect)
}

/// Construction-time descriptions for the effects implemented in this lane.
/// Every numeric parameter may be omitted when deserializing and then takes
/// its parameter table's default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum DspEffectConfig {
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
    #[cfg(feature = "convolution")]
    ConvolutionReverb {
        ir: String,
        #[serde(default = "convolution_mix_default")]
        mix: f32,
        #[serde(default = "convolution_gain_default")]
        gain_db: f32,
    },
}

impl DspEffectConfig {
    pub const fn kind(&self) -> DspEffectKind {
        match self {
            Self::LowPass { .. } => DspEffectKind::LowPass,
            Self::HighPass { .. } => DspEffectKind::HighPass,
            Self::BandPass { .. } => DspEffectKind::BandPass,
            Self::Notch { .. } => DspEffectKind::Notch,
            Self::LowShelf { .. } => DspEffectKind::LowShelf,
            Self::HighShelf { .. } => DspEffectKind::HighShelf,
            Self::Peaking { .. } => DspEffectKind::Peaking,
            Self::Gain { .. } => DspEffectKind::Gain,
            Self::Pan { .. } => DspEffectKind::Pan,
            Self::Delay { .. } => DspEffectKind::Delay,
            Self::Compressor { .. } => DspEffectKind::Compressor,
            Self::Limiter { .. } => DspEffectKind::Limiter,
            Self::Gate { .. } => DspEffectKind::Gate,
            Self::Reverb { .. } => DspEffectKind::Reverb,
            #[cfg(feature = "convolution")]
            Self::ConvolutionReverb { .. } => DspEffectKind::ConvolutionReverb,
        }
    }

    pub fn build(
        &self,
        _max_frames: usize,
        channels: usize,
        sample_rate: u32,
    ) -> Box<dyn DspEffect> {
        match self {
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

#[cfg(test)]
#[path = "../tests/dsp/config/mod.rs"]
mod tests;
