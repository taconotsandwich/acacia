use super::*;
use acacia_audio_io::AudioInput;
use acacia_audio_io::AudioInputSession;

#[test]
fn managed_input_subscriptions_read_independently_through_the_common_abi() {
    use crate::ffi_types::FfiAudioPcmRead;
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::abi::Out;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    let (mut writer, reader) = ring(32, 1, &clock(48_000));
    let session = AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
    let mut input = AudioInput::new();
    let session_id = input.retain_managed(session);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(input);
    world.insert_resource(acacia_audio_pcm::managed::ManagedSubscriptions::default());
    let mut out = [0.0; 4];
    let mut info = FfiAudioPcmRead {
        source_frame: 0,
        host_time_nanos: 0,
        dsp_sample: 0,
        dropped_frames: 0,
        frames: 0,
        dsp_sample_rate: 0,
        discontinuous: 0,
        timestamp_source: 0,
    };
    enter_world(&mut world, |_| {
        let mut id = 0;
        assert_eq!(
            crate::device::pcm::acacia_audio_input_subscribe_pcm(
                session_id.0,
                8,
                Out::from(&mut id)
            ),
            StatusCode::Ok
        );
        writer.write(&[0.5; 4]);
        assert_eq!(
            // SAFETY: `out` is writable for the 4 floats passed with it.
            unsafe {
                crate::device::pcm::acacia_audio_pcm_read(
                    id,
                    out.as_mut_ptr(),
                    4,
                    Out::from(&mut info),
                )
            },
            StatusCode::Ok
        );
        assert_eq!(
            crate::device::input::acacia_audio_input_stop(session_id.0),
            StatusCode::Ok
        );
        assert_eq!(
            crate::device::pcm::acacia_audio_pcm_release(id),
            StatusCode::Ok
        );
    })
    .expect("no world is bound");
    assert_eq!(out, [0.5; 4]);
    assert_eq!(info.frames, 4);
}
