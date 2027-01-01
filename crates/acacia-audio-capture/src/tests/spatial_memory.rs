use super::BorrowedSpatialVoice;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioError, AudioMemory, AudioVoiceId};
use acacia_audio_mixer::AudioMixerSettings;
use acacia_audio_mixer::mixer::MixerEngine;
use acacia_audio_spatial::BuiltInSpatializer;

#[test]
fn spatial_rate_change_budget_refusal_preserves_live_renderer_and_format() {
    let memory = AudioMemory::default();
    let config = AudioMixerSettings {
        physical_voices: 1,
        virtual_voices: 4,
        spatializer: BuiltInSpatializer::Panning.into(),
        ..Default::default()
    };
    let mut engine = MixerEngine::new_with_diagnostics(&config, Default::default(), &memory).unwrap();
    engine.spatial_voices[0].bind(AudioVoiceId::from_raw(17));
    engine.spatial_voices[0].listeners[0].renderer.set_direction(0.7, 0.2);
    let before =
        serde_json::to_vec(&BorrowedSpatialVoice::capture(&engine.spatial_voices[0], config.sample_rate).unwrap())
            .unwrap();
    let reserved = memory.usage(None).reserved_bytes;
    memory.set_limit(None, reserved).unwrap();
    let next_rate = if config.sample_rate == 44100 { 48000 } else { 44100 };
    assert!(matches!(
        engine.prepare_render(engine.render_limits, next_rate),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert_eq!(engine.output_sample_rate, config.sample_rate);
    assert_eq!(memory.usage(None).reserved_bytes, reserved);
    assert_eq!(
        serde_json::to_vec(&BorrowedSpatialVoice::capture(&engine.spatial_voices[0], config.sample_rate).unwrap())
            .unwrap(),
        before
    );
    memory.set_limit(None, u64::MAX).unwrap();
    engine.prepare_render(engine.render_limits, next_rate).unwrap();
    assert_eq!(engine.output_sample_rate, next_rate);
    assert!(engine.spatial_voices[0].voice.is_none());
}

#[test]
fn a_spatial_voice_restores_only_unit_listener_directions() {
    let memory = AudioMemory::default();
    let config = AudioMixerSettings {
        physical_voices: 1,
        virtual_voices: 4,
        spatializer: BuiltInSpatializer::Panning.into(),
        ..Default::default()
    };
    let mut engine = MixerEngine::new_with_diagnostics(&config, Default::default(), &memory).unwrap();
    engine.spatial_voices[0].bind(AudioVoiceId::from_raw(17));
    let captured =
        serde_json::to_vec(&BorrowedSpatialVoice::capture(&engine.spatial_voices[0], config.sample_rate).unwrap())
            .unwrap();
    let restore = |direction: glam::Vec3| {
        let mut recorded: super::RecordedSpatialVoice = serde_json::from_slice(&captured).unwrap();
        for listener in &mut recorded.listeners {
            listener.direction = glam::Vec3::Z;
        }
        recorded.listeners[0].direction = direction;
        recorded.prepare(BuiltInSpatializer::Panning, config.sample_rate, &memory)
    };
    let tilted = glam::Vec3::new(0.6, 0.0, 0.8);
    assert_eq!(restore(tilted).unwrap().listeners[0].direction, tilted);
    for direction in [
        glam::Vec3::new(0.0, 0.0, 2.0),
        glam::Vec3::new(0.0, 0.5, 0.0),
        glam::Vec3::NAN,
    ] {
        assert!(restore(direction).is_err(), "{direction}");
    }
}
