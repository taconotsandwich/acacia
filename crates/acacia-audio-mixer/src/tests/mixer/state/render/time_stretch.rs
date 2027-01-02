use crate::config::AudioMixerSettings;
use crate::mixer::MixerEngine;
use crate::mixer::state::MixerEngineInternal;
use crate::{AudioCommand, VoiceStart};
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioMemory, AudioVoiceId};
use acacia_audio_voice::voice::monitor::delivery::{DeliveryQueue, PlaybackBatch};
use acacia_audio_voice::voice::monitor::{AudioVoiceMonitor, AudioVoiceMonitorInternal};
use acacia_audio_voice::voice::source::VoiceSource;
use acacia_audio_voice::voice::time_stretch::processor::PreparedTimeStretchInternal;
use acacia_audio_voice::voice::time_stretch::{AudioTimeStretchOptions, AudioTimeStretchQuality, PreparedTimeStretch};
use std::sync::Arc;

const FRAMES: usize = 256;

/// The voice's progress reaches the queue as spans that run across frames, so
/// a steady stretched block needs a few publications, not one per frame.
#[test]
fn a_steady_stretched_block_publishes_its_progress_as_one_span() {
    let memory = AudioMemory::default();
    let mut engine = MixerEngine::new_from_config(&AudioMixerSettings {
        buffer_size: FRAMES as u32,
        ..Default::default()
    });
    let delivery = DeliveryQueue::default();
    engine.defer_publications(delivery.clone());
    let monitor = AudioVoiceMonitor::new(&[], 48_000, 0.0, 0.0, &memory).unwrap();
    let options = AudioTimeStretchOptions::default()
        .with_tempo(1.0)
        .with_transpose_semitones(0.0)
        .with_quality(AudioTimeStretchQuality::LowLatency);
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(1),
            source: VoiceSource::Buffer,
            clip_data: Arc::from(vec![0.25; 4_800]),
            clip_sample_rate: 48_000,
            clip_channels: 1,
            start: VoiceStart {
                time_stretch: Some(PreparedTimeStretch::new(options, 1, 48_000, &memory).unwrap()),
                monitor: Some(monitor.clone()),
                ..Default::default()
            },
        })
        .unwrap();
    delivery.prepare(8, 0).unwrap();
    let mut output = vec![0.0; 2 * FRAMES];
    engine.render(&mut output, FRAMES, 2, 48_000);
    let mut batch = PlaybackBatch::default();
    delivery.take(&mut batch);
    batch.consume(0, FRAMES as u64);
    batch.finish();
    assert!((monitor.position_seconds() * 48_000.0 - FRAMES as f64).abs() < 1e-6);
}
