//! The microphone exports over a world holding the input, a capture on the
//! test ring and the fake permission. No test here reaches the host
//! microphone: every start is refused before the device would open.

use super::*;
use crate::conversions::IntoFfi;
use acacia_audio_clock::AudioClock;
use acacia_audio_core::{AudioError, AudioInputPermission};
use acacia_audio_io::{AudioInput, AudioInputSession, AudioInputSessionId};
use std::ptr::{null, null_mut};

use crate::ffi_types::{
    FfiAudioInputDiagnostics, FfiAudioInputFormat, FfiAudioInputPosition, FfiAudioPcmRead,
};
use acacia_ecs::world::World;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use crate::device::input::{
    acacia_audio_input_available_frames, acacia_audio_input_get_device_id,
    acacia_audio_input_get_device_name, acacia_audio_input_get_diagnostics,
    acacia_audio_input_get_error, acacia_audio_input_get_format,
    acacia_audio_input_get_monitor_voice, acacia_audio_input_get_permission,
    acacia_audio_input_get_position, acacia_audio_input_is_capturing, acacia_audio_input_monitor,
    acacia_audio_input_open, acacia_audio_input_read, acacia_audio_input_request_permission,
    acacia_audio_input_stop, acacia_audio_input_stop_monitor,
};
use crate::events::FFI_ERROR_BOOL;

pub(super) const RATE: u32 = 48_000;
const RING_FRAMES: usize = 4_800;

