//! A session over the synthetic microphone goes through the `AudioInput` a game
//! uses: its gates, its watch and its notices.

use super::*;
use acacia_audio_clock::AudioClockInternal as _;
use acacia_audio_io::input::testing::{SyntheticDevice, SyntheticMicrophone};

use acacia_audio_core::AudioMemory;

use crate::notices::AudioInputDeviceLost;
use acacia_audio_clock::clock::dsp_clock::DspClockInternal as _;
use acacia_audio_core::{AudioError, AudioInputPermission};
use acacia_audio_io::{AudioInput, AudioInputSession};
use acacia_audio_mixer::input::types::AudioInputOptions;

fn input(microphone: &SyntheticMicrophone) -> AudioInput {
    let mut input = AudioInput::default();
    input.attach_microphone(microphone.clone());
    input
}

fn open(input: &mut AudioInput) -> Result<AudioInputSession, AudioError> {
    let clock = acacia_audio_clock::AudioClock::from_dsp(clock(48_000));
    input.open(&AudioInputOptions::default(), &clock, &AudioMemory::default())
}

#[test]
fn a_denied_microphone_is_refused_by_the_gate_a_game_goes_through() {
    let microphone = SyntheticMicrophone::new(AudioInputPermission::Denied);
    let mut input = input(&microphone);
    assert_eq!(input.permission(), AudioInputPermission::Denied);
    let error = open(&mut input).err().unwrap();
    assert!(matches!(
        error,
        AudioError::InputPermission(AudioInputPermission::Denied)
    ));
    assert!(microphone.opened().is_empty());
    assert!(input.request_permission().is_err());
    assert_eq!(microphone.requests(), 0);
}

#[test]
fn asking_goes_pending_and_the_answer_arrives_as_a_notice() {
    let microphone = SyntheticMicrophone::new(AudioInputPermission::Undetermined);
    let mut input = input(&microphone);
    input.request_permission().unwrap();
    assert_eq!(input.permission(), AudioInputPermission::Pending);
    assert_eq!(microphone.requests(), 1);
    assert!(acacia_audio_io::engine::watch_input(&mut input, |_| {}).is_some());

    microphone.answer(AudioInputPermission::Granted);
    assert_eq!(
        acacia_audio_io::engine::watch_input(&mut input, |_| {}),
        Some(AudioInputPermission::Granted)
    );
    assert!(open(&mut input).is_ok());
}

/// The output clock is manual, as under a test's render, and the capture runs.
#[test]
fn what_it_says_comes_out_of_the_session_at_the_requested_format() {
    let microphone = SyntheticMicrophone::on_device(
        AudioInputPermission::Granted,
        SyntheticDevice {
            channels: 2,
            sample_rate: 48_000,
            ..Default::default()
        },
    );
    let mut input = input(&microphone);
    let output = clock(48_000);
    output.set_manual_output(true);
    let mut session = input
        .open(
            &AudioInputOptions::default(),
            &acacia_audio_clock::AudioClock::from_dsp(output),
            &AudioMemory::default(),
        )
        .unwrap();
    assert!(!session.is_suspended());
    microphone.speak(&[0.25, 0.75, 0.25, 0.75]);
    assert_eq!(session.position().captured, 2);
    let mut read = [0.0; 2];
    assert_eq!(session.read(&mut read).unwrap().frames, 2);
    assert_eq!(read, [0.5, 0.5]);
}

#[test]
fn losing_the_device_closes_the_session_with_the_reason_and_says_so_once() {
    let microphone = SyntheticMicrophone::new(AudioInputPermission::Granted);
    let mut input = input(&microphone);
    let session = open(&mut input).unwrap();
    let mut app = watched(input);
    assert!(microphone.is_open());
    microphone.lose("the cable came out");
    app.update();
    assert!(!session.is_capturing());
    assert_eq!(session.error().as_deref(), Some("the cable came out"));
    assert!(!microphone.is_open());
    app.world.swap_events();
    let notices = app.world.read_events::<AudioInputDeviceLost>().unwrap();
    assert_eq!(
        notices.iter().cloned().collect::<Vec<_>>(),
        [AudioInputDeviceLost { session: session.id() }]
    );
}

#[test]
fn a_device_that_refuses_to_open_leaves_no_session() {
    let microphone = SyntheticMicrophone::new(AudioInputPermission::Granted);
    microphone.refuse("device", "is busy");
    let mut input = input(&microphone);
    assert!(open(&mut input).is_err());
    assert_eq!(microphone.opened().len(), 1);
    assert!(!microphone.is_open());
}
