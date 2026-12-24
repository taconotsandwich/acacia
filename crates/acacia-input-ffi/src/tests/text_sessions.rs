use super::*;
use crate::ffi_types::FfiTextInputPurpose;
use acacia_input::injection::{InputQueue, PendingInput};

/// Type `text` into the play session as the editor does, poll, and read what
/// gameplay got.
fn type_text(world: &mut World, queue: &InputQueue, text: &str) -> String {
    let mut pending = PendingInput::default();
    pending.queue_keyboard_text(text);
    let mut input = world.resource_mut::<Input>();
    let input = InputState::of_mut(&mut input);
    pending.apply_to(input, queue);
    input.poll_tick(1.0 / 60.0).unwrap();
    input.raw_state.keyboard.text_this_frame().to_owned()
}

/// The game's text input is on while a script holds a text session, and only
/// then does text the editor injects reach gameplay, as on a built game.
#[test]
fn injected_text_reaches_the_game_only_while_a_text_session_is_open() {
    let mut world = setup_world_with_input();
    let queue = InputQueue::install(InputState::of_mut(&mut world.resource_mut::<Input>()));
    enter_world(&mut world, |scope| {
        scope.with_mut(|world| {
            assert_eq!(type_text(world, &queue, "a"), "", "no session, no text");
        });
        let session = acacia_input_text_session_begin(1, 0.0, 0.0, 0.0, 0.0, 0, 0, FfiTextInputPurpose::TEXT);
        assert_ne!(session, 0);
        scope.with_mut(|world| {
            assert_eq!(type_text(world, &queue, "b"), "b", "an open session takes it");
        });
        assert_eq!(acacia_input_text_session_end(session), StatusCode::Ok);
        scope.with_mut(|world| {
            assert_eq!(type_text(world, &queue, "c"), "", "ending it turns text off");
        });
    })
    .expect("no world is bound");
}

#[test]
fn text_session_area_validation_and_composition_selection_bounds() {
    let mut world = setup_world_with_input();
    InputState::of_mut(&mut world.resource_mut::<Input>())
        .raw_state
        .keyboard
        .push_text_event(acacia_input::raw::TextInputEvent::Preedit {
            text: "hello".into(),
            selection: Some((2, 4)),
        });
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_input_text_session_begin(1, f32::NAN, 0.0, 10.0, 10.0, 1, 0, FfiTextInputPurpose::TEXT),
            0
        );
        assert_eq!(
            acacia_input_text_session_begin(1, 0.0, 0.0, 10.0, 10.0, 2, 0, FfiTextInputPurpose::TEXT),
            0
        );

        let session = acacia_input_text_session_begin(1, 0.0, 0.0, 10.0, 10.0, 1, 0, FfiTextInputPurpose::TEXT);
        assert_ne!(session, 0);
        assert_eq!(
            acacia_input_text_session_set_candidate_area(session, 0.0, 0.0, 10.0, 10.0, 2),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_input_text_session_end(session), StatusCode::Ok);

        let mut buf = [0u8; 16];
        let mut selection = [-1i32; 2];
        // SAFETY: `buf` holds 16 writable bytes matching capacity 16; `selection` is locally borrowed.
        let len = unsafe { acacia_input_text_composition(buf.as_mut_ptr(), 16, Out::from(&mut selection)) };
        assert_eq!(len, 5);
        assert_eq!(&buf[..5], b"hello");
        assert_eq!(selection, [2, 4]);
    })
    .expect("no world is bound");
}

/// The primary window takes text while any of a script's text sessions is
/// open, and stops when the last one ends or its script session ends them.
#[cfg(feature = "window")]
#[test]
fn text_sessions_hold_the_primary_windows_text_input_until_the_last_ends() {
    let mut world = setup_world_with_input();
    let enabled = |world: &mut World| {
        world
            .get_resource::<acacia_window::WindowState>()
            .is_some_and(|state| state.text_input_enabled)
    };
    enter_world(&mut world, |scope| {
        assert!(!scope.with_mut(enabled));
        let first = acacia_input_text_session_begin(1, 0.0, 0.0, 0.0, 0.0, 0, 0, FfiTextInputPurpose::TEXT);
        let second = acacia_input_text_session_begin(1, 4.0, 8.0, 1.0, 12.0, 1, 1, FfiTextInputPurpose::TEXT);
        assert_ne!(first, 0);
        assert_ne!(second, 0);
        assert!(scope.with_mut(enabled));

        assert_eq!(acacia_input_text_session_end(first), StatusCode::Ok);
        assert!(scope.with_mut(enabled), "the second session still holds it");
        assert_eq!(acacia_input_text_session_end(second), StatusCode::Ok);
        assert!(!scope.with_mut(enabled));

        assert_ne!(
            acacia_input_text_session_begin(2, 0.0, 0.0, 0.0, 0.0, 0, 0, FfiTextInputPurpose::TEXT),
            0
        );
        assert!(scope.with_mut(enabled));
        assert_eq!(acacia_input_text_sessions_end(2), StatusCode::Ok);
        assert!(
            !scope.with_mut(enabled),
            "ending the script session ends its text sessions"
        );
    })
    .expect("no world is bound");
}

