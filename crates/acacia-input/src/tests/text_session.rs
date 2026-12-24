use super::*;
use acacia_input_core::raw::TextInputEvent;

const CHAT: Rect = Rect {
    x: 10.0,
    y: 20.0,
    width: 200.0,
    height: 30.0,
};

#[test]
fn a_session_claims_text_until_it_ends() {
    let mut input = Input::new();
    assert_eq!(input.state.text_input_claim(), None);
    let session = input
        .begin_text_input(TextInputOptions {
            candidate_area: Some(CHAT),
            block_gameplay_keys: true,
        })
        .unwrap();
    assert!(session.is_active(&input));
    assert!(input.state.text_input_claimed());
    #[cfg(feature = "action-maps")]
    assert!(input.state.gameplay_keys_blocked());
    assert_eq!(input.state.text_input_claim(), Some(Some(CHAT)));

    session.set_candidate_area(&mut input, None).unwrap();
    assert_eq!(input.state.text_input_claim(), Some(None));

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
        })
        .unwrap();
    #[cfg(feature = "action-maps")]
    assert!(!input.state.gameplay_keys_blocked());
    let search = input.begin_text_input(TextInputOptions::default()).unwrap();
    assert_ne!(chat, search);
    assert_eq!(input.state.text_input_claim(), Some(None));
    #[cfg(feature = "action-maps")]
    assert!(input.state.gameplay_keys_blocked());
    search.end(&mut input);
    assert_eq!(input.state.text_input_claim(), Some(Some(CHAT)));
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
    let bad = Rect { x: f32::NAN, ..CHAT };
    let options = TextInputOptions {
        candidate_area: Some(bad),
        block_gameplay_keys: false,
    };
    assert_eq!(input.begin_text_input(options), Err(TextInputError::NonFiniteArea));
    assert_eq!(input.state.text_input_claim(), None);
    let session = input.begin_text_input(TextInputOptions::default()).unwrap();
    assert_eq!(
        session.set_candidate_area(&mut input, Some(bad)),
        Err(TextInputError::NonFiniteArea)
    );
    assert_eq!(input.state.text_input_claim(), Some(None));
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
