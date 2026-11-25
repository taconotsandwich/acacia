use super::BorrowedSpatialVoice;
use acacia_audio_core::{AudioError, AudioMemory, VoiceId};
use acacia_audio_mixer::AudioConfig;
use acacia_audio_mixer::mixer::MixerEngine;
use acacia_audio_spatial::Spatializer;

#[test]
fn spatial_rate_change_budget_refusal_preserves_live_renderer_and_format() {
    let memory = AudioMemory::default();
    let config = AudioConfig {
        physical_voices: 1,
        virtual_voices: 4,
        spatializer: Spatializer::Panning,
        ..Default::default()
    };
    let mut engine =
        MixerEngine::new_with_diagnostics(&config, Default::default(), &memory).unwrap();
    engine.spatial_voices[0].bind(VoiceId(17));
    engine.spatial_voices[0].listeners[0]
        .renderer
        .set_direction(0.7, 0.2);
    let before = serde_json::to_vec(
        &BorrowedSpatialVoice::capture(&engine.spatial_voices[0], config.sample_rate).unwrap(),
    )
    .unwrap();
    let reserved = memory.usage(None).reserved_bytes;
    memory.set_limit(None, reserved).unwrap();
    let next_rate = if config.sample_rate == 44100 {
        48000
    } else {
        44100
    };
    assert!(matches!(
        engine.prepare_render(engine.render_limits, next_rate),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(engine.output_sample_rate, config.sample_rate);
    assert_eq!(memory.usage(None).reserved_bytes, reserved);
    assert_eq!(
        serde_json::to_vec(
            &BorrowedSpatialVoice::capture(&engine.spatial_voices[0], config.sample_rate).unwrap()
        )
        .unwrap(),
        before
    );
    memory.set_limit(None, u64::MAX).unwrap();
    engine
        .prepare_render(engine.render_limits, next_rate)
        .unwrap();
    assert_eq!(engine.output_sample_rate, next_rate);
    assert!(engine.spatial_voices[0].voice.is_none());
}
