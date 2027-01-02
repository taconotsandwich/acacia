use super::*;
use acacia_audio_clock::AudioClock;
use acacia_audio_clock::AudioClockInternal as _;
use acacia_audio_core::AudioError;
use acacia_audio_io::AudioInput;
use acacia_audio_mixer::input::AudioInputProcessingOptionsInternal as _;
use acacia_audio_mixer::input::AudioInputProcessingVerificationInternal;
use acacia_audio_mixer::{
    input::processing::AudioInputProcessingCapabilities, input::processing::AudioInputProcessingMode,
    input::processing::AudioInputProcessingOptions, input::processing::AudioInputProcessingStatus,
    input::types::AudioInputOptions,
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
    use acacia_audio_mixer::input::processing::AudioInputProcessingState::{Disabled as Off, Enabled, Unknown};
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
    let mut input = AudioInput::default();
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
            &AudioClock::from_dsp(clock(48_000)),
            &acacia_audio_core::AudioMemory::default()
        ),
        Err(AudioError::InvalidParameter {
            name: "echo_cancellation",
            ..
        })
    ));
    assert!(input.sessions.is_empty());
}
