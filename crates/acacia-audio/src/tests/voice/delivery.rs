use crate::voice::monitor::delivery::DeliveryQueue;
use crate::*;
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
        &crate::AudioMemory::default(),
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
fn retirement_stops_queued_voices_and_discards_unheard_markers() {
    let mut monitor =
        VoiceMonitor::new(&[0.0], 48_000, 0.0, 0.0, &crate::AudioMemory::default()).unwrap();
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
