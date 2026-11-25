use super::*;
use acacia_audio_clock::AudioClock;
use acacia_audio_core::AudioError;
use acacia_audio_io::AudioInput;
#[cfg(feature = "ffi")]
use acacia_audio_io::AudioInputSession;
use acacia_audio_mixer::input::AudioInputProcessingOptionsInternal as _;
use acacia_audio_mixer::input::AudioInputProcessingVerificationInternal;
use acacia_audio_mixer::{
    input::processing::AudioInputProcessingCapabilities,
    input::processing::AudioInputProcessingMode, input::processing::AudioInputProcessingOptions,
    input::processing::AudioInputProcessingStatus, input::types::AudioInputOptions,
};

#[test]
fn shared_echo_processing_preserves_hard_requirements_across_captures() {
    use AudioInputProcessingMode::{Disabled, Preferred, RequireDisabled, Required};
    let decide = |modes: &[AudioInputProcessingMode]| {
        acacia_audio_io::input::processing::shared_echo_preference(modes.iter().copied())
    };
    assert!(!decide(&[]).unwrap());
    assert!(!decide(&[Disabled, Disabled]).unwrap());
    assert!(decide(&[Disabled, Preferred]).unwrap());
    assert!(decide(&[Required, Disabled]).unwrap());
    assert!(!decide(&[Preferred, RequireDisabled]).unwrap());
    assert!(!decide(&[RequireDisabled, Disabled, Preferred]).unwrap());
    assert!(decide(&[Required, RequireDisabled]).is_err());
    assert!(decide(&[RequireDisabled, Preferred, Required]).is_err());
    assert!(decide(&[Required, Required, Preferred]).unwrap());
}

#[test]
fn required_processing_needs_both_a_control_and_confirmation() {
    use AudioInputProcessingMode::{Disabled, Preferred, RequireDisabled, Required};
    use acacia_audio_mixer::input::processing::AudioInputProcessingState::{
        Disabled as Off, Enabled, Unknown,
    };
    let available = AudioInputProcessingCapabilities {
        echo_cancellation: true,
        noise_suppression: true,
        automatic_gain_control: true,
    };
    for (mode, expected) in [(Required, Enabled), (RequireDisabled, Off)] {
        for field in 0..3 {
            let mut options = AudioInputProcessingOptions::default();
            match field {
                0 => options.echo_cancellation = mode,
                1 => options.noise_suppression = mode,
                _ => options.automatic_gain_control = mode,
            }
            assert!(options.validate_capabilities(available).is_ok());
            assert!(options.validate_capabilities(Default::default()).is_err());
            for state in [Unknown, Off, Enabled] {
                let actual = AudioInputProcessingStatus {
                    echo_cancellation: state,
                    noise_suppression: state,
                    automatic_gain_control: state,
                };
                assert_eq!(options.verify(actual).is_ok(), state == expected);
            }
        }
    }
    for mode in [Disabled, Preferred] {
        let options = AudioInputProcessingOptions {
            echo_cancellation: mode,
            noise_suppression: mode,
            automatic_gain_control: mode,
        };
        assert!(options.validate_capabilities(Default::default()).is_ok());
        assert!(options.verify(Default::default()).is_ok());
    }
}

#[test]
#[cfg(not(target_os = "ios"))]
fn unsupported_required_processing_fails_before_opening_a_device() {
    let mut input = AudioInput::new();
    let options = AudioInputOptions {
        processing: AudioInputProcessingOptions {
            echo_cancellation: AudioInputProcessingMode::Required,
            ..Default::default()
        },
        ..Default::default()
    };
    assert!(matches!(
        input.open(
            &options,
            &AudioClock(clock(48_000)),
            &acacia_audio_core::AudioMemory::default()
        ),
        Err(AudioError::InvalidParameter {
            name: "echo_cancellation",
            ..
        })
    ));
    assert!(input.sessions.is_empty());
}

#[cfg(all(feature = "ffi", not(target_os = "ios")))]
#[test]
fn ffi_reports_unknown_native_processing_and_preserves_error_outputs() {
    use acacia_audio_device::ffi::{
        input::acacia_audio_input_open,
        input_processing::{
            acacia_audio_input_get_processing_capabilities,
            acacia_audio_input_get_processing_status,
        },
    };
    use acacia_scripting_core::abi::Out;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    use acacia_scripting_core::{
        FfiAudioInputProcessingCapabilities, FfiAudioInputProcessingStatus, StatusCode,
    };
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
    let mut input = AudioInput::new();
    let idle = input.retain_managed(idle_session()).0;
    let mut world = acacia_ecs::world::World::new();
    world.insert_resource(input);
    world.insert_resource(AudioClock(clock(48_000)));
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
        let session =
            AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
        let id = scope.with_mut(|world| world.resource_mut::<AudioInput>().retain_managed(session));
        assert_eq!(
            acacia_audio_input_get_processing_status(id.0, Out::from(&mut status)),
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
        assert_eq!(
            acacia_audio_input_get_processing_status(id.0, Out::null()),
            -1
        );
    })
    .expect("no world is bound");
}
