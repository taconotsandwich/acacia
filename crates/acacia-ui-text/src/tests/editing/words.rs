use super::*;

/// `"one, two"` with the offsets a test wants to talk about.
const SENTENCE: &str = "one,  two three";

#[test]
fn a_word_step_skips_the_punctuation_and_spaces_between_words() {
    assert_eq!(next_word_end(SENTENCE, 0), 3, "one");
    assert_eq!(next_word_end(SENTENCE, 3), 9, "two, past the comma and gap");
    assert_eq!(next_word_end(SENTENCE, 9), 15, "three");

    assert_eq!(previous_word_start(SENTENCE, 15), 10);
    assert_eq!(previous_word_start(SENTENCE, 10), 6);
    assert_eq!(previous_word_start(SENTENCE, 6), 0);
}

#[test]
fn a_word_step_stops_at_the_ends_of_the_text() {
    assert_eq!(previous_word_start(SENTENCE, 0), 0);
    assert_eq!(next_word_end(SENTENCE, SENTENCE.len()), SENTENCE.len());
    assert_eq!(
        previous_word_start("   ", 3),
        0,
        "a text with no words at all"
    );
    assert_eq!(next_word_end("   ", 0), 3);
}

#[test]
fn a_word_step_lands_on_character_boundaries_in_any_script() {
    let mixed = "héllo 世界 🎸 ok";
    let mut offset = 0;
    let mut stops = Vec::new();
    while offset < mixed.len() {
        offset = next_word_end(mixed, offset);
        stops.push(offset);
    }
    for &stop in &stops {
        assert!(mixed.is_char_boundary(stop), "{stop} splits a character");
    }
    assert_eq!(
        stops.last().copied(),
        Some(mixed.len()),
        "walking forward always reaches the end"
    );
    assert!(
        stops.len() > 2,
        "the emoji is passed over but the words are not: {stops:?}"
    );
}

#[test]
fn a_word_arrow_moves_a_whole_word() {
    let (text, selection) = apply_text_edit(
        SENTENCE,
        caret(0),
        "",
        keys(&["right", "word"]),
        TextFieldPolicy::default(),
    );
    assert_eq!(text, SENTENCE, "navigation changes nothing");
    assert_eq!(selection, caret(3));

    let (_, selection) = apply_text_edit(
        SENTENCE,
        caret(15),
        "",
        keys(&["left", "word"]),
        TextFieldPolicy::default(),
    );
    assert_eq!(selection, caret(10));
}

#[test]
fn a_shifted_word_arrow_selects_a_whole_word() {
    let (_, selection) = apply_text_edit(
        SENTENCE,
        caret(6),
        "",
        keys(&["right", "word", "shift"]),
        TextFieldPolicy::default(),
    );
    assert_eq!(selection.range(), 6..9);
    assert_eq!(&SENTENCE[selection.range()], "two");
}

#[test]
fn a_word_arrow_steps_from_the_caret_rather_than_collapsing() {
    let selection = TextSelection::new(6, 9, TextAffinity::Downstream);
    let (_, moved) = apply_text_edit(
        SENTENCE,
        selection,
        "",
        keys(&["left", "word"]),
        TextFieldPolicy::default(),
    );
    assert_eq!(
        moved,
        caret(6),
        "a word was asked for, so the caret steps one instead of sitting on the edge"
    );
}

#[test]
fn a_word_backspace_removes_the_word_before_the_caret() {
    let (text, selection) = apply_text_edit(
        SENTENCE,
        caret(9),
        "",
        keys(&["backspace", "word"]),
        TextFieldPolicy::default(),
    );
    assert_eq!(text, "one,   three");
    assert_eq!(selection, caret(6));
}

#[test]
fn a_word_delete_removes_the_word_after_the_caret() {
    let (text, selection) = apply_text_edit(
        SENTENCE,
        caret(4),
        "",
        keys(&["delete", "word"]),
        TextFieldPolicy::default(),
    );
    assert_eq!(text, "one, three");
    assert_eq!(selection, caret(4));
}

#[test]
fn a_word_key_does_not_widen_a_selection_that_is_already_made() {
    let selection = TextSelection::new(0, 3, TextAffinity::Downstream);
    let (text, caret_after) = apply_text_edit(
        SENTENCE,
        selection,
        "",
        keys(&["backspace", "word"]),
        TextFieldPolicy::default(),
    );
    assert_eq!(text, ",  two three", "the range said how much to delete");
    assert_eq!(caret_after, caret(0));
}

#[test]
fn holding_control_alone_edits_nothing() {
    let keys = keys(&["word"]);
    assert!(!keys.any());
    assert_eq!(
        apply_text_edit(SENTENCE, caret(4), "", keys, TextFieldPolicy::default()),
        (SENTENCE.to_owned(), caret(4))
    );
}
