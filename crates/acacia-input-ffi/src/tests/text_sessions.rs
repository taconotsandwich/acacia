use super::*;
use acacia_input::injection::{InputQueue, PendingInput};

/// Type `text` into the play session as the editor does, poll, and read what
/// gameplay got.
fn type_text(world: &mut World, queue: &InputQueue, text: &str) -> String {
    let mut pending = PendingInput::default();
    pending.queue_keyboard_text(text);
    let input = world.resource_mut::<InputResource>();
    pending.apply_to(input, queue);
    input.poll_tick(1.0 / 60.0).unwrap();
    input.raw_state.keyboard.text_this_frame().to_owned()
}

/// The game's text input is on while a script holds a text session, and only
/// then does text the editor injects reach gameplay, as on a built game.
#[test]
fn injected_text_reaches_the_game_only_while_a_text_session_is_open() {
    let mut world = setup_world_with_input();
    let queue = InputQueue::install(world.resource_mut::<InputResource>());
    enter_world(&mut world, |scope| {
        scope.with_mut(|world| {
            assert_eq!(type_text(world, &queue, "a"), "", "no session, no text");
        });
        let session = acacia_input_text_session_begin(1, 0.0, 0.0, 0.0, 0.0, 0, 0);
        assert_ne!(session, 0);
        scope.with_mut(|world| {
            assert_eq!(
                type_text(world, &queue, "b"),
                "b",
                "an open session takes it"
            );
        });
        assert_eq!(acacia_input_text_session_end(session), StatusCode::Ok);
        scope.with_mut(|world| {
            assert_eq!(
                type_text(world, &queue, "c"),
                "",
                "ending it turns text off"
            );
        });
    })
    .expect("no world is bound");
}
