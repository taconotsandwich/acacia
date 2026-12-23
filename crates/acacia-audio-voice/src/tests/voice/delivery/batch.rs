use super::*;
use crate::voice::monitor::{AudioVoiceMonitor, AudioVoiceStatus, RenderProgress};
use acacia_audio_core::AudioRenderState;

#[test]
fn an_unplayed_block_stops_only_the_voices_it_was_ending() {
    let delivery = DeliveryQueue::default();
    delivery.prepare(3, 0).unwrap();
    let mut playing = AudioVoiceMonitor::default();
    let playing_status = playing.clone();
    playing.route_delivery(delivery.clone());
    playing.update(AudioRenderState::Playing, 64);
    let mut ending = AudioVoiceMonitor::default();
    let ending_status = ending.clone();
    ending.route_delivery(delivery.clone());
    ending.record_progress(
        RenderProgress {
            start: 0.0,
            end: 0.001,
            step: 1.0 / 48_000.0,
            frames: 48,
            dsp_sample: 48,
            loop_region: None,
            looping: false,
        },
        None,
    );
    ending.update(AudioRenderState::Finished, 96);
    let mut batch = PlaybackBatch::default();
    delivery.take(&mut batch);
    batch.finish();
    assert_eq!(
        playing_status.read(),
        AudioVoiceStatus {
            state: AudioRenderState::Pending,
            dsp_sample: 0
        }
    );
    assert_eq!(
        ending_status.read(),
        AudioVoiceStatus {
            state: AudioRenderState::Stopped,
            dsp_sample: 96
        }
    );
}
