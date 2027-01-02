use crate::notices::audio_input_watch;
use crate::notices::{AudioInputDeviceLost, AudioInputPermissionChanged};
use acacia_audio_io::{AudioInput, AudioInputSession};

use acacia_audio_mixer::input::types::AudioInputFormat;
use std::sync::Arc;

use acacia_app::App;
use acacia_ecs::Phase;

use acacia_audio_clock::DspClock;
use acacia_audio_io::input::convert::Converter;
use acacia_audio_mixer::input::ring::construction::capture_ring;
use acacia_audio_mixer::input::ring::{CaptureReader, CaptureWriter};
use acacia_audio_pcm::ClockStamp;

mod capture_ring;
mod conversion;
mod conversion_memory;
mod drift;
mod memory;
mod monitor;
mod permission;
mod processing;
mod resource;
mod singing_session;
mod subscriptions;
mod synthetic;
mod timestamps;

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

fn sine(frames: usize, hz: f64, sample_rate: u32, channels: usize) -> Vec<f32> {
    (0..frames)
        .flat_map(|frame| {
            let value = (std::f64::consts::TAU * hz * frame as f64 / f64::from(sample_rate)).sin();
            std::iter::repeat_n(value as f32, channels)
        })
        .collect()
}

fn watched(input: AudioInput) -> App {
    let mut app = App::new();
    app.add_event::<AudioInputDeviceLost>();
    app.add_event::<AudioInputPermissionChanged>();
    app.add_resource(input);
    app.add_system(Phase::EarlyUpdate, audio_input_watch);
    app
}

fn watched_session(session: &AudioInputSession) -> App {
    let mut input = AudioInput::default();
    acacia_audio_io::engine::track_input_session(&mut input, session);
    input.retired = Arc::clone(&session.retired);
    watched(input)
}

fn idle_session() -> AudioInputSession {
    let (_writer, reader) = ring(16, 1, &clock(48_000));
    let mut session = AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
    session.stop();
    session
}
