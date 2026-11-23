use super::*;
use crate::AudioNotice;
use acacia_app::App;
use acacia_audio_core::AudioError;
use acacia_audio_mixer::clock::DspClock;
use acacia_audio_mixer::input::ring::{CaptureWriter, capture_ring};
use acacia_audio_mixer::input::types::AudioInputFormat;
use acacia_ecs::Phase;
use std::sync::Arc;

#[path = "input/sessions.rs"]
mod sessions;
#[path = "input/suspension.rs"]
mod suspension;

fn clock(sample_rate: u32) -> Arc<DspClock> {
    Arc::new(DspClock::new(sample_rate))
}
fn ring(
    capacity_frames: usize,
    channels: usize,
    clock: &Arc<DspClock>,
) -> (CaptureWriter, CaptureReader) {
    capture_ring(
        capacity_frames,
        channels,
        clock.sample_rate(),
        Arc::clone(clock),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap()
}
fn format(
    device_sample_rate: u32,
    device_channels: u16,
    sample_rate: u32,
    channels: u16,
) -> AudioInputFormat {
    AudioInputFormat {
        buffering: Default::default(),
        device_id: "test:mic".into(),
        device_name: "Test Microphone".into(),
        device_sample_rate,
        device_channels,
        capture_sample_rate: device_sample_rate,
        capture_channels: device_channels,
        sample_rate,
        channels,
    }
}
fn watched(input: AudioInput) -> App {
    let mut app = App::new();
    app.add_event::<AudioNotice>();
    app.add_resource(input);
    app.add_system(Phase::EarlyUpdate, audio_input_watch);
    app
}
