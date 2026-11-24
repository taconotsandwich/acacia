use super::*;

/// A field that refuses nothing.
const OPEN: TextFieldPolicy = TextFieldPolicy {
    multiline: false,
    filter: TextInputFilter::Unrestricted,
    read_only: false,
    secret: false,
    max_length: None,
};

/// The selection covering `"bcd"` of `"abcde"`.
fn middle() -> TextSelection {
    TextSelection::new(1, 4, TextAffinity::Downstream)
}

#[test]
fn copying_hands_over_the_selected_text_and_changes_nothing() {
    let edit = apply_clipboard_action("abcde", middle(), OPEN, ClipboardAction::Copy);
    assert_eq!(edit.copied.as_deref(), Some("bcd"));
    assert_eq!(edit.edited, None);
}

#[test]
fn copying_an_empty_selection_leaves_the_clipboard_alone() {
    let edit = apply_clipboard_action("abcde", caret(2), OPEN, ClipboardAction::Copy);
    assert_eq!(
        edit,
        ClipboardEdit::default(),
        "nothing selected puts nothing on the clipboard, rather than clearing it"
    );
}

#[test]
fn cutting_hands_the_text_over_and_removes_it() {
    let edit = apply_clipboard_action("abcde", middle(), OPEN, ClipboardAction::Cut);
    assert_eq!(edit.copied.as_deref(), Some("bcd"));
    assert_eq!(edit.edited, Some(("ae".to_owned(), caret(1))));
}

#[test]
fn pasting_replaces_the_selection_and_leaves_the_caret_after_it() {
    let edit = apply_clipboard_action("abcde", middle(), OPEN, ClipboardAction::Paste("XY"));
    assert_eq!(edit.copied, None, "a paste takes, it does not give");
    assert_eq!(edit.edited, Some(("aXYe".to_owned(), caret(3))));
}

#[test]
fn pasting_at_a_caret_inserts_without_removing_anything() {
    let edit = apply_clipboard_action("abcde", caret(5), OPEN, ClipboardAction::Paste("!"));
    assert_eq!(edit.edited, Some(("abcde!".to_owned(), caret(6))));
}

#[test]
fn a_read_only_field_gives_its_text_but_takes_nothing() {
    let policy = TextFieldPolicy {
        read_only: true,
        secret: false,
        ..OPEN
    };
    assert_eq!(
        apply_clipboard_action("abcde", middle(), policy, ClipboardAction::Copy).copied,
        Some("bcd".to_owned()),
        "read-only is not unreadable"
    );
    assert_eq!(
        apply_clipboard_action("abcde", middle(), policy, ClipboardAction::Cut),
        ClipboardEdit::default(),
        "a cut it cannot finish hands nothing over either"
    );
    assert_eq!(
        apply_clipboard_action("abcde", middle(), policy, ClipboardAction::Paste("XY")),
        ClipboardEdit::default()
    );
}

#[test]
fn a_secret_field_never_hands_its_value_out_but_can_be_replaced() {
    let policy = TextFieldPolicy {
        read_only: false,
        secret: true,
        ..OPEN
    };
    assert_eq!(
        apply_clipboard_action("hunter2", middle(), policy, ClipboardAction::Copy),
        ClipboardEdit::default()
    );
    assert_eq!(
        apply_clipboard_action("hunter2", middle(), policy, ClipboardAction::Cut),
        ClipboardEdit::default(),
        "a cut that cannot copy must not delete either"
    );
    let pasted = apply_clipboard_action("hunter2", middle(), policy, ClipboardAction::Paste("new"));
    assert_eq!(pasted.edited, Some(("hnewer2".to_owned(), caret(4))));
}

#[test]
fn a_paste_folds_line_breaks_into_spaces_and_drops_the_rest() {
    assert_eq!(
        accepted_paste("one\r\ntwo"),
        "one two",
        "a crlf pair is one break"
    );
    assert_eq!(
        accepted_paste("one\rtwo\nthree\u{2028}four"),
        "one two three four"
    );
    assert_eq!(accepted_paste("a\tb"), "a b", "a tab is a gap, not nothing");
    assert_eq!(
        accepted_paste("a\u{0}\u{7}b\u{200b}"),
        "ab\u{200b}",
        "unprintable controls go; a zero-width space is text"
    );
    assert_eq!(accepted_paste("héllo 世界 🎸"), "héllo 世界 🎸");
}

#[test]
fn a_paste_of_nothing_usable_is_refused_whole() {
    assert_eq!(
        apply_clipboard_action("abcde", middle(), OPEN, ClipboardAction::Paste("")),
        ClipboardEdit::default(),
        "an empty clipboard must not silently delete the selection"
    );
    assert_eq!(
        apply_clipboard_action(
            "abcde",
            middle(),
            OPEN,
            ClipboardAction::Paste("\u{0}\u{7}")
        ),
        ClipboardEdit::default()
    );
}

#[test]
fn a_clipboard_action_clamps_a_selection_the_text_outgrew() {
    let stale = TextSelection::new(2, 40, TextAffinity::Downstream);
    let edit = apply_clipboard_action("abc", stale, OPEN, ClipboardAction::Cut);
    assert_eq!(edit.copied.as_deref(), Some("c"));
    assert_eq!(edit.edited, Some(("ab".to_owned(), caret(2))));

    let inside = TextSelection::new(1, 2, TextAffinity::Downstream);
    assert_eq!(
        apply_clipboard_action("e\u{301}x", inside, OPEN, ClipboardAction::Copy),
        ClipboardEdit::default(),
        "both ends snap to grapheme boundaries, which empties this one"
    );
}
