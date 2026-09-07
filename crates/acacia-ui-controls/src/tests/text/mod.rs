use super::*;

mod clipboard;
mod field;
mod history;
mod words;

/// A caret at `offset` with nothing selected.
fn caret(offset: usize) -> TextSelection {
    TextSelection::collapsed(offset)
}

/// The keys a test names, with everything else released.
fn keys(pressed: &[&str]) -> TextEditKeys {
    let mut keys = TextEditKeys::default();
    for key in pressed {
        match *key {
            "backspace" => keys.backspace = true,
            "delete" => keys.delete = true,
            "left" => keys.left = true,
            "right" => keys.right = true,
            "home" => keys.home = true,
            "end" => keys.end = true,
            "shift" => keys.extend = true,
            "word" => keys.word = true,
            other => panic!("unknown edit key {other}"),
        }
    }
    keys
}

#[test]
fn text_edit_inserts_typed_characters_at_caret() {
    let (text, selection) = apply_text_edit(
        "ac",
        caret(1),
        "b",
        TextEditKeys::default(),
        TextFieldPolicy::default(),
    );
    assert_eq!(text, "abc");
    assert_eq!(selection, caret(2));
}

#[test]
fn text_edit_ignores_control_characters() {
    let (text, selection) = apply_text_edit(
        "",
        caret(0),
        "\u{8}\t\r\n",
        TextEditKeys::default(),
        TextFieldPolicy::default(),
    );
    assert_eq!(text, "");
    assert_eq!(selection, caret(0));
}

#[test]
fn text_edit_backspace_removes_before_caret() {
    let (text, selection) = apply_text_edit(
        "abc",
        caret(2),
        "",
        keys(&["backspace"]),
        TextFieldPolicy::default(),
    );
    assert_eq!(text, "ac");
    assert_eq!(selection, caret(1));
}

#[test]
fn text_edit_delete_removes_at_caret() {
    let (text, selection) = apply_text_edit(
        "abc",
        caret(1),
        "",
        keys(&["delete"]),
        TextFieldPolicy::default(),
    );
    assert_eq!(text, "ac");
    assert_eq!(selection, caret(1));
}

#[test]
fn text_edit_navigation_moves_caret_only() {
    assert_eq!(
        apply_text_edit(
            "abc",
            caret(2),
            "",
            keys(&["left"]),
            TextFieldPolicy::default()
        ),
        ("abc".to_owned(), caret(1))
    );
    assert_eq!(
        apply_text_edit(
            "abc",
            caret(1),
            "",
            keys(&["right"]),
            TextFieldPolicy::default()
        ),
        ("abc".to_owned(), caret(2))
    );
    assert_eq!(
        apply_text_edit(
            "abc",
            caret(3),
            "",
            keys(&["home"]),
            TextFieldPolicy::default()
        ),
        ("abc".to_owned(), caret(0))
    );
    assert_eq!(
        apply_text_edit(
            "abc",
            caret(0),
            "",
            keys(&["end"]),
            TextFieldPolicy::default()
        ),
        ("abc".to_owned(), caret(3))
    );
}

#[test]
fn text_edit_navigation_clamps_at_bounds() {
    assert_eq!(
        apply_text_edit(
            "abc",
            caret(0),
            "",
            keys(&["left"]),
            TextFieldPolicy::default()
        )
        .1
        .caret(),
        0
    );
    assert_eq!(
        apply_text_edit(
            "abc",
            caret(3),
            "",
            keys(&["right"]),
            TextFieldPolicy::default()
        )
        .1
        .caret(),
        3
    );
}

#[test]
fn text_edit_treats_combining_sequence_as_one_grapheme() {
    let combined = "e\u{301}x";
    assert_eq!(
        apply_text_edit(
            combined,
            caret(combined.len()),
            "",
            keys(&["left"]),
            TextFieldPolicy::default()
        )
        .1
        .caret(),
        3
    );
    assert_eq!(
        apply_text_edit(
            combined,
            caret(3),
            "",
            keys(&["backspace"]),
            TextFieldPolicy::default()
        ),
        ("x".to_owned(), caret(0))
    );
}