#[test]
fn submit_and_cancel_read_the_keyboards_frame() {
    let mut world = setup_world_with_input();
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_input_text_submitted(), FfiBool::FALSE);
        assert_eq!(acacia_input_text_cancelled(), FfiBool::FALSE);
        scope.with_mut(|world| {
            InputState::of_mut(&mut world.resource_mut::<Input>())
                .raw_state
                .keyboard
                .submit()
        });
        assert_eq!(acacia_input_text_submitted(), FfiBool::TRUE);
        assert_eq!(acacia_input_text_cancelled(), FfiBool::FALSE);
        scope.with_mut(|world| {
            let mut input = world.resource_mut::<Input>();
            let keyboard = &mut InputState::of_mut(&mut input).raw_state.keyboard;
            keyboard.begin_frame();
            keyboard.cancel();
        });
        assert_eq!(acacia_input_text_submitted(), FfiBool::FALSE);
        assert_eq!(acacia_input_text_cancelled(), FfiBool::TRUE);
    })
    .expect("no world is bound");
    assert_eq!(
        acacia_input_text_submitted(),
        FfiBool::FALSE,
        "no world reads as neither"
    );
}

/// The game's window claim asks for the newest session's kind of text, and a
/// value that names no kind is refused.
#[cfg(feature = "window")]
#[test]
fn the_window_claim_asks_for_the_newest_sessions_purpose() {
    use acacia_input::raw::TextInputPurpose;

    let mut world = setup_world_with_input();
    let purpose = |world: &mut World| {
        world
            .get_resource::<acacia_window::WindowState>()
            .map(|state| state.text_input_purpose)
    };
    let begin = |kind: FfiTextInputPurpose| acacia_input_text_session_begin(1, 0.0, 0.0, 0.0, 0.0, 0, 0, kind);
    enter_world(&mut world, |scope| {
        assert_eq!(begin(FfiTextInputPurpose(8)), 0, "8 names no purpose");
        assert_eq!(scope.with_mut(purpose), None, "a refused session claims no window");
        for (kind, asked) in [
            (FfiTextInputPurpose::TEXT, TextInputPurpose::Text),
            (FfiTextInputPurpose::NUMBER, TextInputPurpose::Number),
            (FfiTextInputPurpose::DECIMAL, TextInputPurpose::Decimal),
            (FfiTextInputPurpose::EMAIL, TextInputPurpose::Email),
            (FfiTextInputPurpose::URL, TextInputPurpose::Url),
            (FfiTextInputPurpose::PASSWORD, TextInputPurpose::Password),
            (FfiTextInputPurpose::SEARCH, TextInputPurpose::Search),
            (FfiTextInputPurpose::PHONE, TextInputPurpose::Phone),
        ] {
            let session = begin(kind);
            assert_ne!(session, 0);
            assert_eq!(scope.with_mut(purpose), Some(asked));
            assert_eq!(acacia_input_text_session_end(session), StatusCode::Ok);
        }

        let email = begin(FfiTextInputPurpose::EMAIL);
        let password = begin(FfiTextInputPurpose::PASSWORD);
        assert_eq!(scope.with_mut(purpose), Some(TextInputPurpose::Password));
        assert_eq!(acacia_input_text_session_end(password), StatusCode::Ok);
        assert_eq!(
            scope.with_mut(purpose),
            Some(TextInputPurpose::Email),
            "the older session's kind stands once the newest ends"
        );
        assert_eq!(acacia_input_text_session_end(email), StatusCode::Ok);
        assert_eq!(scope.with_mut(purpose), Some(TextInputPurpose::Text));
    })
    .expect("no world is bound");
}
