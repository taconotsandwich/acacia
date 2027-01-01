#![cfg(feature = "hrtf")]

use crate::AudioCommand;
use crate::AudioMixerSettings;
use crate::MixerEngine;
use crate::VoiceStart;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_spatial::AudioSpatializer;
use acacia_audio_spatial::SpatialParams;
use acacia_audio_voice::voice::source::VoiceSource;
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};
use glam::Vec3;
use std::sync::Arc;

#[test]
fn hrtf_tail_survives_callback_boundaries_without_allocating() {
    let config = AudioMixerSettings {
        buffer_size: 8,
        spatializer: AudioSpatializer::Hrtf,
        ..Default::default()
    };
    let mut engine = MixerEngine::new_from_config(&config);
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(1),
            source: VoiceSource::Buffer,
            clip_data: Arc::from([1.0]),
            clip_sample_rate: 48000,
            clip_channels: 1,
            start: VoiceStart {
                spatial: Some(SpatialParams {
                    position: Vec3::NEG_X,
                    ..Default::default()
                }),
                ..Default::default()
            },
        })
        .unwrap();
    let mut output = [0.0; 16];
    let mut far_energy = 0.0;
    let operations = measure_memory_operations(|| {
        for _ in 0..24 {
            engine.render(&mut output, 8, 2, 48000);
            far_energy += output
                .as_chunks::<2>()
                .0
                .iter()
                .map(|[left, _]| left.abs())
                .sum::<f32>();
        }
    });
    assert_eq!(operations, MemoryOperations::default());
    assert!(far_energy > 0.01);
    assert!(engine.active_voices.is_empty());
}