#[test]
fn text_edit_treats_emoji_zwj_sequence_as_one_grapheme() {
    let family = "👨‍👩‍👧‍👦";
    let text = format!("{family}!");
    assert_eq!(
        apply_text_edit(
            &text,
            caret(0),
            "",
            keys(&["delete"]),
            TextFieldPolicy::default()
        ),
        ("!".to_owned(), caret(0))
    );
    assert_eq!(
        apply_text_edit(
            &text,
            caret(0),
            "",
            keys(&["right"]),
            TextFieldPolicy::default()
        )
        .1
        .caret(),
        family.len()
    );
}

#[test]
fn text_edit_uses_utf8_byte_caret_positions() {
    let (text, selection) = apply_text_edit(
        "é",
        caret("é".len()),
        "你",
        TextEditKeys::default(),
        TextFieldPolicy::default(),
    );
    assert_eq!(text, "é你");
    assert_eq!(selection.caret(), "é你".len());
}

#[test]
fn text_edit_clamps_invalid_caret_to_a_grapheme_boundary() {
    let text = "e\u{301}x";
    assert_eq!(clamp_grapheme_boundary(text, 2), 0);
    assert_eq!(
        apply_text_edit(
            text,
            caret(2),
            "z",
            TextEditKeys::default(),
            TextFieldPolicy::default()
        ),
        ("ze\u{301}x".to_owned(), caret(1))
    );
}

// ---------------------------------------------------------------------------
// Range selection
// ---------------------------------------------------------------------------

#[test]
fn a_selection_reads_its_ends_in_either_order() {
    let forward = TextSelection::new(1, 3, TextAffinity::Downstream);
    assert_eq!(forward.range(), 1..3);
    assert_eq!(forward.anchor(), 1);
    assert_eq!(forward.caret(), 3);
    assert!(!forward.is_empty());

    let backward = TextSelection::new(3, 1, TextAffinity::Downstream);
    assert_eq!(
        backward.range(),
        1..3,
        "a leftward drag selects the same run"
    );
    assert_eq!(backward.caret(), 1, "its caret is at the end it dragged to");
    assert!(caret(2).is_empty());
}

#[test]
fn a_selection_remembers_which_side_of_a_wrap_its_caret_is_on() {
    let upstream = TextSelection::new(3, 3, TextAffinity::Upstream);
    assert_eq!(upstream.affinity(), TextAffinity::Upstream);
    assert_eq!(
        caret(3).affinity(),
        TextAffinity::Downstream,
        "a caret placed without a wrap in play reads downstream"
    );

    let mut moved = upstream;
    moved.place(1, TextAffinity::Downstream, false);
    assert_eq!(moved, caret(1));
}

#[test]
fn extending_keeps_the_anchor_and_collapsing_drops_it() {
    let mut selection = caret(1);
    selection.place(3, TextAffinity::Downstream, true);
    assert_eq!(selection.range(), 1..3);
    selection.place(0, TextAffinity::Downstream, true);
    assert_eq!(selection.range(), 0..1, "the anchor stays where it started");
    selection.place(2, TextAffinity::Downstream, false);
    assert_eq!(selection, caret(2));
}

#[test]
fn shifted_navigation_selects_instead_of_moving() {
    let (text, selection) = apply_text_edit(
        "abcd",
        caret(1),
        "",
        keys(&["right", "shift"]),
        TextFieldPolicy::default(),
    );
    assert_eq!(text, "abcd");
    assert_eq!(selection.range(), 1..2);

    let (_, selection) = apply_text_edit(
        "abcd",
        selection,
        "",
        keys(&["end", "shift"]),
        TextFieldPolicy::default(),
    );
    assert_eq!(selection.range(), 1..4);

    let (_, selection) = apply_text_edit(
        "abcd",
        selection,
        "",
        keys(&["home", "shift"]),
        TextFieldPolicy::default(),
    );
    assert_eq!(selection.range(), 0..1, "the anchor survives a reversal");
}

