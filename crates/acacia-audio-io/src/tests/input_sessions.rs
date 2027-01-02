use super::*;
use acacia_audio_clock::DspClock;
use acacia_audio_core::AudioError;
use acacia_audio_mixer::input::ring::{CaptureWriter, capture_ring};
use acacia_audio_mixer::input::types::AudioInputFormat;
use std::sync::Arc;

#[path = "input/sessions.rs"]
mod sessions;
#[path = "input/suspension.rs"]
mod suspension;

fn clock(sample_rate: u32) -> Arc<DspClock> {
    Arc::new(DspClock::new(sample_rate))
}
fn ring(capacity_frames: usize, channels: usize, clock: &Arc<DspClock>) -> (CaptureWriter, CaptureReader) {
    capture_ring(
        capacity_frames,
        channels,
        clock.sample_rate(),
        Arc::clone(clock),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap()
}
fn format(device_sample_rate: u32, device_channels: u16, sample_rate: u32, channels: u16) -> AudioInputFormat {
    AudioInputFormat::default()
        .with_buffering(Default::default())
        .with_device_id("test:mic")
        .with_device_name("Test Microphone")
        .with_device_sample_rate(device_sample_rate)
        .with_device_channels(device_channels)
        .with_capture_sample_rate(device_sample_rate)
        .with_capture_channels(device_channels)
        .with_sample_rate(sample_rate)
        .with_channels(channels)
}
