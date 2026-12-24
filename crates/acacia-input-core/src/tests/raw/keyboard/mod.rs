use super::*;

fn key(n: u32) -> ControlId {
    ControlId(n)
}

#[test]
fn press_sets_down_and_held() {
    let mut kb = KeyboardState::new();
    kb.press(key(1));
    assert!(kb.is_down(key(1)));
    assert!(kb.is_held(key(1)));
    assert!(!kb.is_up(key(1)));
}

#[test]
fn release_sets_up_and_clears_held() {
    let mut kb = KeyboardState::new();
    kb.press(key(2));
    kb.release(key(2));
    assert!(kb.is_up(key(2)));
    assert!(!kb.is_held(key(2)));
}

#[test]
fn begin_frame_clears_down_and_up() {
    let mut kb = KeyboardState::new();
    kb.press(key(3));
    kb.release(key(3));
    kb.begin_frame();
    assert!(!kb.is_down(key(3)));
    assert!(!kb.is_up(key(3)));
}

#[test]
fn held_persists_across_frames() {
    let mut kb = KeyboardState::new();
    kb.press(key(4));
    kb.begin_frame();
    assert!(kb.is_held(key(4)));
    assert!(!kb.is_down(key(4)));
}

#[test]
fn unknown_key_is_not_down_held_or_up() {
    let kb = KeyboardState::new();
    assert!(!kb.is_down(key(99)));
    assert!(!kb.is_held(key(99)));
    assert!(!kb.is_up(key(99)));
}

#[test]
fn composition_state_persists_while_frame_events_clear() {
    let mut keyboard = KeyboardState::new();
    keyboard.push_text_event(TextInputEvent::CompositionEnabled);
    keyboard.push_text_event(TextInputEvent::Preedit {
        text: "ni".to_owned(),
        selection: Some((2, 2)),
    });

    assert_eq!(keyboard.composition().preedit, "ni");
    assert_eq!(keyboard.composition().selection, Some((2, 2)));
    assert_eq!(keyboard.text_events_this_frame().len(), 2);

    keyboard.begin_frame();

    assert!(keyboard.text_events_this_frame().is_empty());
    assert_eq!(keyboard.composition().preedit, "ni");
    assert!(keyboard.composition().enabled);
}

#[test]
fn composition_commit_and_disable_clear_preedit_state() {
    let mut keyboard = KeyboardState::new();
    keyboard.push_text_event(TextInputEvent::Preedit {
        text: "ni".to_owned(),
        selection: Some((2, 2)),
    });
    keyboard.push_text_event(TextInputEvent::Commit("你".to_owned()));

    assert_eq!(keyboard.text_this_frame(), "你");
    assert!(keyboard.composition().preedit.is_empty());
    assert_eq!(keyboard.composition().selection, None);
    assert!(keyboard.composition().enabled);

    keyboard.push_text_event(TextInputEvent::CompositionDisabled);
    assert_eq!(keyboard.composition(), &TextComposition::default());
}

#[test]
fn pushed_text_is_exposed_as_a_commit_event() {
    let mut keyboard = KeyboardState::new();
    keyboard.push_text("é");

    assert_eq!(keyboard.text_this_frame(), "é");
    assert_eq!(
        keyboard.text_events_this_frame(),
        &[TextInputEvent::Commit("é".to_owned())]
    );
}

#[test]
fn a_frame_is_composed_while_the_input_method_holds_or_reports_a_composition() {
    let mut keyboard = KeyboardState::new();
    keyboard.push_text_event(TextInputEvent::Preedit {
        text: String::new(),
        selection: None,
    });
    assert!(!keyboard.composed_this_frame(), "an empty composition composes nothing");

    keyboard.push_text_event(TextInputEvent::Preedit {
        text: "ni".to_owned(),
        selection: None,
    });
    assert!(keyboard.composed_this_frame());
    keyboard.begin_frame();
    assert!(keyboard.composed_this_frame(), "a frame that begins composing");

    keyboard.push_text_event(TextInputEvent::Commit("你".to_owned()));
    assert!(
        keyboard.composed_this_frame(),
        "the frame the composition commits in is still composed"
    );
    keyboard.begin_frame();
    assert!(!keyboard.composed_this_frame());
}

#[test]
fn a_submit_and_a_cancel_last_one_frame() {
    let mut keyboard = KeyboardState::new();
    assert!(!keyboard.submitted_this_frame() && !keyboard.cancelled_this_frame());
    keyboard.submit();
    assert!(keyboard.submitted_this_frame() && !keyboard.cancelled_this_frame());
    keyboard.begin_frame();
    keyboard.cancel();
    assert!(!keyboard.submitted_this_frame() && keyboard.cancelled_this_frame());
    keyboard.begin_frame();
    assert!(!keyboard.submitted_this_frame() && !keyboard.cancelled_this_frame());
}
