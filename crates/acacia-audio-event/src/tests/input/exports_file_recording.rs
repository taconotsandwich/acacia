use super::*;
use acacia_audio_device::ffi::file_recording::{
    acacia_audio_file_recording_finish, acacia_audio_input_start_file_recording,
};
use acacia_scripting_core::FfiAudioFileRecordingStatus;

#[test]
fn input_file_recording_is_independent_and_invalid_starts_leave_no_files() {
    let (mut world, mut writer, session) = capturing_world(1);
    world.insert_resource(acacia_audio_device::pcm::ManagedSubscriptions::default());
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("input.wav");
    let text = path.to_str().unwrap();
    let mut samples = [0.0; 3];
    enter_world(&mut world, |_| {
        let mut id = 77;
        for (format, max_frames, null_out) in [(2, 16, false), (1, 0, false), (1, 16, true)] {
            let out = if null_out {
                Out::null()
            } else {
                Out::from(&mut id)
            };
            assert_eq!(
                // SAFETY: `text` is readable for the length passed with it.
                unsafe {
                    acacia_audio_input_start_file_recording(
                        session,
                        text.as_ptr(),
                        text.len() as i32,
                        format,
                        1000,
                        max_frames,
                        out,
                    )
                },
                StatusCode::InvalidArgument
            );
            assert!(!path.exists());
        }
        assert_eq!(id, 77);
        assert_eq!(
            // SAFETY: `text` is readable for the length passed with it.
            unsafe {
                acacia_audio_input_start_file_recording(
                    session,
                    text.as_ptr(),
                    text.len() as i32,
                    1,
                    1000,
                    16,
                    Out::from(&mut id),
                )
            },
            StatusCode::Ok
        );
        writer.write(&[0.25, 0.5, 0.75]);
        let mut read = read_sentinel();
        assert_eq!(
            // SAFETY: `samples` holds the three floats passed with it.
            unsafe {
                acacia_audio_input_read(session, samples.as_mut_ptr(), 3, Out::from(&mut read))
            },
            StatusCode::Ok
        );
        assert_eq!(samples, [0.25, 0.5, 0.75]);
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
        assert_eq!(
            acacia_audio_file_recording_finish(id, Out::from(&mut status)),
            StatusCode::Ok
        );
        assert_eq!(status.frames, 3);
        assert_eq!(acacia_audio_input_is_capturing(session), 1);
    })
    .expect("no world is bound");
    assert_eq!(
        hound::WavReader::open(&path)
            .unwrap()
            .into_samples::<f32>()
            .collect::<Result<Vec<_>, _>>()
            .unwrap(),
        samples
    );
}
