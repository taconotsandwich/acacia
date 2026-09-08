use super::*;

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
        numeric: true,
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
