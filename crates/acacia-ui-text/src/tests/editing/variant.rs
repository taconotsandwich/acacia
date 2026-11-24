use super::*;

#[test]
fn digit_only_fields_reject_whole_invalid_edits_and_keep_the_selection() {
    let policy = TextFieldPolicy {
        filter: TextInputFilter::Digits,
        ..TextFieldPolicy::default()
    };
    let mut field = TextFieldState::default();
    field.apply("42", policy, TextFieldOp::SelectAll);
    for text in ["-1", "+1", "1.5", "2e3", "12px", "１２", "١٢"] {
        for op in [
            TextFieldOp::Commit(text),
            TextFieldOp::Clipboard(ClipboardAction::Paste(text)),
        ] {
            assert_eq!(field.apply("42", policy, op).value, None, "{text}");
            assert_eq!(field.selection().range(), 0..2);
        }
    }
    let composition = TextComposition::new("１２", None);
    field.apply("42", policy, TextFieldOp::Compose(Some(&composition)));
    assert!(field.is_composing());
    let rejected = field.apply("42", policy, TextFieldOp::Commit("１２"));
    assert_eq!(rejected.value, None);
    assert!(!field.is_composing());
    assert_eq!(field.selection().range(), 0..2);
    let accepted = field.apply("42", policy, TextFieldOp::Commit("18446744073709551615"));
    assert_eq!(accepted.value.as_deref(), Some("18446744073709551615"));
    assert_eq!(
        field
            .apply(
                accepted.value.as_deref().unwrap(),
                policy,
                TextFieldOp::History(HistoryStep::Back)
            )
            .value
            .as_deref(),
        Some("42")
    );
    field.apply("42", policy, TextFieldOp::SelectAll);
    let removed = field.apply("42", policy, TextFieldOp::Clipboard(ClipboardAction::Cut));
    assert_eq!(removed.value.as_deref(), Some(""));
    assert_eq!(removed.copied.as_deref(), Some("42"));
}

#[test]
fn numeric_drafts_accept_partial_exponents_but_refuse_junk_and_nonfinite_numbers() {
    for text in ["", "-", "+.", "2.", "2e", "2e-", "-2.5e+3"] {
        assert!(numeric_draft(text), "{text}");
    }
    for text in ["NaN", "inf", "2e999", "1.2.3", "2-1", "e", "2e1e2", "12px"] {
        assert!(!numeric_draft(text), "{text}");
    }
    let mut field = TextFieldState::default();
    field.seat_after("12");
    let policy = TextFieldPolicy {
        filter: TextInputFilter::Decimal,
        ..TextFieldPolicy::default()
    };
    assert_eq!(
        field.apply("12", policy, TextFieldOp::Commit("no")).value,
        None
    );
    assert_eq!(
        field
            .apply(
                "12",
                policy,
                TextFieldOp::Clipboard(ClipboardAction::Paste("px"))
            )
            .value,
        None
    );
    assert_eq!(field.selection().caret(), 2);
    assert_eq!(
        field
            .apply("12", policy, TextFieldOp::Commit("e-"))
            .value
            .as_deref(),
        Some("12e-")
    );
}

#[test]
fn multiline_paste_preserves_breaks_and_line_navigation_uses_grapheme_columns() {
    let policy = TextFieldPolicy {
        multiline: true,
        ..TextFieldPolicy::default()
    };
    let mut field = TextFieldState::default();
    let change = field.apply(
        "",
        policy,
        TextFieldOp::Clipboard(ClipboardAction::Paste("ab\r\n世e\u{301}\nxyz")),
    );
    let text = change.value.unwrap();
    assert_eq!(text, "ab\n世e\u{301}\nxyz");
    field.apply(
        &text,
        policy,
        TextFieldOp::Keys(TextEditKeys {
            up: true,
            ..TextEditKeys::default()
        }),
    );
    assert_eq!(field.selection().caret(), "ab\n世e\u{301}".len());
    field.apply(
        &text,
        policy,
        TextFieldOp::Keys(TextEditKeys {
            home: true,
            ..TextEditKeys::default()
        }),
    );
    assert_eq!(field.selection().caret(), 3);
    field.apply(
        &text,
        policy,
        TextFieldOp::Keys(TextEditKeys {
            end: true,
            ..TextEditKeys::default()
        }),
    );
    assert_eq!(field.selection().caret(), "ab\n世e\u{301}".len());
}

