use crate::command::VoiceTransitionStorageInternal;
use crate::command::transition::ActiveVoiceInternal;
use crate::mixer::state::MixerEngineInternal;
use crate::mixer::state::delivery::MixerDeliveryInternal;
use crate::voice::monitor::VoiceMonitorInternal;
use crate::voice::monitor::delivery::DeliveryQueue;
use crate::*;
use acacia_audio_clock::Fade;
use acacia_audio_core::VoiceId;
use std::sync::Arc;

#[path = "delivery/memory.rs"]
mod memory;

#[test]
fn rendered_audio_does_not_publish_progress_markers_or_completion_before_consumption() {
    let config = AudioConfig {
        physical_voices: 1,
        ..Default::default()
    };
    let mut mixer = MixerEngine::new_from_config(&config);
    let delivery = DeliveryQueue::default();
    mixer.defer_publications(delivery.clone());
    let monitor = VoiceMonitor::new(
        &[0.0, 4.0 / 48_000.0],
        48_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    mixer
        .apply_command(AudioCommand::PlayVoice {
            voice_id: VoiceId(1),
            source: VoiceSource::Buffer,
            clip_data: Arc::from([1.0; 8]),
            clip_sample_rate: 48_000,
            clip_channels: 1,
            start: VoiceStart {
                monitor: Some(monitor.clone()),
                start_at: Some((4).into()),
                ..Default::default()
            },
        })
        .unwrap();
    mixer.prepare_delivery_render(16).unwrap();
    mixer.render(&mut [0.0; 32], 16, 2, 48_000);
    mixer.advance_clock(16);
    mixer.drain_reclaims();
    let mut batch = crate::voice::monitor::delivery::PlaybackBatch::default();
    delivery.take(&mut batch);
    assert_eq!(monitor.read().state, PlaybackState::Pending);
    assert_eq!(monitor.position_seconds(), 0.0);
    assert!(monitor.poll_marker().is_none());
    batch.consume(0, 3);
    assert_eq!(monitor.read().state, PlaybackState::Scheduled);
    batch.consume(3, 4);
    assert_eq!(monitor.read().state, PlaybackState::Playing);
    batch.consume(4, 11);
    assert!(!monitor.read().state.is_terminal());
    batch.consume(11, 12);
    batch.finish();
    assert_eq!(
        monitor.read(),
        VoiceStatus {
            state: PlaybackState::Finished,
            dsp_sample: 12
        }
    );
    assert_eq!(monitor.position_seconds(), 8.0 / 48_000.0);
    assert_eq!(monitor.poll_marker().unwrap().dsp_sample, 4);
    assert_eq!(monitor.poll_marker().unwrap().dsp_sample, 8);
    assert!(monitor.poll_marker().is_none());
}

#[test]
fn a_transition_voice_built_before_its_route_delivers_each_marker_once() {
    let memory = acacia_audio_core::AudioMemory::default();
    let mut mixer = MixerEngine::new_from_config(&AudioConfig::default());
    let delivery = DeliveryQueue::default();
    mixer.defer_publications(delivery.clone());
    let monitor = VoiceMonitor::new(&[0.0, 4.0 / 48_000.0], 48_000, 0.0, 0.0, &memory).unwrap();
    // A jump builds its destination on the game thread, before the render side
    // gives its monitor a route, so the voice takes the only marker writer.
    let voice = crate::mixer::state::ActiveVoice::from_prepared(
        AudioCommand::PlayVoice {
            voice_id: VoiceId(1),
            source: VoiceSource::Buffer,
            clip_data: Arc::from([1.0; 8]),
            clip_sample_rate: 48_000,
            clip_channels: 1,
            start: VoiceStart {
                monitor: Some(monitor.clone()),
                ..Default::default()
            },
        },
        48_000,
    )
    .unwrap();
    assert!(voice.marker_writer.is_some());
    let start = Arc::new(crate::voice::group::GroupStart::new([], &memory).unwrap());
    mixer
        .apply_command(AudioCommand::TransitionGroup(Box::new(
            crate::command::VoiceTransition {
                _storage: crate::command::VoiceTransition::reserve(1, 0, &memory).unwrap(),
                voices: Box::new([Some(voice)]),
                old: Box::new([]),
                progress: Arc::new(
                    crate::event::transition_status::TransitionProgress::new(
                        Arc::clone(&start),
                        0,
                        &memory,
                    )
                    .unwrap(),
                ),
                start,
                at: 0,
                fade_at: None,
                fade_ready: false,
                fade: Fade::NONE,
                late_policy: crate::TransitionLatePolicy::WaitForReady,
                overlap: false,
                bridge: None,
                rate: 48_000,
                stopping: false,
            },
        )))
        .unwrap();
    mixer.prepare_delivery_render(16).unwrap();
    mixer.render(&mut [0.0; 32], 16, 2, 48_000);
    mixer.advance_clock(16);
    mixer.drain_reclaims();
    let mut batch = crate::voice::monitor::delivery::PlaybackBatch::default();
    delivery.take(&mut batch);
    assert!(monitor.poll_marker().is_none());
    batch.consume(0, 16);
    batch.finish();
    let mut samples = Vec::new();
    while let Some(marker) = monitor.poll_marker() {
        samples.push(marker.dsp_sample);
    }
    assert_eq!(samples, [0, 4]);
    assert_eq!(monitor.dropped_markers(), 0);
}

#[test]
fn retirement_stops_queued_voices_and_discards_unheard_markers() {
    let mut monitor = VoiceMonitor::new(
        &[0.0],
        48_000,
        0.0,
        0.0,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let public = monitor.clone();
    let delivery = DeliveryQueue::default();
    delivery.prepare(3, 0).unwrap();
    monitor.route_delivery(delivery.clone());
    monitor.update(PlaybackState::Playing, 128);
    monitor.record_progress(
        crate::voice::monitor::RenderProgress {
            start: 0.0,
            end: 128.0 / 48_000.0,
            step: 1.0 / 48_000.0,
            frames: 128,
            dsp_sample: 128,
            loop_region: None,
            looping: false,
        },
        None,
    );
    monitor.update(PlaybackState::Finished, 256);
    delivery.retire(32);
    assert_eq!(
        public.read(),
        VoiceStatus {
            state: PlaybackState::Stopped,
            dsp_sample: 32
        }
    );
    delivery.set_consumed(512);
    assert!(public.poll_marker().is_none());
    assert_eq!(public.read().state, PlaybackState::Stopped);
}

#[test]
fn cancellation_before_rendering_retires_without_waiting_for_a_paused_device() {
    let delivery = DeliveryQueue::default();
    delivery.prepare(1, 0).unwrap();
    delivery.set_consumed(32);
    for _ in 0..1024 {
        let mut monitor = VoiceMonitor::default();
        let public = monitor.clone();
        monitor.route_delivery(delivery.clone());
        monitor.update(PlaybackState::Playing, 1024);
        monitor.update(PlaybackState::Paused, 1024);
        monitor.update(PlaybackState::Playing, 1024);
        assert_eq!(delivery.0.publications.lock().unwrap().len(), 1);
        monitor.update(PlaybackState::Stopped, 1024);
        assert_eq!(
            public.read(),
            VoiceStatus {
                state: PlaybackState::Stopped,
                dsp_sample: 32
            }
        );
        assert!(delivery.0.publications.lock().unwrap().is_empty());
    }
}
