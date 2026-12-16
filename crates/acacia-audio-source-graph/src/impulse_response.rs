#[cfg(feature = "convolution")]
pub fn prepare_impulse_effect(
    config: &acacia_audio_effects::effects::AudioEffectConfig,
    clip: &acacia_audio_core::AudioClip,
    limits: acacia_audio_core::RenderLimits,
    rate: u32,
    layout: &acacia_audio_core::AudioSpeakerLayout,
    memory: &acacia_audio_core::AudioMemory,
) -> Result<Box<dyn acacia_audio_effects::effects::AudioEffectProcessor>, acacia_audio_core::AudioError> {
    acacia_audio_effects::effects::impulse_response::prepare_impulse_response(
        config,
        clip,
        limits,
        rate,
        layout,
        memory,
        |effect, _, _| Ok(effect),
    )
}
