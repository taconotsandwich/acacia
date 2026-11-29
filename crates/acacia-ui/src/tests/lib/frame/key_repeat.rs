//! A key held down long enough repeats: the platform reports it going down
//! again with no release between, and each repeat acts as one more press of
//! it, whether it lands in the frame the key went down in or a later one.

use super::*;
use acacia_ui_input::test_support::key_repeat::presses;
use {
    acacia_ui_input::test_support::key_order::Report,
    acacia_ui_input::test_support::key_order::one_frame,
    acacia_ui_input::test_support::key_order::typing,
};

fn release(key: &str) -> Vec<Report> {
    vec![Report::Up(key.to_owned())]
}

#[test]
fn a_held_backspace_deletes_once_per_repeat_in_one_frame() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abcdef");

    one_frame(
        &mut world,
        IN_FIELD,
        &[presses("Backspace", 4), release("Backspace")],
    );
    assert_eq!(
        field_text(&world, entity, input),
        "ab",
        "the press and its three repeats should delete four characters"
    );
}

#[test]
fn a_held_backspace_deletes_once_per_repeat_across_frames() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abcdef");

    for frame in [
        presses("Backspace", 1),
        presses("Backspace", 2),
        presses("Backspace", 1),
        release("Backspace"),
    ] {
        one_frame(&mut world, IN_FIELD, &[frame]);
    }
    assert_eq!(
        field_text(&world, entity, input),
        "ab",
        "repeats in the frames after the press should each delete one more"
    );
}

#[test]
fn a_held_left_moves_the_caret_once_per_repeat() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abcd");

    one_frame(
        &mut world,
        IN_FIELD,
        &[presses("ArrowLeft", 3), release("ArrowLeft")],
    );
    one_frame(&mut world, IN_FIELD, &[typing("x")]);
    assert_eq!(field_text(&world, entity, input), "axbcd");
}

/// A held letter's text arrives with each of its repeats, as winit reports it,
/// and the letter key itself edits nothing, so each repeat types it once.
#[test]
fn a_held_letter_types_once_per_repeat() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "");

    let held: Vec<Report> = (0..3)
        .flat_map(|_| {
            [
                Report::Text("a".to_owned()),
                Report::Down("KeyA".to_owned()),
            ]
        })
        .collect();
    one_frame(&mut world, IN_FIELD, &[held, release("KeyA")]);
    assert_eq!(field_text(&world, entity, input), "aaa");
}
