//! A key held down long enough repeats: the platform reports it going down
//! again with no release between, and each repeat acts as one more press of
//! it, whether it lands in the frame the key went down in or a later one.

use crate::test_support::key_repeat::*;

use super::*;
use crate::test_support::key_order::{Report, one_frame};

#[test]
fn a_held_key_emits_key_down_once_per_repeat_without_firing_aria_keyshortcuts() {
    let (mut world, _canvas) = navigation_world(COMMAND_PAGE);

    one_frame(
        &mut world,
        AWAY_FROM_EVERYTHING,
        &[presses("ControlLeft", 1), presses("KeyS", 3)],
    );
    assert_eq!(commands(&world), Vec::new());
    assert_eq!(key_events(&world, UIEventPhase::Start), [false, true, true]);
}

#[test]
fn a_key_up_after_repeats_is_not_a_repeat() {
    let (mut world, _canvas) = navigation_world(COMMAND_PAGE);

    one_frame(&mut world, AWAY_FROM_EVERYTHING, &[presses("KeyS", 2)]);
    assert_eq!(key_events(&world, UIEventPhase::Start), [false, true]);

    one_frame(&mut world, AWAY_FROM_EVERYTHING, &[presses("KeyS", 1)]);
    assert_eq!(
        key_events(&world, UIEventPhase::Start),
        [true],
        "still held a frame later"
    );

    one_frame(&mut world, AWAY_FROM_EVERYTHING, &[vec![Report::Up("KeyS".to_owned())]]);
    assert_eq!(key_events(&world, UIEventPhase::End), [false]);
}

/// The `repeat` flag of each key event of `phase` sent this frame, in order.
fn key_events(world: &World, phase: UIEventPhase) -> Vec<bool> {
    world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|record| record.event.what() == (UIEventId::Key, phase))
        .map(|record| match record.event.payload.data() {
            UIActionPayloadData::Key(key) => key.repeat,
            other => panic!("a key event carries {other:?}"),
        })
        .collect()
}
