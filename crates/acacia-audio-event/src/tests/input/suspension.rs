use super::*;
use acacia_audio_device::ffi::input::acacia_audio_input_is_suspended;
#[cfg(feature = "ffi")]
use acacia_audio_device::input::inspection::AudioInputInternal as _;
use acacia_audio_mixer::clock::dsp_clock::DspClockInternal as _;

#[test]
fn manual_mode_suspends_live_delivery_without_closing_or_discarding_queued_capture() {
    let clock = clock(48_000);
    let (mut writer, reader) = ring(32, 1, &clock);
    let mut session =
        AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
    let mut subscription = session
        .subscribe_pcm(crate::AudioPcmOptions {
            capacity_frames: 32,
        })
        .unwrap();
    let recording = session
        .start_recording(crate::AudioRecordingOptions { max_frames: 32 })
        .unwrap();
    writer.write(&[0.25, 0.5]);
    clock.set_manual_output(true);
    assert!(session.is_capturing() && session.is_suspended());
    let operations =
        crate::test_allocation::measure_memory_operations(|| writer.write(&[0.75; 16]));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(session.position().captured, 2);
    assert_eq!(session.diagnostics().overflow_frames, 0);
    let mut samples = [0.0; 32];
    assert_eq!(session.read(&mut samples).unwrap().frames, 2);
    assert_eq!(&samples[..2], &[0.25, 0.5]);
    assert_eq!(session.read(&mut samples).unwrap().frames, 0);
    clock.advance(1000);
    clock.set_manual_output(false);
    assert!(!session.is_suspended());
    writer.write(&[-0.5]);
    let resumed = session.read(&mut samples).unwrap();
    assert_eq!(resumed.frames, 1);
    assert_eq!(samples[0], -0.5);
    assert!(resumed.discontinuous);
    assert_eq!(resumed.dsp_sample, 1000);
    assert_eq!(subscription.read(&mut samples).unwrap().frames, 2);
    assert!(subscription.read(&mut samples).unwrap().discontinuous);
    let recorded = recording.finish();
    assert_eq!(recorded.clip.frames, 3);
    session.stop();
    assert!(!session.is_suspended());
}

#[test]
fn a_manual_roundtrip_between_callbacks_marks_the_next_capture_span() {
    for bind_device_session in [false, true] {
        let clock = clock(48_000);
        let (mut writer, mut reader) = ring(16, 1, &clock);
        writer.write(&[0.25]);
        clock.set_manual_output(true);
        clock.advance(48_000);
        clock.set_manual_output(false);
        if bind_device_session {
            let _ = acacia_audio_device::session::Session::for_clock(&clock);
        }
        writer.write(&[0.5]);
        let mut samples = [0.0; 2];
        assert!(!reader.pop_frames(&mut samples).discontinuous);
        let resumed = reader.pop_frames(&mut samples);
        assert!(resumed.discontinuous);
        assert_eq!(resumed.dsp_sample, 48_000);
        assert_eq!(reader.diagnostics().overflow_frames, 0);
    }
}

#[test]
fn opening_live_input_in_manual_mode_fails_before_permission_or_device_access() {
    let mut input = AudioInput::new();
    input
        .permission_host()
        .answer(AudioInputPermission::Undetermined);
    let clock = clock(48_000);
    clock.set_manual_output(true);
    assert!(matches!(
        input.open(
            &Default::default(),
            &AudioClock(clock),
            &acacia_audio_core::AudioMemory::default()
        ),
        Err(AudioError::InvalidParameter {
            name: "output_mode",
            ..
        })
    ));
    assert_eq!(input.permission_host().requests(), 0);
}

#[cfg(feature = "ffi")]
#[test]
fn suspension_crosses_the_abi_and_inspection_without_losing_the_session() {
    use crate::ffi::*;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    let clock = clock(48_000);
    let (_, reader) = ring(16, 1, &clock);
    let session = AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
    let mut input = AudioInput::new();
    input.track(&session);
    let id = input.retain_managed(session).0;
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

use crate::*;
