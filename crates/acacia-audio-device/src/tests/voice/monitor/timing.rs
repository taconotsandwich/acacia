use super::*;
use acacia_audio_core::AudioRenderState;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::command::VoiceStart;
use acacia_audio_mixer::config::AudioMixerSettings;
use acacia_audio_voice::voice::monitor::AudioVoiceMonitor;
use acacia_audio_voice::voice::monitor::AudioVoiceMonitorInternal;

#[path = "marker_boundaries.rs"]
mod marker_boundaries;

#[test]
fn streaming_starvation_freezes_playhead_and_markers_until_the_callback_resumes() {
    let mut engine = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let monitor = AudioVoiceMonitor::new(
        &[0.0, 0.005, 0.01],
        48_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let (mut producer, stream) = acacia_audio_voice::voice::stream::streaming_voice(48_000, 1).unwrap();
    engine
        .apply_command(AudioCommand::PlayStream {
            voice_id: AudioVoiceId::from_raw(1),
            stream,
            release: None,
            start: VoiceStart {
                monitor: Some(monitor.clone()),
                ..Default::default()
            },
        })
        .unwrap();
    producer.write_interleaved(&[0.5; 120]);
    let mut output = [0.0; 480];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        engine.render(&mut output, 480, 1, 48_000);
        engine.advance_clock(480);
        engine.render(&mut output, 480, 1, 48_000);
        engine.advance_clock(480);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(monitor.position_seconds(), 120.0 / 48_000.0);
    assert_eq!(monitor.played_seconds(), 120.0 / 48_000.0);
    assert_eq!(
        monitor.read_marker(),
        Some(acacia_audio_voice::voice::monitor::AudioVoiceMarker {
            index: 0,
            dsp_sample: 0
        })
    );
    assert!(monitor.read_marker().is_none());
    producer.write_interleaved(&[0.5; 480]);
    producer.finish();
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        engine.render(&mut output, 480, 1, 48_000);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(
        monitor.read_marker(),
        Some(acacia_audio_voice::voice::monitor::AudioVoiceMarker {
            index: 1,
            dsp_sample: 1080
        })
    );
    assert_eq!(
        monitor.read_marker(),
        Some(acacia_audio_voice::voice::monitor::AudioVoiceMarker {
            index: 2,
            dsp_sample: 1320
        })
    );
    assert!(monitor.read_marker().is_none());
    assert_eq!(monitor.read().state, AudioRenderState::Finished);
}

#[test]
fn marker_backpressure_is_bounded_without_callback_allocations() {
    let mut engine = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let monitor = AudioVoiceMonitor::new(&[0.0], 48_000, 0.0, 0.0, &acacia_audio_core::AudioMemory::default()).unwrap();
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(1),
            source: acacia_audio_voice::voice::source::VoiceSource::Buffer,
            clip_data: Arc::from([0.5]),
            clip_sample_rate: 48_000,
            clip_channels: 1,
            start: VoiceStart {
                monitor: Some(monitor.clone()),
                looping: true,
                loop_region: Some(0..1),
                ..Default::default()
            },
        })
        .unwrap();
    let mut output = [0.0; 512];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        engine.render(&mut output, 512, 1, 48_000);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(monitor.dropped_markers(), 449);
    assert_eq!(std::iter::from_fn(|| monitor.read_marker()).count(), 64);
    assert!(monitor.sustaining());
}

#[test]
fn markers_crossed_on_the_last_pitched_stride_arrive_at_the_callback_boundary_once() {
    let mut engine = MixerEngine::new_from_config(&AudioMixerSettings::default());
    let monitor = AudioVoiceMonitor::new(
        &[0.0, 1.0 / 48_000.0, 2.0 / 48_000.0],
        48_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(1),
            source: acacia_audio_voice::voice::source::VoiceSource::Buffer,
            clip_data: Arc::from([0.5; 8]),
            clip_sample_rate: 48_000,
            clip_channels: 1,
            start: VoiceStart {
                monitor: Some(monitor.clone()),
                playback_rate: 2.0,
                ..Default::default()
            },
        })
        .unwrap();
    engine.render(&mut [0.0], 1, 1, 48_000);
    assert_eq!(
        std::iter::from_fn(|| monitor.read_marker())
            .map(|marker| (marker.index, marker.dsp_sample))
            .collect::<Vec<_>>(),
        [(0, 0), (1, 1), (2, 1)]
    );
    engine.advance_clock(1);
    engine.render(&mut [0.0], 1, 1, 48_000);
    assert!(monitor.read_marker().is_none());
}
