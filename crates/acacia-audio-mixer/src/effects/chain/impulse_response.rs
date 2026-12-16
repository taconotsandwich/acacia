use acacia_audio_core::{AudioClip, AudioError, RenderLimits};
use acacia_audio_effects::effects::AudioEffectConfig;

use super::PreparedEffect;
use super::preparation::PreparedEffectInternal;

pub fn prepare_impulse_clip(
    config: &AudioEffectConfig,
    clip: &AudioClip,
    limits: RenderLimits,
    rate: u32,
    layout: &acacia_audio_core::AudioSpeakerLayout,
    memory: &acacia_audio_core::AudioMemory,
) -> Result<PreparedEffect, AudioError> {
    acacia_audio_effects::effects::impulse_response::prepare_impulse_response(
        config,
        clip,
        limits,
        rate,
        layout,
        memory,
        |effect, samples, channels| {
            PreparedEffect::configured(effect, config, limits, rate, memory)?.with_impulse(samples, channels)
        },
    )
}
