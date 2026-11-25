use acacia_audio_device::AudioNotice;
use acacia_audio_device::notices::audio_input_watch;
use acacia_audio_io::{AudioInput, AudioInputSession};

use acacia_audio_mixer::input::types::AudioInputFormat;
use std::sync::Arc;

use acacia_app::App;
use acacia_ecs::Phase;

use acacia_audio_clock::DspClock;
use acacia_audio_io::input::convert::Converter;
use acacia_audio_mixer::input::ring::construction::capture_ring;
use acacia_audio_mixer::input::ring::{CaptureReader, CaptureWriter, ClockStamp};

mod capture_ring;
mod conversion;
mod conversion_memory;
mod drift;
#[cfg(feature = "ffi")]
mod exports;
mod inspection;
mod memory;
mod monitor;
#[cfg(feature = "ffi")]
mod monitor_exports;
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
        device_id: "test:mic".to_string(),
        device_name: "Test Microphone".to_string(),
        device_sample_rate,
        device_channels,
        capture_sample_rate: device_sample_rate,
        capture_channels: device_channels,
        sample_rate,
        channels,
    }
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
    app.add_event::<AudioNotice>();
    app.add_resource(input);
    app.add_system(Phase::EarlyUpdate, audio_input_watch);
    app
}

fn watched_session(session: &AudioInputSession) -> App {
    let mut input = AudioInput::new();
    input.track(session);
    input.retired = Arc::clone(&session.retired);
    watched(input)
}

fn idle_session() -> AudioInputSession {
    let (_writer, reader) = ring(16, 1, &clock(48_000));
    let mut session =
        AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
    session.stop();
    session
}

#[cfg(feature = "ffi")]
struct InputMemoryHandle(u64);

#[cfg(feature = "ffi")]
impl InputMemoryHandle {
    fn new() -> Self {
        use acacia_scripting_core::abi::Out;
        let mut handle = 0;
        assert_eq!(
            acacia_audio_device::ffi::memory::acacia_audio_memory_create(Out::from(&mut handle)),
            acacia_scripting_core::StatusCode::Ok
        );
        Self(handle)
    }
}

#[cfg(feature = "ffi")]
impl Drop for InputMemoryHandle {
    fn drop(&mut self) {
        assert_eq!(
            acacia_audio_device::ffi::memory::acacia_audio_memory_release(self.0),
            acacia_scripting_core::StatusCode::Ok
        );
    }
}
