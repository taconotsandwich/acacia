use super::*;
use std::ptr::null_mut;

#[cfg(feature = "wav")]
#[test]
fn file_recording_ffi_consumes_only_valid_finishes_and_rejects_stale_handles() {
    use acacia_audio_mixer::mixer::analysis::AudioAnalyzer;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("ffi.wav");
    let (mut tap, recording) = acacia_audio_mixer::pcm::file_recording::start(
        &path,
        acacia_audio_mixer::pcm::AudioPcmFormat {
            sample_rate: 48_000,
            channels: 1,
        },
        std::sync::Arc::new(acacia_audio_mixer::clock::DspClock::new(48_000)),
        AudioFileRecordingOptions::default(),
        None,
    )
    .unwrap();
    let mut registry = ManagedSubscriptions::default();
    let id = registry.insert_file_recording(recording);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(registry);
    let mut status = FfiAudioFileRecordingStatus {
        frames: 7,
        max_frames: 7,
        dropped_frames: 7,
        queue_dropped_frames: 7,
        discontinuities: 7,
        finished: 7,
        limit_reached: 7,
        has_error: 7,
    };
    enter_world(&mut world, |_| {
        tap.analyze(&[0.25; 4], 1, 48_000, 77);
        let mut format = FfiAudioPcmFormat {
            sample_rate: 0,
            channels: 0,
        };
        assert_eq!(
            acacia_audio_file_recording_get_format(id, Out::from(&mut format)),
            StatusCode::Ok
        );
        assert_eq!((format.sample_rate, format.channels), (48_000, 1));
        assert_eq!(
            acacia_audio_file_recording_finish(id, Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_audio_file_recording_stop(id), StatusCode::Ok);
        assert_eq!(
            acacia_audio_file_recording_get_status(id, Out::from(&mut status)),
            StatusCode::Ok
        );
        assert_eq!(
            // SAFETY: a null buffer with capacity 0 only asks for the length.
            unsafe { acacia_audio_file_recording_get_error(id, null_mut(), 0) },
            0
        );
        assert_eq!(
            acacia_audio_file_recording_finish(id, Out::from(&mut status)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_file_recording_stop(id),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_audio_file_recording_release(id),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
    assert_eq!(
        (status.frames, status.finished, status.has_error),
        (4, 1, 0)
    );
    assert_eq!(
        acacia_audio_file_recording_stop(id),
        StatusCode::InternalError
    );
    assert_eq!(hound::WavReader::open(path).unwrap().duration(), 4);
}

#[cfg(not(feature = "wav"))]
#[test]
fn file_recording_exports_report_the_disabled_feature() {
    assert_eq!(
        // SAFETY: the disabled export refuses before reading the null path.
        unsafe {
            acacia_audio_input_start_file_recording(0, std::ptr::null(), 0, 1, 1000, 1, Out::null())
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_audio_file_recording_get_format(0, Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_audio_file_recording_get_status(0, Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        // SAFETY: the disabled export refuses before writing the null buffer.
        unsafe { acacia_audio_file_recording_get_error(0, null_mut(), 0) },
        -1
    );
    assert_eq!(
        acacia_audio_file_recording_stop(0),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_audio_file_recording_finish(0, Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(
        acacia_audio_file_recording_release(0),
        StatusCode::InvalidArgument
    );
}
