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
