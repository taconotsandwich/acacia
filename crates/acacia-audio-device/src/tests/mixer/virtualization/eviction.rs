use acacia_audio_core::AudioRenderState;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_pcm::push::AudioPcmStreamOptions;
use acacia_audio_voice::voice::oscillator::AudioOscillatorOptions;

use super::*;

#[test]
fn capacity_eviction_retires_the_selected_voice_across_active_and_scheduled_tables() {
    for old_scheduled in [false, true] {
        for new_scheduled in [false, true] {
            let mut h = Harness::new(1, 1);
            let old = h
                .audio
                .play_oscillator(
                    AudioOscillatorOptions::default(),
                    &AudioPlayOptions {
                        priority: acacia_audio_core::AudioPriority::new(0),
                        start_at: old_scheduled.then(|| 1000.into()),
                        ..Default::default()
                    },
                )
                .unwrap();
            let monitor = h.audio.voice_monitor(old).unwrap();
            h.render(8);
            let new = h
                .audio
                .play_oscillator(
                    AudioOscillatorOptions::default(),
                    &AudioPlayOptions {
                        priority: acacia_audio_core::AudioPriority::new(255),
                        start_at: new_scheduled.then(|| 2000.into()),
                        ..Default::default()
                    },
                )
                .unwrap();
            let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| h.commands());
            assert_eq!((operations.allocations, operations.deallocations), (0, 0));
            assert_eq!(
                monitor.read().state,
                AudioRenderState::Evicted,
                "old scheduled={old_scheduled}, new scheduled={new_scheduled}"
            );
            assert_eq!(monitor.read().dsp_sample, 8);
            assert!(!h.mixer.active_voices.contains_key(&old));
            assert!(!h.mixer.scheduled_voices.iter().any(|entry| entry.voice.id == old));
            assert_eq!(h.mixer.active_voices.len() + h.mixer.scheduled_voices.len(), 1);
            h.render(2100);
            assert_eq!(h.audio.voice_state(new), AudioPlaybackState::Playing);
            assert_eq!(monitor.read().state, AudioRenderState::Evicted);
            assert_eq!(h.mixer.active_voices.len(), 1);
        }
    }
}

#[test]
fn a_pcm_start_retires_its_scheduled_capacity_victim_before_the_future_start() {
    let mut h = Harness::new(1, 1);
    let old = h
        .audio
        .play_oscillator(
            AudioOscillatorOptions::default(),
            &AudioPlayOptions {
                priority: acacia_audio_core::AudioPriority::new(0),
                start_at: Some(1000.into()),
                ..Default::default()
            },
        )
        .unwrap();
    let monitor = h.audio.voice_monitor(old).unwrap();
    h.render(8);
    let mut writer = h
        .audio
        .play_pcm_stream(AudioPcmStreamOptions {
            latency_ms: 1,
            channels: 1,
            priority: acacia_audio_core::AudioPriority::new(255),
            ..Default::default()
        })
        .unwrap();
    writer.write_interleaved(&[0.25; 32]);
    h.render(16);
    assert_eq!(monitor.read().state, AudioRenderState::Evicted);
    assert!(h.mixer.scheduled_voices.is_empty());
    assert_eq!(
        acacia_audio_pcm::engine::pcm_stream_completion(&writer).playback_state(),
        AudioRenderState::Playing
    );
}
