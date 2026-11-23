use super::*;
use acacia_scripting_core::FfiAudioCaptureStatus;

#[test]
fn command_replay_file_export_retries_after_io_failure_and_retains_the_capture() {
    let directory = std::env::temp_dir().join(format!(
        "acacia-replay-ffi-{}",
        acacia_scripting_core::handle_ids::alloc_handle()
    ));
    std::fs::create_dir(&directory).unwrap();
    let source = directory.join("source.wav");
    let destination = directory.join("copy.wav");
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    run.control
        .start_capture(
            BusId(0),
            &source,
            &acacia_audio_mixer::mixer::capture::AudioCaptureOptions {
                format: acacia_audio_mixer::mixer::capture::AudioCaptureFormat::Float32,
                buffer_ms: 1000,
            },
        )
        .unwrap();
    run.play();
    run.render(37);
    run.control.set_capture_paused(BusId(0), true).unwrap();
    run.render(7);
    run.control.stop_capture(BusId(0)).unwrap();
    run.render(1);
    capture.stop();
    let log = capture.snapshot();
    let analyzer = ids(&log)[0];
    let job = replay(&log);
    let path = destination.to_str().unwrap().as_bytes();
    let mut status = FfiAudioCaptureStatus {
        frames: 7,
        dropped_frames: 7,
        finished: 7,
        has_error: 7,
        paused: 7,
    };
    // SAFETY: `path` is readable for its length.
    let result = unsafe {
        acacia_audio_command_replay_export_capture(
            job,
            analyzer,
            path.as_ptr(),
            path.len() as i32,
            Out::from(&mut status),
        )
    };
    assert_eq!(result, StatusCode::InvalidArgument);
    assert!(!destination.exists());
    finish(job);
    let missing = directory.join("missing/copy.wav");
    let missing_path = missing.to_str().unwrap().as_bytes();
    // SAFETY: `missing_path` is readable for its length.
    let result = unsafe {
        acacia_audio_command_replay_export_capture(
            job,
            analyzer,
            missing_path.as_ptr(),
            missing_path.len() as i32,
            Out::from(&mut status),
        )
    };
    assert_eq!(result, StatusCode::InvalidArgument);
    // SAFETY: `path` is readable for its length.
    let result = unsafe {
        acacia_audio_command_replay_export_capture(
            job,
            analyzer,
            path.as_ptr(),
            path.len() as i32,
            Out::null(),
        )
    };
    assert_eq!(result, StatusCode::InvalidArgument);
    assert!(!destination.exists());
    for _ in 0..2 {
        // SAFETY: `path` is readable for its length.
        let result = unsafe {
            acacia_audio_command_replay_export_capture(
                job,
                analyzer,
                path.as_ptr(),
                path.len() as i32,
                Out::from(&mut status),
            )
        };
        assert_eq!(result, StatusCode::Ok);
        assert_eq!(status.frames, 37);
        assert_eq!(
            std::fs::read(&source).unwrap(),
            std::fs::read(&destination).unwrap()
        );
    }
    assert_eq!(acacia_audio_command_replay_release(job), StatusCode::Ok);
    fixture(
        "audio-command-file.json",
        serde_json::json!({"log": log, "analyzer": analyzer, "wave": std::fs::read(&source).unwrap()}),
    );
    std::fs::remove_dir_all(directory).unwrap();
}
