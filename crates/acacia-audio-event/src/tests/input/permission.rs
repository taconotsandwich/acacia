use super::*;
use acacia_audio_clock::AudioClock;
use acacia_audio_core::{AudioError, AudioInputPermission};
use acacia_audio_device::AudioNotice;
use acacia_audio_io::AudioInput;
use acacia_audio_io::input::permission::android::{Observation, RequestAction, Rules};
use acacia_audio_mixer::input::types::AudioInputOptions;

const GRANTED: Observation = Observation {
    granted: true,
    focused: true,
};
const REFUSED: Observation = Observation {
    granted: false,
    focused: true,
};
const DIALOG_UP: Observation = Observation {
    granted: false,
    focused: false,
};

fn permission_notices(app: &mut App) -> Vec<AudioInputPermission> {
    app.world.swap_events();
    app.world
        .read_events::<AudioNotice>()
        .map_or_else(Vec::new, |events| {
            events
                .iter()
                .filter_map(|notice| match notice {
                    AudioNotice::InputPermission(state) => Some(*state),
                    _ => None,
                })
                .collect()
        })
}

#[test]
fn android_a_granted_permission_needs_no_request() {
    let mut rules = Rules::default();
    assert_eq!(rules.state(), AudioInputPermission::Undetermined);
    assert_eq!(rules.observe(GRANTED), AudioInputPermission::Granted);
    assert_eq!(rules.decide(false), RequestAction::Nothing);
    assert_eq!(rules.decide(true), RequestAction::Nothing);
}

#[test]
fn android_the_dialog_giving_back_the_focus_means_a_refusal() {
    let mut rules = Rules::default();
    assert_eq!(rules.observe(REFUSED), AudioInputPermission::Undetermined);
    assert_eq!(rules.decide(false), RequestAction::Ask);
    rules.asked();
    assert_eq!(rules.state(), AudioInputPermission::Pending);
    // The dialog takes a frame or two to come up.
    assert_eq!(rules.observe(REFUSED), AudioInputPermission::Pending);
    assert_eq!(rules.observe(DIALOG_UP), AudioInputPermission::Pending);
    assert_eq!(rules.observe(DIALOG_UP), AudioInputPermission::Pending);
    assert_eq!(rules.observe(REFUSED), AudioInputPermission::Denied);
    assert_eq!(rules.observe(REFUSED), AudioInputPermission::Denied);
}

#[test]
fn android_the_check_passing_means_a_grant() {
    let mut rules = Rules::default();
    rules.asked();
    assert_eq!(rules.observe(DIALOG_UP), AudioInputPermission::Pending);
    assert_eq!(rules.observe(GRANTED), AudioInputPermission::Granted);
    assert_eq!(rules.observe(GRANTED), AudioInputPermission::Granted);
}

#[test]
fn android_a_refusal_can_be_asked_again_with_a_rationale() {
    let mut rules = Rules::default();
    rules.asked();
    rules.observe(DIALOG_UP);
    assert_eq!(rules.observe(REFUSED), AudioInputPermission::Denied);
    // One refusal: the system explains and asks once more.
    assert_eq!(rules.decide(true), RequestAction::Ask);
    rules.asked();
    rules.observe(DIALOG_UP);
    assert_eq!(rules.observe(REFUSED), AudioInputPermission::Denied);
    // Two refusals: the system will not ask again.
    assert_eq!(rules.decide(false), RequestAction::Refuse);
    rules.refused();
    assert_eq!(rules.state(), AudioInputPermission::Denied);
}

#[test]
fn android_a_silent_refusal_resolves_on_the_next_request() {
    let mut rules = Rules::default();
    // Refused for good in an earlier run: the request brings no dialog.
    assert_eq!(rules.decide(false), RequestAction::Ask);
    rules.asked();
    for _ in 0..8 {
        assert_eq!(rules.observe(REFUSED), AudioInputPermission::Pending);
    }
    assert_eq!(rules.decide(false), RequestAction::Refuse);
    rules.refused();
    assert_eq!(rules.state(), AudioInputPermission::Denied);
    assert_eq!(rules.decide(false), RequestAction::Refuse);
}