#[test]
fn holding_shift_alone_edits_nothing() {
    let keys = keys(&["shift"]);
    assert!(!keys.any());
    assert_eq!(
        apply_text_edit("abc", caret(1), "", keys, TextFieldPolicy::default()),
        ("abc".to_owned(), caret(1))
    );
}

#[test]
fn an_unshifted_arrow_collapses_a_selection_to_the_edge_it_points_at() {
    let selection = TextSelection::new(1, 3, TextAffinity::Downstream);
    assert_eq!(
        apply_text_edit(
            "abcd",
            selection,
            "",
            keys(&["left"]),
            TextFieldPolicy::default()
        )
        .1,
        caret(1),
        "left collapses to the start rather than moving past it"
    );
    assert_eq!(
        apply_text_edit(
            "abcd",
            selection,
            "",
            keys(&["right"]),
            TextFieldPolicy::default()
        )
        .1,
        caret(3)
    );
}

#[test]
fn typing_replaces_the_selected_range() {
    let selection = TextSelection::new(1, 3, TextAffinity::Downstream);
    let (text, selection) = apply_text_edit(
        "abcd",
        selection,
        "X",
        TextEditKeys::default(),
        TextFieldPolicy::default(),
    );
    assert_eq!(text, "aXd");
    assert_eq!(selection, caret(2));
}

#[test]
fn deleting_a_selection_removes_the_whole_range_once() {
    let selection = TextSelection::new(3, 1, TextAffinity::Downstream);
    assert_eq!(
        apply_text_edit(
            "abcd",
            selection,
            "",
            keys(&["backspace"]),
            TextFieldPolicy::default()
        ),
        ("ad".to_owned(), caret(1)),
        "backspace deletes the range, not the cluster before the caret"
    );
    assert_eq!(
        apply_text_edit(
            "abcd",
            selection,
            "",
            keys(&["delete"]),
            TextFieldPolicy::default()
        ),
        ("ad".to_owned(), caret(1))
    );
}

#[test]
fn a_selection_survives_text_that_changed_under_it() {
    let selection = TextSelection::new(9, 12, TextAffinity::Downstream);
    let (text, selection) = apply_text_edit(
        "abc",
        selection,
        "",
        keys(&["backspace"]),
        TextFieldPolicy::default(),
    );
    assert_eq!(
        text, "ab",
        "both ends clamp into the text that is there now"
    );
    assert_eq!(selection, caret(2));

    let inside = TextSelection::new(1, 2, TextAffinity::Downstream).clamped("e\u{301}x");
    assert_eq!(
        inside.range(),
        0..0,
        "both ends snap back to grapheme boundaries"
    );
}

// ---------------------------------------------------------------------------
// Placeholder display
// ---------------------------------------------------------------------------

#[test]
fn placeholder_shows_only_while_value_and_preedit_are_empty() {
    assert_eq!(
        placeholder_display("姓名 / NAME / 🎸", "", ""),
        Some("姓名 / NAME / 🎸")
    );
    assert_eq!(placeholder_display("姓名", "Ada", ""), None);
    assert_eq!(placeholder_display("姓名", "", "ni"), None);
    assert_eq!(placeholder_display("姓名", "Ada", "ni"), None);
}

#[test]
fn placeholder_is_absent_when_nothing_was_authored() {
    assert_eq!(placeholder_display("", "", ""), None);
}

#[test]
fn placeholder_returns_the_authored_text_unedited() {
    let authored = "  spaced  hint  ";
    assert_eq!(placeholder_display(authored, "", ""), Some(authored));
}
mod variant;