#[test]
fn invalid_source_channels_fail_without_touching_the_output_handle() {
    for channel in [-2, 64, i32::MAX] {
        let mut session = 77;
        // SAFETY: a null device with length 0 reads nothing.
        let status = unsafe {
            acacia_audio_input_open(
                0,
                null(),
                0,
                1,
                channel,
                0,
                500,
                0,
                0,
                0,
                0,
                Out::from(&mut session),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(session, 77);
    }
}

fn read_sentinel() -> FfiAudioPcmRead {
    FfiAudioPcmRead {
        source_frame: 7,
        host_time_nanos: 7,
        dsp_sample: 7,
        dropped_frames: 7,
        frames: 7,
        dsp_sample_rate: 7,
        discontinuous: 7,
        timestamp_source: 7,
    }
}

fn text(session: u64, read: unsafe extern "C" fn(u64, *mut u8, i32) -> i32) -> String {
    // SAFETY: a null buffer with capacity 0 only asks for the length.
    let len = unsafe { read(session, null_mut(), 0) };
    assert!(len >= 0, "text length read failed");
    let mut bytes = vec![0u8; len as usize];
    // SAFETY: `bytes` is writable for the `len` bytes passed with it.
    assert_eq!(unsafe { read(session, bytes.as_mut_ptr(), len) }, len);
    String::from_utf8(bytes).unwrap()
}

/// Let the fake platform hold `state` and refresh what the input reports,
/// the way the watch system does each frame.
fn answer(world: &mut World, state: AudioInputPermission) {
    let input = world.resource_mut::<AudioInput>();
    input.permission_host().answer(state);
    input.take_permission_change();
}

/// Start with the default options: the host default device, mono, the
/// clock's rate, half a second of ring.
fn start_default() -> StatusCode {
    start_with(1, 500)
}

/// Opens with the default options but `channels` and `latency_ms`.
fn start_with(channels: u16, latency_ms: u32) -> StatusCode {
    let memory = InputMemoryHandle::new();
    let mut session = 0;
    // SAFETY: a null device with length 0 reads nothing.
    unsafe {
        acacia_audio_input_open(
            memory.0,
            null(),
            0,
            channels,
            -1,
            0,
            latency_ms,
            0,
            0,
            0,
            0,
            Out::from(&mut session),
        )
    }
}

/// Opens `device` with the default options.
fn open_device(device: &[u8], device_len: i32) -> StatusCode {
    let memory = InputMemoryHandle::new();
    let mut session = 0;
    // SAFETY: the export reads at most `device.len()` bytes and refuses a
    // negative length before any read.
    unsafe {
        acacia_audio_input_open(
            memory.0,
            device.as_ptr(),
            device_len,
            1,
            -1,
            0,
            500,
            0,
            0,
            0,
            0,
            Out::from(&mut session),
        )
    }
}

/// Reads frames into `samples` through the export, over a sentinel record.
fn read_into(session: u64, samples: &mut [f32]) -> (StatusCode, FfiAudioPcmRead) {
    let mut read = read_sentinel();
    // SAFETY: `samples` is writable for the length passed with it.
    let status = unsafe {
        acacia_audio_input_read(
            session,
            samples.as_mut_ptr(),
            samples.len() as i32,
            Out::from(&mut read),
        )
    };
    (status, read)
}

pub(super) fn monitor_with(
    session: u64,
    volume: f32,
    fade_shape: u8,
    latency_ms: u32,
    voice: &mut u32,
) -> StatusCode {
    // SAFETY: no concurrency options are passed, so no group is read.
    unsafe {
        acacia_audio_input_monitor(
            session,
            0,
            volume,
            128,
            0,
            fade_shape,
            latency_ms,
            1000.0,
            2.0,
            None,
            Out::from(voice),
        )
    }
}

fn idle_format() -> FfiAudioInputFormat {
    FfiAudioInputFormat {
        buffering: acacia_audio_mixer::buffering::AudioStreamBuffering::default().into_ffi(),
        device_sample_rate: 7,
        device_channels: 7,
        capture_sample_rate: 7,
        capture_channels: 7,
        sample_rate: 7,
        channels: 7,
    }
}

/// A world capturing from the test ring at the clock rate.
pub(super) fn capturing_world(channels: u16) -> (World, CaptureWriter, u64) {
    let (writer, reader) = ring(RING_FRAMES, usize::from(channels), &clock(RATE));
    let session =
        AudioInputSession::with_capture(reader, format(RATE, channels, RATE, channels)).unwrap();
    let mut input = AudioInput::new();
    input.track(&session);
    let session = input.retain_managed(session).0;
    let mut world = World::new();
    world.insert_resource(input);
    (world, writer, session)
}

/// What the managed session behind `session` reports, read in the world.
fn session_in<T>(world: &World, session: u64, read: impl FnOnce(&AudioInputSession) -> T) -> T {
    read(
        world
            .resource::<AudioInput>()
            .managed_session(AudioInputSessionId(session))
            .unwrap(),
    )
}

#[test]
fn the_permission_crosses_as_its_code_through_request_grant_and_deny() {
    let mut world = World::new();
    world.insert_resource(AudioInput::new());
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_audio_input_get_permission(),
            2,
            "the fake starts granted"
        );
        scope.with_mut(|world| answer(world, AudioInputPermission::Undetermined));
        assert_eq!(acacia_audio_input_get_permission(), 0);
        assert_eq!(acacia_audio_input_request_permission(), StatusCode::Ok);
        assert_eq!(acacia_audio_input_get_permission(), 1);
        assert_eq!(acacia_audio_input_request_permission(), StatusCode::Ok);
        let requests = scope.with_mut(|world| {
            world
                .resource_mut::<AudioInput>()
                .permission_host()
                .requests()
        });
        assert_eq!(requests, 1, "a pending permission is not asked twice");
        scope.with_mut(|world| answer(world, AudioInputPermission::Granted));
        assert_eq!(acacia_audio_input_get_permission(), 2);
        scope.with_mut(|world| answer(world, AudioInputPermission::Denied));
        assert_eq!(acacia_audio_input_get_permission(), 3);
        assert_eq!(
            acacia_audio_input_request_permission(),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "microphone permission is denied");
    })
    .expect("no world is bound");
}

