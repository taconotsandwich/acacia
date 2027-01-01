use super::*;
use acacia_input_core::raw::TextInputEvent;

const CHAT: Rect = Rect::new(10.0, 20.0, 200.0, 30.0);

#[test]
fn a_session_claims_text_until_it_ends() {
    let mut input = Input::new();
    assert_eq!(input.state.text_input_claim(), None);
    let session = input
        .begin_text_input(TextInputOptions {
            candidate_area: Some(CHAT),
            block_gameplay_keys: true,
            purpose: TextInputPurpose::Email,
        })
        .unwrap();
    assert!(session.is_active(&input));
    assert!(input.state.text_input_claimed());
    #[cfg(feature = "action-maps")]
    assert!(input.state.gameplay_keys_blocked());
    assert_eq!(
        input.state.text_input_claim(),
        Some((Some(CHAT), TextInputPurpose::Email))
    );

    session.set_candidate_area(&mut input, None).unwrap();
    assert_eq!(input.state.text_input_claim(), Some((None, TextInputPurpose::Email)));

    session.end(&mut input);
    assert!(!session.is_active(&input));
    assert!(!input.state.text_input_claimed());
    #[cfg(feature = "action-maps")]
    assert!(!input.state.gameplay_keys_blocked());
    assert_eq!(input.state.text_input_claim(), None);
    assert_eq!(session.set_candidate_area(&mut input, None), Err(TextInputError::Ended));
    session.end(&mut input);
}

#[test]
fn the_newest_session_places_the_candidates_and_any_blocking_one_blocks() {
    let mut input = Input::new();
    let chat = input
        .begin_text_input(TextInputOptions {
            candidate_area: Some(CHAT),
            block_gameplay_keys: false,
            ..TextInputOptions::default()
        })
        .unwrap();
    #[cfg(feature = "action-maps")]
    assert!(!input.state.gameplay_keys_blocked());
    let search = input
        .begin_text_input(TextInputOptions {
            purpose: TextInputPurpose::Search,
            ..TextInputOptions::default()
        })
        .unwrap();
    assert_ne!(chat, search);
    assert_eq!(input.state.text_input_claim(), Some((None, TextInputPurpose::Search)));
    #[cfg(feature = "action-maps")]
    assert!(input.state.gameplay_keys_blocked());
    search.end(&mut input);
    assert_eq!(
        input.state.text_input_claim(),
        Some((Some(CHAT), TextInputPurpose::Text))
    );
    assert!(input.state.text_input_claimed());
}

#[test]
fn the_newest_text_session_is_the_last_one_still_open() {
    let mut state = InputState::new();
    assert_eq!(state.newest_text_session(), None);
    let chat = state.begin_text_session(1, TextInputOptions::default()).unwrap();
    assert_eq!(state.newest_text_session(), Some(chat));
    let search = state.begin_text_session(2, TextInputOptions::default()).unwrap();
    assert_eq!(state.newest_text_session(), Some(search));
    assert!(state.end_text_session(search));
    assert_eq!(state.newest_text_session(), Some(chat));
    assert!(state.end_text_session(chat));
    assert_eq!(state.newest_text_session(), None);
}

#[test]
fn a_non_finite_area_is_refused() {
    let mut input = Input::new();
    let bad = acacia_core::engine::rect(f32::NAN, CHAT.y(), CHAT.width(), CHAT.height());
    let options = TextInputOptions {
        candidate_area: Some(bad),
        block_gameplay_keys: false,
        ..TextInputOptions::default()
    };
    assert_eq!(input.begin_text_input(options), Err(TextInputError::NonFiniteArea));
    assert_eq!(input.state.text_input_claim(), None);
    let session = input.begin_text_input(TextInputOptions::default()).unwrap();
    assert_eq!(
        session.set_candidate_area(&mut input, Some(bad)),
        Err(TextInputError::NonFiniteArea)
    );
    assert_eq!(input.state.text_input_claim(), Some((None, TextInputPurpose::Text)));
}

#[test]
fn ending_an_owners_sessions_leaves_the_others() {
    let mut state = InputState::new();
    let first = state.begin_text_session(1, TextInputOptions::default()).unwrap();
    let second = state.begin_text_session(2, TextInputOptions::default()).unwrap();
    state.end_text_sessions(1);
    assert!(!state.text_session_is_open(first));
    assert!(state.text_session_is_open(second));
    assert!(state.text_input_claimed());
    assert!(!state.end_text_session(first));
    assert!(state.end_text_session(second));
    assert!(!state.text_input_claimed());
}

