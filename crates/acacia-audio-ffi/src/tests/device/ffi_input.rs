use super::*;
use acacia_audio_clock::DspClock;
use acacia_audio_clock::clock::dsp_clock::DspClockInternal as _;
use acacia_audio_io::input::inspection::AudioInputInternal as _;
use acacia_audio_io::input::session::SessionState;
use acacia_audio_mixer::input::ring::{CaptureReader, CaptureWriter, capture_ring};
use acacia_audio_mixer::input::types::AudioInputFormat;
use std::sync::Arc;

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
fn attach(input: &mut AudioInput) -> (CaptureWriter, AudioInputSession) {
    let (writer, reader) = ring(16, 1, &clock(48_000));
    let session = acacia_audio_io::engine::input_session(
        input,
        SessionState::from_capture(None, reader, format(48_000, 1, 48_000, 1)).unwrap(),
    );
    acacia_audio_io::engine::track_input_session(input, &session);
    (writer, session)
}

#[test]
fn releasing_a_managed_session_rejects_stale_ids_without_touching_another_capture() {
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    let mut input = AudioInput::default();
    let (_, first) = attach(&mut input);
    let (_, second) = attach(&mut input);
    let first = acacia_audio_io::engine::retain_managed_input(&mut input, first);
    let second = acacia_audio_io::engine::retain_managed_input(&mut input, second);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(input);
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_input_release(first.raw()), StatusCode::Ok);
        assert_eq!(acacia_audio_input_release(first.raw()), StatusCode::InvalidArgument);
        assert_eq!(acacia_audio_input_is_capturing(first.raw()), FFI_ERROR_BOOL);
        assert_eq!(acacia_audio_input_is_capturing(second.raw()), 1);
        assert_eq!(acacia_audio_input_close_all(), StatusCode::Ok);
        assert_eq!(acacia_audio_input_is_capturing(second.raw()), 0);
        assert_eq!(acacia_audio_input_release(second.raw()), StatusCode::Ok);
    })
    .expect("no world is bound");
}

#[test]
fn suspension_crosses_the_abi_and_inspection_without_losing_the_session() {
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    let clock = clock(48_000);
    let (_, reader) = ring(16, 1, &clock);
    let session = AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
    let mut input = AudioInput::default();
    acacia_audio_io::engine::track_input_session(&mut input, &session);
    let id = acacia_audio_io::engine::retain_managed_input(&mut input, session).raw();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(input);
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_audio_input_is_suspended(id), 0);
        clock.set_manual_output(true);
        assert_eq!(acacia_audio_input_is_suspended(id), 1);
        let snapshot = scope.with_mut(|world| world.resource::<AudioInput>().inspect());
        assert!(snapshot.sessions[0].capturing && snapshot.sessions[0].suspended);
        clock.set_manual_output(false);
        assert_eq!(acacia_audio_input_is_suspended(id), 0);
        assert_eq!(acacia_audio_input_is_suspended(u64::MAX), FFI_ERROR_BOOL);
    })
    .expect("no world is bound");
}
