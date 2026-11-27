use super::*;
use acacia_audio_io::AudioInput;
use acacia_audio_io::AudioInputSession;

#[test]
fn ffi_reports_optional_drift_status_and_rejects_invalid_configuration() {
    use crate::device::input::{acacia_audio_input_get_monitor_drift, acacia_audio_input_monitor};
    use crate::ffi_types::FfiAudioInputDriftStatus;
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::abi::Out;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    let (_writer, reader) = ring(4800, 1, &clock(48_000));
    let session = AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
    let mut input = AudioInput::new();
    let id = input.retain_managed(session).0;
    let (sender, _commands) = crossbeam_channel::bounded(8);
    let audio = acacia_audio_device::AudioState::new(
        sender,
        &acacia_audio_mixer::config::AudioConfig::default(),
    );
    let mut world = acacia_ecs::world::World::new();
    world.insert_resource(input);
    world.insert_resource(audio);
    enter_world(&mut world, |_| {
        let mut status = FfiAudioInputDriftStatus {
            correction_ppm: 7.0,
            buffered_frames: 7,
            target_frames: 7,
            limited: 7,
        };
        assert_eq!(
            acacia_audio_input_get_monitor_drift(id, Out::from(&mut status)),
            0
        );
        assert_eq!(status.target_frames, 7);
        let mut voice = 0;
        let monitor = |max_ppm, response_seconds, voice: &mut u32| {
            // SAFETY: no concurrency options are passed, so no group is read.
            unsafe {
                acacia_audio_input_monitor(
                    id,
                    0,
                    1.0,
                    128,
                    0,
                    0,
                    20,
                    max_ppm,
                    response_seconds,
                    None,
                    Out::from(voice),
                )
            }
        };
        assert_eq!(monitor(500.0, 3.0, &mut voice), StatusCode::Ok);
        assert_eq!(
            acacia_audio_input_get_monitor_drift(id, Out::from(&mut status)),
            1
        );
        assert_eq!(status.target_frames, 960);
        assert_eq!(status.correction_ppm, 0.0);
        assert_eq!(status.limited, 0);
        assert_eq!(acacia_audio_input_get_monitor_drift(id, Out::null()), -1);
        let running = voice;
        assert_eq!(
            monitor(f32::NAN, 3.0, &mut voice),
            StatusCode::InvalidArgument
        );
        assert_eq!(voice, running);
        assert_eq!(
            acacia_audio_input_get_monitor_drift(id, Out::from(&mut status)),
            1
        );
        assert_eq!(monitor(0.0, 0.0, &mut voice), StatusCode::Ok);
        assert_eq!(
            acacia_audio_input_get_monitor_drift(id, Out::from(&mut status)),
            0
        );
    })
    .expect("no world is bound");
}
