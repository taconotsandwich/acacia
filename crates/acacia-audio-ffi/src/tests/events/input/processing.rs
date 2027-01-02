use super::*;
use acacia_audio_clock::AudioClock;
use acacia_audio_clock::AudioClockInternal as _;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_io::AudioInput;
use acacia_audio_io::AudioInputSession;

#[test]
fn ffi_reports_unknown_native_processing_and_preserves_error_outputs() {
    use crate::device::{
        input::acacia_audio_input_open,
        input_processing::{acacia_audio_input_get_processing_capabilities, acacia_audio_input_get_processing_status},
    };
    use crate::ffi_types::{FfiAudioInputProcessingCapabilities, FfiAudioInputProcessingStatus};
    use acacia_ffi_abi::Out;
    use acacia_scripting_core::StatusCode;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    let mut capabilities = FfiAudioInputProcessingCapabilities {
        echo_cancellation: 7,
        noise_suppression: 7,
        automatic_gain_control: 7,
    };
    assert_eq!(
        acacia_audio_input_get_processing_capabilities(Out::from(&mut capabilities)),
        StatusCode::Ok
    );
    assert_eq!(
        (
            capabilities.echo_cancellation,
            capabilities.noise_suppression,
            capabilities.automatic_gain_control
        ),
        (0, 0, 0)
    );
    let mut input = AudioInput::default();
    let idle = acacia_audio_io::engine::retain_managed_input(&mut input, idle_session()).raw();
    let mut world = acacia_ecs::world::World::new();
    world.insert_resource(input);
    world.insert_resource(AudioClock::from_dsp(clock(48_000)));
    let mut status = FfiAudioInputProcessingStatus {
        echo_cancellation: 7,
        noise_suppression: 7,
        automatic_gain_control: 7,
    };
    let memory = InputMemoryHandle::new();
    let open = |echo_cancellation, opened: &mut u64| {
        // SAFETY: a null device with length 0 reads nothing.
        unsafe {
            acacia_audio_input_open(
                memory.0,
                std::ptr::null(),
                0,
                1,
                -1,
                0,
                500,
                0,
                echo_cancellation,
                0,
                0,
                Out::from(opened),
            )
        }
    };
    enter_world(&mut world, |scope| {
        assert_eq!(
            acacia_audio_input_get_processing_status(idle, Out::from(&mut status)),
            0
        );
        assert_eq!(status.echo_cancellation, 7);
        let mut opened = 99;
        assert_eq!(open(4, &mut opened), StatusCode::InvalidArgument);
        assert_eq!(opened, 99);
        assert_eq!(open(2, &mut opened), StatusCode::InvalidArgument);
        assert_eq!(opened, 99);
        let (_writer, reader) = ring(256, 1, &clock(48_000));
        let session = AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
        let id = scope.with_mut(|world| {
            acacia_audio_io::engine::retain_managed_input(&mut world.resource_mut::<AudioInput>(), session)
        });
        assert_eq!(
            acacia_audio_input_get_processing_status(id.raw(), Out::from(&mut status)),
            1
        );
        assert_eq!(
            (
                status.echo_cancellation,
                status.noise_suppression,
                status.automatic_gain_control
            ),
            (0, 0, 0)
        );
        assert_eq!(acacia_audio_input_get_processing_status(id.raw(), Out::null()), -1);
    })
    .expect("no world is bound");
}
