//! The capture exports over a world holding the mixer. The tap is fed by
//! hand, the way the render thread feeds it, so every test knows exactly
//! what reached the file.

#[cfg(feature = "wav")]
use std::path::PathBuf;
use std::ptr::null_mut;

use acacia_ecs::world::World;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiAudioCaptureStatus, StatusCode};
use crossbeam_channel::Receiver;

use crate::config::AudioConfig;
use crate::ffi::{
    FFI_ERROR_BOOL, acacia_audio_mixer_get_capture_error, acacia_audio_mixer_get_capture_status,
    acacia_audio_mixer_is_capture_running, acacia_audio_mixer_set_capture_paused,
    acacia_audio_mixer_start_capture, acacia_audio_mixer_stop_capture,
};
#[cfg(feature = "wav")]
use crate::mixer::analysis::AudioAnalyzer;
use crate::{AudioCommand, AudioMixer, AudioState};

#[cfg(feature = "wav")]
const RATE: u32 = 48_000;
const FLOAT32: u8 = 1;

/// A world holding the default mixer; its commands land on the receiver.
fn mixer_world() -> (World, Receiver<AudioCommand>) {
    let config = AudioConfig::default();
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let audio = AudioState::new(sender, &config);
    let mut world = World::new();
    world.insert_resource(AudioMixer::new(&audio, &config).unwrap());
    (world, receiver)
}

/// The tap the last start sent for the master bus, in the capture's slot.
#[cfg(feature = "wav")]
fn take_tap(receiver: &Receiver<AudioCommand>) -> Option<Box<dyn AudioAnalyzer>> {
    match receiver.try_recv().expect("an analyzer command") {
        AudioCommand::SetBusAnalyzer {
            bus,
            slot,
            analyzer,
        } => {
            assert_eq!((bus.0, slot), (0, 2));
            analyzer
        }
        other => panic!("unexpected {other:?}"),
    }
}

/// A file of its own for `name`, gone after the test.
#[cfg(feature = "wav")]
struct Scratch(PathBuf);

#[cfg(feature = "wav")]
impl Scratch {
    fn new(name: &str) -> Self {
        let file = format!("acacia-ffi-capture-{}-{name}.wav", std::process::id());
        Self(std::env::temp_dir().join(file))
    }

    fn path(&self) -> &str {
        self.0.to_str().expect("a UTF-8 temp dir")
    }
}

#[cfg(feature = "wav")]
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn start(bus: u32, path: &str, format: u8, buffer_ms: u32) -> StatusCode {
    // SAFETY: `path` is readable for the length passed with it.
    unsafe {
        acacia_audio_mixer_start_capture(bus, path.as_ptr(), path.len() as i32, format, buffer_ms)
    }
}

/// A status no call writes, to tell a written one apart.
const UNWRITTEN: FfiAudioCaptureStatus = FfiAudioCaptureStatus {
    frames: 7,
    dropped_frames: 7,
    finished: 7,
    has_error: 7,
    paused: 7,
};