#[test]
fn android_the_dialog_still_up_is_not_asked_twice() {
    let mut rules = Rules::default();
    rules.asked();
    rules.observe(DIALOG_UP);
    assert_eq!(rules.decide(false), RequestAction::Nothing);
    assert_eq!(rules.decide(true), RequestAction::Nothing);
    assert_eq!(rules.observe(GRANTED), AudioInputPermission::Granted);
}

#[test]
fn android_a_revoked_permission_reads_as_denied() {
    let mut rules = Rules::default();
    rules.observe(GRANTED);
    assert_eq!(rules.observe(REFUSED), AudioInputPermission::Denied);
    assert_eq!(rules.observe(GRANTED), AudioInputPermission::Granted);
}

#[test]
fn the_permission_the_host_holds_is_reported() {
    let mut input = AudioInput::new();
    assert_eq!(input.permission(), AudioInputPermission::Granted);
    input.request_permission().unwrap();
    assert_eq!(input.permission(), AudioInputPermission::Granted);
    assert_eq!(input.permission_host().requests(), 0);
    assert_eq!(input.error(), None);
}

#[test]
fn starting_needs_the_permission() {
    let clock = AudioClock(clock(48_000));
    let mut input = AudioInput::new();
    for state in [
        AudioInputPermission::Undetermined,
        AudioInputPermission::Pending,
        AudioInputPermission::Denied,
    ] {
        input.permission_host().answer(state);
        match input.open(
            &AudioInputOptions::default(),
            &clock,
            &acacia_audio_core::AudioMemory::default(),
        ) {
            Err(AudioError::InputPermission(refused)) => assert_eq!(refused, state),
            other => panic!("start with a {state} permission gave {other:?}"),
        }
        assert_eq!(input.permission(), state);
        assert!(input.sessions.is_empty());
    }
    // Bad options are refused before the permission is looked at.
    let bad = AudioInputOptions {
        channels: 65,
        ..AudioInputOptions::default()
    };
    assert!(matches!(
        input.open(&bad, &clock, &acacia_audio_core::AudioMemory::default()),
        Err(AudioError::InvalidParameter {
            name: "channels",
            ..
        })
    ));
}

#[test]
fn a_request_turns_pending_and_the_answer_becomes_a_notice() {
    let mut app = watched(AudioInput::new());
    app.update();
    assert_eq!(permission_notices(&mut app), []);

    app.world
        .resource_mut::<AudioInput>()
        .permission_host()
        .answer(AudioInputPermission::Undetermined);
    app.update();
    assert_eq!(
        permission_notices(&mut app),
        [AudioInputPermission::Undetermined]
    );

    {
        let input = app.world.resource_mut::<AudioInput>();
        input.request_permission().unwrap();
        assert_eq!(input.permission(), AudioInputPermission::Pending);
        input.request_permission().unwrap();
        assert_eq!(input.permission_host().requests(), 1);
    }
    app.update();
    assert_eq!(
        permission_notices(&mut app),
        [AudioInputPermission::Pending]
    );
    app.update();
    assert_eq!(permission_notices(&mut app), []);

    app.world
        .resource_mut::<AudioInput>()
        .permission_host()
        .answer(AudioInputPermission::Granted);
    app.update();
    assert_eq!(
        permission_notices(&mut app),
        [AudioInputPermission::Granted]
    );
    assert_eq!(
        app.world.resource::<AudioInput>().permission(),
        AudioInputPermission::Granted
    );
    app.update();
    assert_eq!(permission_notices(&mut app), []);
}

#[test]
fn a_refused_permission_cannot_be_requested() {
    let mut input = AudioInput::new();
    input.permission_host().answer(AudioInputPermission::Denied);
    assert!(matches!(
        input.request_permission(),
        Err(AudioError::InputPermission(AudioInputPermission::Denied))
    ));
    assert_eq!(input.permission(), AudioInputPermission::Denied);
    assert_eq!(input.permission_host().requests(), 0);
}

#[test]
fn the_permission_error_names_the_state() {
    assert_eq!(
        AudioError::InputPermission(AudioInputPermission::Denied).to_string(),
        "microphone permission is denied"
    );
    assert_eq!(AudioInputPermission::Pending.to_string(), "pending");
}
