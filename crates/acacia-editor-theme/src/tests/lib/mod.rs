use std::collections::BTreeSet;

use super::{COLOR_TOKENS, CONTENT_INSET, LENGTH_TOKENS, STRING_TOKENS, TEXT_COLUMN};

fn token_names() -> impl Iterator<Item = &'static str> {
    COLOR_TOKENS
        .iter()
        .map(|(name, _)| *name)
        .chain(LENGTH_TOKENS.iter().map(|(name, _)| *name))
        .chain(STRING_TOKENS.iter().map(|(name, _)| *name))
}

#[test]
fn token_names_are_unique() {
    let mut names = BTreeSet::new();

    for name in token_names() {
        assert!(names.insert(name), "duplicate theme token name `{name}`");
    }
}

#[test]
fn token_names_are_valid_style_identifiers() {
    for name in token_names() {
        let bytes = name.as_bytes();
        assert!(
            bytes.first().is_some_and(|byte| byte.is_ascii_lowercase()),
            "theme token name must start with an ASCII lowercase letter: `{name}`"
        );
        assert!(
            bytes.iter().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-'
            }),
            "theme token name contains an invalid style identifier byte: `{name}`"
        );
        assert!(
            !name.ends_with('-'),
            "theme token name must not end with `-`: `{name}`"
        );
        assert!(
            !name.contains("--"),
            "theme token name must not contain `--`: `{name}`"
        );
    }
}

#[test]
fn token_arrays_are_non_empty() {
    assert!(!COLOR_TOKENS.is_empty());
    assert!(!LENGTH_TOKENS.is_empty());
    assert!(!STRING_TOKENS.is_empty());
}

#[test]
fn text_column_is_derived_from_content_inset() {
    assert_eq!(TEXT_COLUMN, CONTENT_INSET + 10.0);
}
