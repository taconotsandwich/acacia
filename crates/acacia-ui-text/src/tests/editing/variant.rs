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