/// The status a stop or a status read wrote, `None` for 0; anything else
/// is returned as the error it is.
fn written(
    call: extern "C" fn(u32, Out<'_, FfiAudioCaptureStatus>) -> i32,
    bus: u32,
) -> Result<Option<FfiAudioCaptureStatus>, i32> {
    let mut out = UNWRITTEN;
    match call(bus, Out::from(&mut out)) {
        1 => Ok(Some(out)),
        0 => Ok(None),
        other => Err(other),
    }
}

/// (frames, dropped frames, finished, has error) of a stop.
#[cfg(feature = "wav")]
fn stop(bus: u32) -> Option<(u64, u64, u8, u8)> {
    written(acacia_audio_mixer_stop_capture, bus)
        .expect("a stop that answers")
        .map(fields)
}

#[cfg(feature = "wav")]
fn status(bus: u32) -> Option<(u64, u64, u8, u8)> {
    written(acacia_audio_mixer_get_capture_status, bus)
        .expect("a status read that answers")
        .map(fields)
}

#[cfg(feature = "wav")]
fn fields(status: FfiAudioCaptureStatus) -> (u64, u64, u8, u8) {
    (
        status.frames,
        status.dropped_frames,
        status.finished,
        status.has_error,
    )
}

/// The two-call text protocol: the length first, then the bytes.
#[cfg(feature = "wav")]
fn error_text(bus: u32) -> String {
    // SAFETY: a null buffer with capacity 0 only asks for the length.
    let len = unsafe { acacia_audio_mixer_get_capture_error(bus, null_mut(), 0) };
    assert!(len >= 0, "capture error length read failed");
    let mut bytes = vec![0u8; len as usize];
    assert_eq!(
        // SAFETY: `bytes` is writable for the `len` bytes passed with it.
        unsafe { acacia_audio_mixer_get_capture_error(bus, bytes.as_mut_ptr(), len) },
        len
    );
    String::from_utf8(bytes).unwrap()
}

/// `frames` stereo frames: a ramp on the left, its mirror on the right.
#[cfg(feature = "wav")]
fn ramp(frames: usize) -> Vec<f32> {
    (0..frames)
        .flat_map(|frame| {
            let value = (frame % 100) as f32 / 200.0;
            [value, -value]
        })
        .collect()
}

#[cfg(feature = "wav")]
#[test]
fn a_capture_crosses_from_start_to_a_finished_file() {
    let (mut world, receiver) = mixer_world();
    let file = Scratch::new("crossed");
    let samples = ramp(480);
    enter_world(&mut world, |_| {
        assert_eq!(acacia_audio_mixer_is_capture_running(0), 0);
        assert_eq!(status(0), None);
        assert_eq!(start(0, file.path(), FLOAT32, 1000), StatusCode::Ok);
        assert_eq!(acacia_audio_mixer_is_capture_running(0), 1);
        assert_eq!(status(0), Some((0, 0, 0, 0)));
        assert_eq!(error_text(0), "");

        let mut tap = take_tap(&receiver).expect("a tap to install");
        tap.analyze(&samples, 2, RATE, 0);
        // A block of another shape is dropped and counted.
        tap.analyze(&samples, 2, 44_100, 480);

        // A null status leaves the capture running: once stopped, it could not
        // report where it ended.
        assert_eq!(acacia_audio_mixer_stop_capture(0, Out::null()), -1);
        assert_eq!(peek_last_error(), "out: null pointer");
        assert_eq!(acacia_audio_mixer_is_capture_running(0), 1);

        assert_eq!(stop(0), Some((480, 480, 1, 0)));
        assert!(take_tap(&receiver).is_none());
        assert_eq!(acacia_audio_mixer_is_capture_running(0), 0);
        assert_eq!(status(0), None);
        assert_eq!(stop(0), None);
    })
    .expect("no world is bound");

    let mut reader = hound::WavReader::open(&file.0).expect("a finished file");
    let spec = reader.spec();
    assert_eq!(
        (spec.channels, spec.sample_rate, spec.bits_per_sample),
        (2, RATE, 32)
    );
    let saved: Vec<f32> = reader.samples::<f32>().map(Result::unwrap).collect();
    assert_eq!(saved, samples);
}

#[cfg(feature = "wav")]
#[test]
fn bad_capture_calls_fail_before_a_file_exists() {
    let (mut world, receiver) = mixer_world();
    let file = Scratch::new("refused");
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_audio_mixer_set_capture_paused(0, 1),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_mixer_set_capture_paused(99, 1),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_mixer_set_capture_paused(0, 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "capture paused must be 0 or 1");

        assert_eq!(start(0, file.path(), 2, 1000), StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), "audio capture format must be 0 or 1");
        assert_eq!(
            start(0, file.path(), FLOAT32, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            start(99, file.path(), FLOAT32, 1000),
            StatusCode::InvalidArgument
        );
        assert_eq!(start(0, "", FLOAT32, 1000), StatusCode::InvalidArgument);
        assert_eq!(
            // SAFETY: the export refuses the null path before reading it.
            unsafe { acacia_audio_mixer_start_capture(0, std::ptr::null(), 4, FLOAT32, 1000) },
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), "path: null pointer with length 4");
        let unwritable = std::env::temp_dir()
            .join("acacia-ffi-capture-no-such-dir")
            .join("take.wav");
        assert_eq!(
            start(0, unwritable.to_str().unwrap(), FLOAT32, 1000),
            StatusCode::InvalidArgument
        );
        assert!(!file.0.exists());
        assert!(receiver.is_empty());

        // An unknown bus runs no capture, as in Rust, but cannot be stopped.
        assert_eq!(acacia_audio_mixer_is_capture_running(99), 0);
        assert_eq!(status(99), None);
        assert_eq!(error_text(99), "");
        assert_eq!(written(acacia_audio_mixer_stop_capture, 99), Err(-1));
        assert_eq!(acacia_audio_mixer_get_capture_status(0, Out::null()), -1);
        assert_eq!(
            // SAFETY: the export refuses the negative capacity before any write.
            unsafe { acacia_audio_mixer_get_capture_error(0, null_mut(), -1) },
            -1
        );
    })
    .expect("no world is bound");
}

