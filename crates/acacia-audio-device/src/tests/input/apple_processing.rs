use super::*;
use acacia_audio_mixer::input::processing::AudioInputProcessingMode as Mode;
use acacia_audio_mixer::input::processing::AudioInputProcessingOptions as Options;
use acacia_audio_mixer::input::processing::AudioInputProcessingState as State;
use acacia_audio_mixer::input::processing::AudioInputProcessingStatus as Status;

#[test]
fn session_reservation_rejects_conflicts_before_changing_echo_preference() {
    for gain in [Mode::Required, Mode::RequireDisabled] {
        let active = Options {
            echo_cancellation: Mode::Required,
            noise_suppression: Mode::Required,
            automatic_gain_control: gain,
        };
        for conflicting in [
            Options {
                echo_cancellation: Mode::RequireDisabled,
                ..Default::default()
            },
            Options {
                noise_suppression: Mode::RequireDisabled,
                ..Default::default()
            },
            Options {
                automatic_gain_control: if gain == Mode::Required {
                    Mode::RequireDisabled
                } else {
                    Mode::Required
                },
                ..Default::default()
            },
        ] {
            for requests in [[active, conflicting], [conflicting, active]] {
                assert!(session_preference(&requests).is_err());
            }
        }
        assert!(session_preference(&[Options::default(), active]).unwrap());
    }
    let raw = Options {
        echo_cancellation: Mode::RequireDisabled,
        noise_suppression: Mode::RequireDisabled,
        automatic_gain_control: Mode::RequireDisabled,
    };
    let preferred = Options {
        echo_cancellation: Mode::Preferred,
        noise_suppression: Mode::Preferred,
        automatic_gain_control: Mode::Preferred,
    };
    assert!(!session_preference(&[raw, preferred]).unwrap());
}

#[test]
fn unreadable_gain_does_not_erase_confirmed_echo_and_noise_processing() {
    let status = voice_status(Some(0), None);
    assert_eq!(status.echo_cancellation, State::Enabled);
    assert_eq!(status.noise_suppression, State::Enabled);
    assert_eq!(status.automatic_gain_control, State::Unknown);
    assert!(
        Options {
            echo_cancellation: Mode::Required,
            noise_suppression: Mode::Required,
            ..Default::default()
        }
        .verify(status)
        .is_ok()
    );
    for mode in [Mode::Required, Mode::RequireDisabled] {
        assert!(
            Options {
                automatic_gain_control: mode,
                ..Default::default()
            }
            .verify(status)
            .is_err()
        );
    }
    assert_eq!(
        voice_status(Some(0), Some(0)).automatic_gain_control,
        State::Disabled
    );
    assert_eq!(
        voice_status(Some(0), Some(1)).automatic_gain_control,
        State::Enabled
    );
    assert_eq!(
        voice_status(Some(1), Some(1)),
        Processor::Remote.status(State::Disabled)
    );
    assert_eq!(voice_status(None, Some(1)), Status::default());
}

#[test]
fn raw_defaults_and_hardware_echo_avoid_voice_processing() {
    assert_eq!(
        candidates(&[Options::default()], State::Disabled, true).unwrap()[0],
        Processor::Remote
    );
    let echo = Options {
        echo_cancellation: Mode::Required,
        ..Default::default()
    };
    assert_eq!(
        candidates(&[echo], State::Enabled, true).unwrap()[0],
        Processor::Remote
    );
    assert_eq!(
        candidates(&[echo], State::Disabled, true).unwrap()[0],
        Processor::Voice { gain: false }
    );
}

#[test]
fn coupled_processing_preserves_every_captures_hard_requirements() {
    let raw = Options {
        echo_cancellation: Mode::RequireDisabled,
        ..Default::default()
    };
    let noise = Options {
        noise_suppression: Mode::Required,
        ..Default::default()
    };
    assert!(candidates(&[raw, noise], State::Disabled, true).is_err());
    let preferred = Options {
        noise_suppression: Mode::Preferred,
        ..Default::default()
    };
    assert_eq!(
        candidates(&[raw, preferred], State::Disabled, true).unwrap(),
        [Processor::Remote]
    );
    assert_eq!(
        candidates(&[Options::default(), noise], State::Disabled, true).unwrap()[0],
        Processor::Voice { gain: false }
    );
    assert_eq!(echo_requirement(noise), Mode::Required);
}

#[test]
fn gain_control_is_independent_but_requires_voice_processing() {
    let gain = Options {
        automatic_gain_control: Mode::Required,
        ..Default::default()
    };
    assert_eq!(
        candidates(&[gain], State::Disabled, true).unwrap(),
        [Processor::Voice { gain: true }]
    );
    let off = Options {
        automatic_gain_control: Mode::RequireDisabled,
        ..Default::default()
    };
    assert!(candidates(&[gain, off], State::Disabled, true).is_err());
    let noise = Options {
        noise_suppression: Mode::Required,
        ..off
    };
    assert_eq!(
        candidates(&[noise], State::Disabled, true).unwrap(),
        [Processor::Voice { gain: false }]
    );
}

#[test]
fn soft_processing_can_fall_back_but_required_processing_cannot() {
    let preferred = Options {
        echo_cancellation: Mode::Preferred,
        ..Default::default()
    };
    assert_eq!(
        candidates(&[preferred], State::Disabled, true).unwrap(),
        [Processor::Voice { gain: false }, Processor::Remote]
    );
    assert_eq!(
        candidates(&[preferred], State::Disabled, false).unwrap(),
        [Processor::Remote]
    );
    let required = Options {
        echo_cancellation: Mode::Required,
        ..Default::default()
    };
    assert!(candidates(&[required], State::Unknown, false).is_err());
}
