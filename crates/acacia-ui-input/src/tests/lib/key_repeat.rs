//! A key held down long enough repeats: the platform reports it going down
//! again with no release between, and each repeat acts as one more press of
//! it, whether it lands in the frame the key went down in or a later one.

use crate::test_support::key_repeat::*;

use super::*;
use crate::test_support::key_order::one_frame;

#[test]
fn a_held_key_emits_key_down_once_per_repeat_without_firing_aria_keyshortcuts() {
    let (mut world, _canvas) = navigation_world(COMMAND_PAGE);

    one_frame(
        &mut world,
        AWAY_FROM_EVERYTHING,
        &[presses("ControlLeft", 1), presses("KeyS", 3)],
    );
    assert_eq!(commands(&world), Vec::new());
    let key_downs = world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|record| record.event.what() == (UIEventId::Key, UIEventPhase::Start))
        .count();
    assert_eq!(key_downs, 3, "three KeyS repeats");
}
