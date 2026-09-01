use super::*;

#[test]
fn text_edit_inserts_typed_characters_at_caret() {
    let (text, caret) = apply_text_edit("ac", 1, "b", TextEditKeys::default());
    assert_eq!(text, "abc");
    assert_eq!(caret, 2);
}

#[test]
fn text_edit_ignores_control_characters() {
    let keys = TextEditKeys::default();
    let (text, caret) = apply_text_edit("", 0, "\u{8}\t\r\n", keys);
    assert_eq!(text, "");
    assert_eq!(caret, 0);
}

#[test]
fn text_edit_backspace_removes_before_caret() {
    let keys = TextEditKeys {
        backspace: true,
        ..Default::default()
    };
    let (text, caret) = apply_text_edit("abc", 2, "", keys);
    assert_eq!(text, "ac");
    assert_eq!(caret, 1);
}

#[test]
fn text_edit_delete_removes_at_caret() {
    let keys = TextEditKeys {
        delete: true,
        ..Default::default()
    };
    let (text, caret) = apply_text_edit("abc", 1, "", keys);
    assert_eq!(text, "ac");
    assert_eq!(caret, 1);
}

#[test]
fn text_edit_navigation_moves_caret_only() {
    let left = TextEditKeys {
        left: true,
        ..Default::default()
    };
    assert_eq!(apply_text_edit("abc", 2, "", left), ("abc".to_owned(), 1));
    let right = TextEditKeys {
        right: true,
        ..Default::default()
    };
    assert_eq!(apply_text_edit("abc", 1, "", right), ("abc".to_owned(), 2));
    let home = TextEditKeys {
        home: true,
        ..Default::default()
    };
    assert_eq!(apply_text_edit("abc", 3, "", home), ("abc".to_owned(), 0));
    let end = TextEditKeys {
        end: true,
        ..Default::default()
    };
    assert_eq!(apply_text_edit("abc", 0, "", end), ("abc".to_owned(), 3));
}

#[test]
fn text_edit_navigation_clamps_at_bounds() {
    let left = TextEditKeys {
        left: true,
        ..Default::default()
    };
    assert_eq!(apply_text_edit("abc", 0, "", left).1, 0);
    let right = TextEditKeys {
        right: true,
        ..Default::default()
    };
    assert_eq!(apply_text_edit("abc", 3, "", right).1, 3);
}

#[test]
fn text_edit_treats_combining_sequence_as_one_grapheme() {
    let combined = "e\u{301}x";
    let left = TextEditKeys {
        left: true,
        ..Default::default()
    };
    assert_eq!(apply_text_edit(combined, combined.len(), "", left).1, 3);

    let backspace = TextEditKeys {
        backspace: true,
        ..Default::default()
    };
    assert_eq!(
        apply_text_edit(combined, 3, "", backspace),
        ("x".to_owned(), 0)
    );
}

#[test]
fn text_edit_treats_emoji_zwj_sequence_as_one_grapheme() {
    let family = "👨‍👩‍👧‍👦";
    let text = format!("{family}!");
    let delete = TextEditKeys {
        delete: true,
        ..Default::default()
    };
    assert_eq!(apply_text_edit(&text, 0, "", delete), ("!".to_owned(), 0));

    let right = TextEditKeys {
        right: true,
        ..Default::default()
    };
    assert_eq!(apply_text_edit(&text, 0, "", right).1, family.len());
}

#[test]
fn text_edit_uses_utf8_byte_caret_positions() {
    let (text, caret) = apply_text_edit("é", "é".len(), "你", TextEditKeys::default());
    assert_eq!(text, "é你");
    assert_eq!(caret, "é你".len());
}

#[test]
fn text_edit_clamps_invalid_caret_to_a_grapheme_boundary() {
    let text = "e\u{301}x";
    assert_eq!(clamp_grapheme_boundary(text, 2), 0);
    assert_eq!(
        apply_text_edit(text, 2, "z", TextEditKeys::default()),
        ("ze\u{301}x".to_owned(), 1)
    );
}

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
