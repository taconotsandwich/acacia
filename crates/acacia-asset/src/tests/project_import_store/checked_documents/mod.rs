use core::cell::Cell;

use super::{CheckedDocuments, KEPT_TEXT_BYTES};
use crate::hash_bytes;

/// The value of `source`, and whether the text was checked for it.
fn value(documents: &CheckedDocuments<usize>, source: &str) -> (usize, bool) {
    let checked = Cell::new(false);
    let value = documents
        .value(&hash_bytes(source.as_bytes()), source, |source| {
            checked.set(true);
            Ok::<_, ()>(source.len())
        })
        .unwrap();
    (value, checked.get())
}

#[test]
fn a_text_is_checked_once_and_another_text_again() {
    let documents = CheckedDocuments::new();

    assert_eq!(value(&documents, "one"), (3, true));
    assert_eq!(value(&documents, "one"), (3, false));
    assert_eq!(value(&documents, "other"), (5, true));
    assert_eq!(value(&documents, "one"), (3, false));
}

#[test]
fn a_refused_text_is_checked_again() {
    let documents = CheckedDocuments::new();
    let sha256 = hash_bytes(b"one");

    assert_eq!(
        documents.value(&sha256, "one", |_| Err::<usize, _>("refused")),
        Err("refused")
    );
    assert_eq!(value(&documents, "one"), (3, true));
}

#[test]
fn the_texts_not_used_for_longest_are_dropped_above_the_limit() {
    let documents = CheckedDocuments::new();
    let half = |letter: &str| letter.repeat(KEPT_TEXT_BYTES / 2);
    let (a, b, c) = (half("a"), half("b"), half("c"));

    assert!(value(&documents, &a).1);
    assert!(value(&documents, &b).1);
    assert!(!value(&documents, &a).1, "two halves are within the limit");
    assert!(value(&documents, &c).1);
    assert!(!value(&documents, &a).1, "used after `b`");
    assert!(value(&documents, &b).1, "dropped for `c`");
}
