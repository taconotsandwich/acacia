//! A key held down long enough repeats: the platform reports it going down
//! again with no release between, and each repeat acts as one more press of
//! it, whether it lands in the frame the key went down in or a later one.

use super::key_order::{Report, one_frame};
use super::*;

/// `key` going down `times` times with no release between: a press, then a
/// repeat for each time after the first.
pub(in crate::systems) fn presses(key: &str, times: usize) -> Vec<Report> {
    (0..times).map(|_| Report::Down(key.to_owned())).collect()
}

#[test]
fn a_held_shortcut_asks_for_its_command_once_per_repeat() {
    let (mut world, canvas) = navigation_world(COMMAND_PAGE);
    let save = node_index(&world, canvas, "#save");

    one_frame(
        &mut world,
        AWAY_FROM_EVERYTHING,
        &[presses("ControlLeft", 1), presses("KeyS", 3)],
    );
    let save_command = (canvas, save, acacia_ui_api::UiActionId::from_name("save"));
    assert_eq!(commands(&world), vec![save_command; 3]);
}