#[test]
fn a_start_is_refused_before_the_device_opens() {
    let mut world = World::new();
    world.insert_resource(AudioInput::new());
    enter_world(&mut world, |scope| {
        assert_eq!(start_default(), StatusCode::InternalError);
        assert_eq!(
            peek_last_error(),
            "AudioInput or AudioClock resource or world not found"
        );

        scope.with_mut(|world| world.insert_resource(AudioClock(clock(RATE))));
        // Options are checked before the permission, which the fake grants.
        assert_eq!(start_with(65, 500), StatusCode::InvalidArgument);
        assert_eq!(
            peek_last_error(),
            "invalid audio parameter channels: must be at most 64"
        );
        assert_eq!(start_with(1, 0), StatusCode::InvalidArgument);
        assert_eq!(
            peek_last_error(),
            "invalid audio parameter latency_ms: must be longer than zero"
        );
        assert_eq!(open_device(b"test:mic", -1), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "device: negative length -1");
        assert_eq!(open_device(&[0xff], 1), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "device: invalid UTF-8 at byte 0");

        for state in [
            AudioInputPermission::Undetermined,
            AudioInputPermission::Pending,
            AudioInputPermission::Denied,
        ] {
            scope.with_mut(|world| answer(world, state));
            assert_eq!(start_default(), StatusCode::InvalidArgument);
            assert_eq!(
                peek_last_error(),
                AudioError::InputPermission(state).to_string()
            );
            assert_eq!(acacia_audio_input_is_capturing(0), FFI_ERROR_BOOL);
        }
    })
    .expect("no world is bound");
}

#[test]
fn a_capture_crosses_with_its_format_text_frames_and_counters() {
    let (mut world, mut writer, session) = capturing_world(2);
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_audio_input_is_capturing(session), 1);
        let mut format = idle_format();
        assert_eq!(
            acacia_audio_input_get_format(session, Out::from(&mut format)),
            1
        );
        assert_eq!(
            format,
            FfiAudioInputFormat {
                buffering: acacia_audio_mixer::buffering::AudioStreamBuffering::default()
                    .into_ffi(),
                device_sample_rate: RATE,
                device_channels: 2,
                capture_sample_rate: RATE,
                capture_channels: 2,
                sample_rate: RATE,
                channels: 2,
            }
        );
        assert_eq!(text(session, acacia_audio_input_get_device_id), "test:mic");
        assert_eq!(
            text(session, acacia_audio_input_get_device_name),
            "Test Microphone"
        );
        assert_eq!(text(session, acacia_audio_input_get_error), "");

        let signal = sine(256, 440.0, RATE, 2);
        writer.write(&signal);
        assert_eq!(acacia_audio_input_available_frames(session), 256);
        let mut samples = vec![0.0_f32; 256];
        let (status, read) = read_into(session, &mut samples);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            (read.frames, read.source_frame, read.dsp_sample_rate),
            (128, 0, RATE)
        );
        assert_eq!(samples, signal[..256]);
        let mut read = read_sentinel();
        assert_eq!(
            // SAFETY: a null buffer with length 0 is never written.
            unsafe { acacia_audio_input_read(session, null_mut(), 0, Out::from(&mut read)) },
            StatusCode::Ok
        );
        assert_eq!(read.frames, 0);
        assert_eq!(acacia_audio_input_available_frames(session), 128);

        let mut position = FfiAudioInputPosition {
            captured: 0,
            consumed: 0,
            dsp_sample: 0,
        };
        assert_eq!(
            acacia_audio_input_get_position(session, Out::from(&mut position)),
            StatusCode::Ok
        );
        let expected = scope.with_mut(|world| session_in(world, session, |input| input.position()));
        assert_eq!(
            (position.captured, position.consumed, position.dsp_sample),
            (expected.captured, expected.consumed, expected.dsp_sample)
        );
        assert_eq!((position.captured, position.consumed), (256, 128));

        writer.write(&sine(RING_FRAMES, 440.0, RATE, 2));
        let mut diagnostics = FfiAudioInputDiagnostics {
            overflow_frames: 0,
            overflows: 0,
            monitor_overflow_frames: 0,
            monitor_underrun_frames: 0,
        };
        assert_eq!(
            acacia_audio_input_get_diagnostics(session, Out::from(&mut diagnostics)),
            StatusCode::Ok
        );
        let expected =
            scope.with_mut(|world| session_in(world, session, |input| input.diagnostics()));
        assert_eq!(
            diagnostics,
            FfiAudioInputDiagnostics {
                overflow_frames: expected.overflow_frames,
                overflows: expected.overflows,
                monitor_overflow_frames: expected.monitor_overflow_frames,
                monitor_underrun_frames: expected.monitor_underrun_frames,
            }
        );
        assert_eq!(
            (diagnostics.overflow_frames, diagnostics.overflows),
            (128, 1)
        );
    })
    .expect("no world is bound");
}

