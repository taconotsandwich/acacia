use super::*;
use acacia_audio_core::AudioConcurrencyOptions;
use acacia_audio_core::AudioError;
use acacia_audio_core::AudioRenderState;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_mixer::command::VoiceStart;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_audio_pcm::push::AudioPcmStreamOptions;
use acacia_audio_voice::voice::monitor::AudioVoiceMonitor;
use acacia_audio_voice::voice::oscillator::AudioOscillatorOptions;
use acacia_audio_voice::voice::source::VoiceSource;

fn protected_tone(h: &mut Harness) -> AudioVoiceId {
    h.audio
        .play_oscillator(
            AudioOscillatorOptions::default(),
            &AudioPlayOptions {
                priority: acacia_audio_core::AudioPriority::new(0),
                concurrency: AudioConcurrencyOptions {
                    protected: true,
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap()
}

#[test]
fn engine_capacity_steals_an_eligible_voice_and_preserves_the_protected_one() {
    let mut h = Harness::new(1, 2);
    let protected = protected_tone(&mut h);
    let protected_monitor = h.audio.voice_monitor(protected).unwrap();
    let eligible = h.tone(1);
    let eligible_monitor = h.audio.voice_monitor(eligible).unwrap();
    h.render(16);
    let high = h.tone(255);
    h.render(16);
    assert_eq!(eligible_monitor.read().state, AudioRenderState::Evicted);
    assert_eq!(protected_monitor.read().state, AudioRenderState::Virtualized);
    assert_eq!(h.audio.voice_state(protected), AudioPlaybackState::Virtualized);
    assert_eq!(h.audio.voice_state(high), AudioPlaybackState::Playing);
    assert_eq!(h.mixer.active_voices.len(), 2);
    assert_eq!(protected_monitor.position_seconds(), 32.0 / 48_000.0);
}

#[test]
fn a_full_protected_pool_rejects_new_sources_until_an_explicit_stop() {
    let mut h = Harness::new(1, 1);
    let protected = protected_tone(&mut h);
    let monitor = h.audio.voice_monitor(protected).unwrap();
    h.render(16);
    let error = h
        .audio
        .play_oscillator(
            AudioOscillatorOptions::default(),
            &AudioPlayOptions {
                priority: acacia_audio_core::AudioPriority::new(255),
                ..Default::default()
            },
        )
        .unwrap_err();
    assert!(matches!(error, AudioError::NoVoiceSlot));
    assert!(h.receiver.is_empty());
    assert!(matches!(
        h.audio.play_pcm_stream(AudioPcmStreamOptions {
            priority: acacia_audio_core::AudioPriority::new(255),
            ..Default::default()
        }),
        Err(AudioError::NoVoiceSlot)
    ));
    assert_eq!(monitor.read().state, AudioRenderState::Playing);
    h.audio.stop(protected, AudioFade::IMMEDIATE).unwrap();
    let incoming = h.tone(255);
    h.render(16);
    assert_eq!(monitor.read().state, AudioRenderState::Stopped);
    assert_eq!(h.audio.voice_state(incoming), AudioPlaybackState::Playing);
}

#[test]
fn protected_pcm_monitoring_uses_the_same_capacity_policy_as_clip_voices() {
    let mut h = Harness::new(1, 1);
    let mut writer = h
        .audio
        .play_pcm_stream(AudioPcmStreamOptions {
            latency_ms: 1,
            priority: acacia_audio_core::AudioPriority::new(0),
            concurrency: AudioConcurrencyOptions {
                protected: true,
                ..Default::default()
            },
            ..Default::default()
        })
        .unwrap();
    writer.write_interleaved(&[0.25; 32]);
    h.render(16);
    assert!(matches!(
        h.audio.play_oscillator(
            AudioOscillatorOptions::default(),
            &AudioPlayOptions {
                priority: acacia_audio_core::AudioPriority::new(255),
                ..Default::default()
            },
        ),
        Err(AudioError::NoVoiceSlot)
    ));
    assert_eq!(
        acacia_audio_pcm::engine::pcm_stream_completion(&writer).playback_state(),
        AudioRenderState::Playing
    );
    writer.finish();
    h.render(32);
    assert_eq!(
        acacia_audio_pcm::engine::pcm_stream_completion(&writer).playback_state(),
        AudioRenderState::Finished
    );
    h.tone(255);
}

#[test]
fn render_tables_reject_stealing_protected_active_and_scheduled_voices() {
    for scheduled in [false, true] {
        let mut h = Harness::new(1, 1);
        let monitors = [AudioVoiceMonitor::default(), AudioVoiceMonitor::default()];
        for (index, monitor) in monitors.iter().enumerate() {
            let command = AudioCommand::PlayVoice {
                voice_id: AudioVoiceId::from_raw(index as u32),
                source: VoiceSource::Buffer,
                clip_data: Arc::from([0.25; 32]),
                clip_sample_rate: 48_000,
                clip_channels: 1,
                start: VoiceStart {
                    protected: index == 0,
                    priority: if index == 0 { 0 } else { 255 },
                    monitor: Some(monitor.clone()),
                    start_at: scheduled.then(|| 1000.into()),
                    ..Default::default()
                },
            };
            let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
                h.mixer.apply_command(command).unwrap();
            });
            assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        }
        assert_eq!(
            monitors[0].read().state,
            if scheduled {
                AudioRenderState::Scheduled
            } else {
                AudioRenderState::Playing
            }
        );
        assert_eq!(monitors[1].read().state, AudioRenderState::Rejected);
    }
}