/// A real disk failure: `/dev/full` takes the header into the writer's
/// buffer and refuses the first flush.
#[cfg(all(feature = "wav", target_os = "linux"))]
#[test]
fn a_failed_writer_reports_its_error_while_running_and_when_stopped() {
    use std::time::{Duration, Instant};

    let (mut world, receiver) = mixer_world();
    enter_world(&mut world, |_| {
        assert_eq!(start(0, "/dev/full", FLOAT32, 1000), StatusCode::Ok);
        let mut tap = take_tap(&receiver).expect("a tap to install");
        // More than the writer buffers, so it flushes and fails.
        tap.analyze(&ramp(4800), 2, RATE, 0);
        let deadline = Instant::now() + Duration::from_secs(5);
        let failed = loop {
            let current = status(0).expect("a capture that stays until stopped");
            if current.2 == 1 || Instant::now() > deadline {
                break current;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!((failed.2, failed.3), (1, 1));
        let message = error_text(0);
        assert!(!message.is_empty());
        assert_eq!(acacia_audio_mixer_is_capture_running(0), 1);

        let stopped = stop(0).expect("a capture to stop");
        assert_eq!((stopped.2, stopped.3), (1, 1));
        assert_eq!(peek_last_error(), message);
    })
    .expect("no world is bound");
}

#[cfg(feature = "wav")]
#[test]
fn every_capture_export_fails_without_the_mixer() {
    let file = Scratch::new("no-mixer");
    assert_eq!(
        acacia_audio_mixer_set_capture_paused(0, 1),
        StatusCode::InternalError
    );

    assert_eq!(
        start(0, file.path(), FLOAT32, 1000),
        StatusCode::InternalError
    );
    assert!(!file.0.exists());
    assert_eq!(written(acacia_audio_mixer_stop_capture, 0), Err(-1));
    assert_eq!(acacia_audio_mixer_is_capture_running(0), FFI_ERROR_BOOL);
    assert_eq!(written(acacia_audio_mixer_get_capture_status, 0), Err(-1));
    assert_eq!(
        // SAFETY: a null buffer with capacity 0 only asks for the length.
        unsafe { acacia_audio_mixer_get_capture_error(0, null_mut(), 0) },
        -1
    );
}

#[cfg(not(feature = "wav"))]
#[test]
fn every_capture_call_names_the_build_knob_without_wav() {
    let (mut world, _receiver) = mixer_world();
    let knob = "bus capture requires the audio_wav build feature";
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_audio_mixer_set_capture_paused(0, 1),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), knob);

        assert_eq!(
            start(0, "take.wav", FLOAT32, 1000),
            StatusCode::InvalidArgument
        );
        assert_eq!(peek_last_error(), knob);
        assert_eq!(written(acacia_audio_mixer_stop_capture, 0), Err(-1));
        assert_eq!(peek_last_error(), knob);
        assert_eq!(acacia_audio_mixer_is_capture_running(0), FFI_ERROR_BOOL);
        assert_eq!(written(acacia_audio_mixer_get_capture_status, 0), Err(-1));
        assert_eq!(
            // SAFETY: a null buffer with capacity 0 only asks for the length.
            unsafe { acacia_audio_mixer_get_capture_error(0, null_mut(), 0) },
            -1
        );
        assert_eq!(peek_last_error(), knob);
    })
    .expect("no world is bound");
}

#[cfg(feature = "wav")]
#[test]
fn capture_pause_status_and_resume_cross_the_abi() {
    let (mut world, receiver) = mixer_world();
    let file = Scratch::new("pause");
    enter_world(&mut world, |_| {
        assert_eq!(start(0, file.path(), FLOAT32, 1000), StatusCode::Ok);
        let mut tap = take_tap(&receiver).unwrap();
        tap.analyze(&[0.25, -0.25], 2, RATE, 0);
        assert_eq!(acacia_audio_mixer_set_capture_paused(0, 1), StatusCode::Ok);
        assert_eq!(
            written(acacia_audio_mixer_get_capture_status, 0)
                .unwrap()
                .unwrap()
                .paused,
            1
        );
        tap.analyze(&[0.5, -0.5], 2, RATE, 1);
        assert_eq!(acacia_audio_mixer_set_capture_paused(0, 0), StatusCode::Ok);
        tap.analyze(&[0.75, -0.75], 2, RATE, 2);
        assert_eq!(acacia_audio_mixer_set_capture_paused(0, 1), StatusCode::Ok);
        let status = written(acacia_audio_mixer_stop_capture, 0)
            .unwrap()
            .unwrap();
        assert_eq!(
            (
                status.frames,
                status.dropped_frames,
                status.paused,
                status.finished
            ),
            (2, 0, 0, 1)
        );
    })
    .expect("no world is bound");
    let saved: Vec<f32> = hound::WavReader::open(&file.0)
        .unwrap()
        .samples::<f32>()
        .map(Result::unwrap)
        .collect();
    assert_eq!(saved, [0.25, -0.25, 0.75, -0.75]);
}