#[test]
fn an_active_session_reads_the_composition_and_committed_text() {
    let mut input = Input::new();
    let session = input.begin_text_input(TextInputOptions::default()).unwrap();
    input.state.raw_state.keyboard.push_text_event(TextInputEvent::Preedit {
        text: "hello".into(),
        selection: Some((2, 9)),
    });
    assert!(session.is_composing(&input));
    assert_eq!(session.composition(&input), "hello");
    assert_eq!(session.composition_selection(&input), 2..5);
    input.state.raw_state.keyboard.push_text_event(TextInputEvent::Preedit {
        text: "hey".into(),
        selection: None,
    });
    assert_eq!(session.composition_selection(&input), 3..3);
    input
        .state
        .raw_state
        .keyboard
        .push_text_event(TextInputEvent::Commit("hey".into()));
    assert_eq!(session.committed_this_frame(&input), "hey");

    session.end(&mut input);
    assert!(!session.is_composing(&input));
    assert_eq!(session.composition(&input), "");
    assert_eq!(session.composition_selection(&input), 0..0);
    assert_eq!(session.committed_this_frame(&input), "");
}

/// Drive a keyboard frame holding `keys`, as a test host does.
fn hold(input: &mut Input, keys: &[&str]) {
    input.state.drive_keyboard_held(keys);
}

#[test]
fn enter_submits_and_escape_cancels_outside_a_composition() {
    let mut input = Input::new();
    let session = input.begin_text_input(TextInputOptions::default()).unwrap();
    let ends = |input: &Input| (session.submitted_this_frame(input), session.cancelled_this_frame(input));
    hold(&mut input, &["Enter"]);
    assert_eq!(ends(&input), (true, false));
    hold(&mut input, &["Enter"]);
    assert_eq!(ends(&input), (false, false), "a held Enter submits once");
    hold(&mut input, &["NumpadEnter"]);
    assert_eq!(ends(&input), (true, false));
    hold(&mut input, &["Escape"]);
    assert_eq!(ends(&input), (false, true));
    hold(&mut input, &[]);
    assert_eq!(ends(&input), (false, false));

    input.state.raw_state.keyboard.push_text_event(TextInputEvent::Preedit {
        text: "ni".into(),
        selection: None,
    });
    hold(&mut input, &["Enter"]);
    assert_eq!(
        ends(&input),
        (false, false),
        "the input method takes the Enter that commits its composition"
    );
    input
        .state
        .raw_state
        .keyboard
        .push_text_event(TextInputEvent::Commit("你".into()));
    hold(&mut input, &["Escape"]);
    assert_eq!(ends(&input), (false, true), "once it committed, Escape is the player's");

    hold(&mut input, &["Enter"]);
    assert!(input.state.raw_state.keyboard.submitted_this_frame());
    session.end(&mut input);
    assert_eq!(ends(&input), (false, false), "an ended session reads neither");
}

#[test]
fn the_on_screen_keyboard_takes_enter_and_escape_while_the_ui_claims_it_open() {
    use crate::ui_bridge::UIWindowContextClaim;

    let mut input = Input::new();
    let session = input.begin_text_input(TextInputOptions::default()).unwrap();
    let ends = |input: &Input| (session.submitted_this_frame(input), session.cancelled_this_frame(input));
    let claims = |osk_types_for_game| {
        [1, 2].map(|window| UIWindowContextClaim {
            window,
            osk_types_for_game: osk_types_for_game && window == 2,
            ..Default::default()
        })
    };
    input.state.apply_ui_context_claims(&claims(true));
    for key in ["Enter", "NumpadEnter", "Escape"] {
        hold(&mut input, &[key]);
        assert_eq!(ends(&input), (false, false), "{key} is the on-screen keyboard's");
    }
    input.state.raw_state.keyboard.submit();
    assert_eq!(ends(&input), (true, false), "which submits for the player itself");

    input.state.apply_ui_context_claims(&claims(false));
    hold(&mut input, &["Enter"]);
    assert_eq!(ends(&input), (true, false), "once it closes, Enter is the player's");
    hold(&mut input, &["Escape"]);
    assert_eq!(ends(&input), (false, true), "and so is Escape");
}

#[test]
fn a_polled_enter_submits_in_its_frame() {
    let mut input = Input::new();
    let session = input.begin_text_input(TextInputOptions::default()).unwrap();
    let mut provider = crate::provider::MockProvider::with_keyboard_and_mouse();
    provider.enqueue(crate::QueuedInputEvent {
        device_id: crate::InputDeviceId(0),
        control_path: "Keyboard/Enter".into(),
        value: crate::InputValue::Button(true),
    });
    input.state.set_provider(Box::new(provider));
    input.state.poll_tick(1.0 / 60.0).unwrap();
    assert!(session.submitted_this_frame(&input));
    input.state.poll_tick(1.0 / 60.0).unwrap();
    assert!(!session.submitted_this_frame(&input));
}