#[test]
fn password_masks_map_graphemes_without_replacing_the_source_value() {
    let source = "a世e\u{301}";
    assert_eq!(mask_text(source), "•••");
    for offset in [0, 1, 4, source.len()] {
        assert_eq!(
            unmasked_offset(source, masked_offset(source, offset)),
            offset
        );
    }
}

/// A field typing, an input method and the clipboard can fill to four
/// characters.
const FOUR: TextFieldPolicy = TextFieldPolicy {
    read_only: false,
    secret: false,
    multiline: false,
    filter: TextInputFilter::Unrestricted,
    max_length: Some(4),
};

#[test]
fn a_length_limit_cuts_input_after_the_last_cluster_that_fits() {
    let mut field = TextFieldState::default();
    let value = field.apply("", FOUR, TextFieldOp::Commit("abcdef")).value;
    assert_eq!(value.as_deref(), Some("abcd"));
    assert_eq!(field.selection().caret(), 4);
    assert_eq!(
        field.apply("abcd", FOUR, TextFieldOp::Commit("x")).value,
        None,
        "a full field takes nothing more"
    );

    field.apply("abcd", FOUR, TextFieldOp::SelectAll);
    field.apply(
        "abcd",
        FOUR,
        TextFieldOp::Place {
            offset: 1,
            affinity: TextAffinity::Downstream,
            extend: false,
        },
    );
    field.apply(
        "abcd",
        FOUR,
        TextFieldOp::Place {
            offset: 3,
            affinity: TextAffinity::Downstream,
            extend: true,
        },
    );
    let pasted = field.apply(
        "abcd",
        FOUR,
        TextFieldOp::Clipboard(ClipboardAction::Paste("xyz")),
    );
    assert_eq!(
        pasted.value.as_deref(),
        Some("axyd"),
        "a paste gets the room the selection it replaces frees"
    );
    assert_eq!(field.selection().caret(), 3);

    let mut field = TextFieldState::default();
    field.seat_after("abc");
    assert_eq!(
        field
            .apply("abc", FOUR, TextFieldOp::Commit("e\u{301}"))
            .value,
        None,
        "a cluster that does not fit whole is cut whole"
    );
    assert_eq!(
        field
            .apply("abc", FOUR, TextFieldOp::Commit("世界"))
            .value
            .as_deref(),
        Some("abc世")
    );
}

#[test]
fn a_value_past_its_limit_can_be_shortened_but_not_lengthened() {
    let mut field = TextFieldState::default();
    field.seat_after("abcdef");
    assert_eq!(
        field.apply("abcdef", FOUR, TextFieldOp::Commit("g")).value,
        None
    );
    let shorter = field.apply(
        "abcdef",
        FOUR,
        TextFieldOp::Keys(TextEditKeys {
            backspace: true,
            ..TextEditKeys::default()
        }),
    );
    assert_eq!(shorter.value.as_deref(), Some("abcde"));
}

#[test]
fn a_composition_is_held_to_the_limit_when_it_commits() {
    let mut field = TextFieldState::default();
    field.seat_after("ab");
    let composition = TextComposition::new("にほん", None);
    field.apply("ab", FOUR, TextFieldOp::Compose(Some(&composition)));
    assert!(
        field.is_composing(),
        "what is still being composed is not cut"
    );
    let committed = field.apply("ab", FOUR, TextFieldOp::Commit("にほん"));
    assert_eq!(committed.value.as_deref(), Some("abにほ"));
    assert!(!field.is_composing());
}
