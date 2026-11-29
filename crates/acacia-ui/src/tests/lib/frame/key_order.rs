//! Keys, text and clicks that arrive in one frame act in the order they
//! arrived, and every press acts once. The backend reports a key's own text
//! just before the key, and the frames here are written in that order.

use super::*;
use {
    acacia_ui_input::test_support::key_order::chord,
    acacia_ui_input::test_support::key_order::one_frame,
    acacia_ui_input::test_support::key_order::tap,
    acacia_ui_input::test_support::key_order::typing,
};

#[test]
fn select_all_between_typing_replaces_what_was_typed() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "");

    one_frame(
        &mut world,
        IN_FIELD,
        &[
            typing("abc"),
            chord(&[EDIT_ACCELERATOR], "KeyA"),
            typing("x"),
        ],
    );
    assert_eq!(
        field_text(&world, entity, input),
        "x",
        "select-all should take in what was typed before it, and the next letter replaces it"
    );
}

#[test]
fn every_backspace_in_a_frame_deletes_once() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abcdefghij");

    let presses: Vec<_> = (0..10).map(|_| tap("Backspace")).collect();
    one_frame(&mut world, IN_FIELD, &presses);
    assert_eq!(
        field_text(&world, entity, input),
        "",
        "ten presses should delete ten characters"
    );
}

#[test]
fn home_between_typing_moves_the_caret_before_what_follows() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "");

    one_frame(
        &mut world,
        IN_FIELD,
        &[typing("ab"), tap("Home"), typing("c")],
    );
    assert_eq!(field_text(&world, entity, input), "cab");
}

#[test]
fn end_after_home_returns_the_caret_to_the_end() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abc");

    one_frame(
        &mut world,
        IN_FIELD,
        &[tap("Home"), typing("x"), tap("End"), typing("y")],
    );
    assert_eq!(field_text(&world, entity, input), "xabcy");
    assert_eq!(canvas(&world, entity).selection().caret(), 5);
}
