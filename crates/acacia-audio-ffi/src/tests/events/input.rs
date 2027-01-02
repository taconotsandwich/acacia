//! The microphone exports, over a world holding the input and a capture
//! on a test ring.

use acacia_audio_clock::DspClock;
use acacia_audio_io::AudioInputSession;
use acacia_audio_mixer::input::ring::CaptureReader;
use acacia_audio_mixer::input::ring::CaptureWriter;
use acacia_audio_mixer::input::ring::construction::capture_ring;
use acacia_audio_mixer::input::types::AudioInputFormat;
use std::sync::Arc;

#[path = "input/drift.rs"]
mod drift;
#[path = "input/exports.rs"]
mod exports;
#[path = "input/memory.rs"]
mod memory;
#[path = "input/monitor_exports.rs"]
mod monitor_exports;
#[cfg(not(target_os = "ios"))]
#[path = "input/processing.rs"]
mod processing;
#[path = "input/subscriptions.rs"]
mod subscriptions;
#[path = "input/timestamps.rs"]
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

fn idle_session() -> AudioInputSession {
    let (_writer, reader) = ring(16, 1, &clock(48_000));
    let mut session = AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
    session.stop();
    session
}

struct InputMemoryHandle(u64);

impl InputMemoryHandle {
    fn new() -> Self {
        use acacia_ffi_abi::Out;
        let mut handle = 0;
        assert_eq!(
            crate::device::memory::acacia_audio_memory_create(Out::from(&mut handle)),
            acacia_scripting_core::StatusCode::Ok
        );
        Self(handle)
    }
}

impl Drop for InputMemoryHandle {
    fn drop(&mut self) {
        assert_eq!(
            crate::device::memory::acacia_audio_memory_release(self.0),
            acacia_scripting_core::StatusCode::Ok
        );
    }
}