#[test]
fn bad_buffers_fail_without_reading_the_ring() {
    let (mut world, mut writer, session) = capturing_world(1);
    writer.write(&sine(64, 440.0, RATE, 1));
    enter_world(&mut world, |_| {
        let mut read = read_sentinel();
        assert_eq!(
            // SAFETY: the export refuses the null buffer before any write.
            unsafe { acacia_audio_input_read(session, null_mut(), 2, Out::from(&mut read)) },
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: null pointer with length 2");
        assert_eq!(read, read_sentinel());
        let mut samples = [0.0_f32; 4];
        assert_eq!(
            // SAFETY: the export refuses the null record before reading the ring.
            unsafe { acacia_audio_input_read(session, samples.as_mut_ptr(), 4, Out::null()) },
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "info: null pointer");
        assert_eq!(samples, [0.0; 4]);
        assert_eq!(
            // SAFETY: the export refuses the negative length before any write.
            unsafe {
                acacia_audio_input_read(session, samples.as_mut_ptr(), -1, Out::from(&mut read))
            },
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "out: negative length -1");
        assert_eq!(acacia_audio_input_available_frames(session), 64);
        assert_eq!(read, read_sentinel());

        assert_eq!(acacia_audio_input_get_format(session, Out::null()), -1);
        assert_eq!(peek_last_error(), "out: null pointer");
        assert_eq!(
            acacia_audio_input_get_position(session, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_input_get_diagnostics(session, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            // SAFETY: the export refuses the negative capacity before any write.
            unsafe { acacia_audio_input_get_device_id(session, null_mut(), -1) },
            -1
        );
        let mut short = [0xAA_u8; 4];
        assert_eq!(
            // SAFETY: `short` is writable for the capacity 4 passed with it.
            unsafe { acacia_audio_input_get_device_id(session, short.as_mut_ptr(), 4) },
            8
        );
        assert_eq!(short, [0xAA; 4], "a short buffer stays untouched");
    })
    .expect("no world is bound");
}

#[test]
fn a_stopped_capture_reports_nothing() {
    let (mut world, mut writer, session) = capturing_world(1);
    writer.write(&sine(64, 440.0, RATE, 1));
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_input_stop(session), StatusCode::Ok);

        assert_eq!(acacia_audio_input_is_capturing(session), 0);
        let mut format = idle_format();
        assert_eq!(
            acacia_audio_input_get_format(session, Out::from(&mut format)),
            0
        );
        assert_eq!(format.channels, 7, "an idle input writes no format");
        assert_eq!(text(session, acacia_audio_input_get_device_id), "");
        assert_eq!(text(session, acacia_audio_input_get_device_name), "");
        assert_eq!(acacia_audio_input_available_frames(session), 0);
        let mut samples = [1.0_f32; 4];
        assert_eq!(read_into(session, &mut samples).0, StatusCode::Ok);
        assert_eq!(samples, [1.0; 4]);
        assert_eq!(
            acacia_audio_input_stop(session),
            StatusCode::Ok,
            "stopping twice"
        );
    })
    .expect("no world is bound");
}

#[test]
fn a_lost_device_fails_one_read_and_leaves_its_message() {
    let (mut world, writer, session) = capturing_world(1);
    writer.shared().report_lost("unplugged".to_string());
    enter_world(&mut world, |_| {
        let mut samples = [0.0_f32; 16];
        assert_eq!(
            read_into(session, &mut samples).0,
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "audio device lost: unplugged");
        assert_eq!(acacia_audio_input_is_capturing(session), 0);
        assert_eq!(text(session, acacia_audio_input_get_error), "unplugged");
        assert_eq!(
            read_into(session, &mut samples).0,
            StatusCode::Ok,
            "the loss fails one read"
        );
    })
    .expect("no world is bound");
}

#[test]
fn every_export_fails_without_the_input() {
    let (mut world, _writer, session) = capturing_world(1);
    let mut voice = u32::MAX;
    enter_world(&mut world, |_| {
        assert_eq!(
            monitor_with(session, 1.0, 0, 20, &mut voice),
            StatusCode::InternalError
        );
        assert_eq!(
            peek_last_error(),
            "AudioInput or AudioState resource or world not found"
        );
        assert_eq!(
            acacia_audio_input_stop_monitor(session, 0, 0),
            StatusCode::InternalError
        );
    })
    .expect("no world is bound");

    assert_eq!(acacia_audio_input_get_permission(), FFI_ERROR_BOOL);
    assert_eq!(peek_last_error(), "AudioInput resource or world not found");
    assert_eq!(
        acacia_audio_input_request_permission(),
        StatusCode::InternalError
    );
    assert_eq!(start_default(), StatusCode::InternalError);
    assert_eq!(acacia_audio_input_stop(session), StatusCode::InternalError);
    assert_eq!(acacia_audio_input_is_capturing(session), FFI_ERROR_BOOL);
    let mut format = idle_format();
    assert_eq!(
        acacia_audio_input_get_format(session, Out::from(&mut format)),
        -1
    );
    assert_eq!(format.channels, 7);
    for read in [
        acacia_audio_input_get_device_id,
        acacia_audio_input_get_device_name,
        acacia_audio_input_get_error,
    ] {
        // SAFETY: a null buffer with capacity 0 only asks for the length.
        assert_eq!(unsafe { read(session, null_mut(), 0) }, -1);
    }
    assert_eq!(acacia_audio_input_available_frames(session), -1);
    let mut samples = [1.0_f32; 4];
    assert_eq!(
        read_into(session, &mut samples).0,
        StatusCode::InternalError
    );
    assert_eq!(samples, [1.0; 4]);
    let mut position = FfiAudioInputPosition {
        captured: 7,
        consumed: 7,
        dsp_sample: 7,
    };
    assert_eq!(
        acacia_audio_input_get_position(session, Out::from(&mut position)),
        StatusCode::InternalError
    );
    let mut diagnostics = FfiAudioInputDiagnostics {
        overflow_frames: 7,
        overflows: 7,
        monitor_overflow_frames: 7,
        monitor_underrun_frames: 7,
    };
    assert_eq!(
        acacia_audio_input_get_diagnostics(session, Out::from(&mut diagnostics)),
        StatusCode::InternalError
    );
    assert_eq!(
        monitor_with(session, 1.0, 0, 20, &mut voice),
        StatusCode::InternalError
    );
    assert_eq!(
        acacia_audio_input_stop_monitor(session, 0, 0),
        StatusCode::InternalError
    );
    assert_eq!(
        acacia_audio_input_get_monitor_voice(session, Out::from(&mut voice)),
        -1
    );
    assert_eq!(voice, u32::MAX, "no voice was written");
}

#[cfg(feature = "wav")]
#[path = "exports_file_recording.rs"]
mod file_recording;
#[cfg(not(target_arch = "wasm32"))]
#[path = "exports_format.rs"]
mod format_changes;
