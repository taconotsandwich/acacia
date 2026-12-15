//! The words an author writes for the modes this crate names.

use crate::navigation::UISelectionMode;

#[test]
fn a_declared_selection_mode_is_the_word_that_declares_it() {
    for mode in UISelectionMode::ALL.iter().copied() {
        assert_eq!(
            UISelectionMode::from_authored(mode.authored()),
            mode,
            "{mode:?} reads back the word it is written with"
        );
    }
    assert_eq!(
        UISelectionMode::None.authored(),
        None,
        "an element that selects nothing declares nothing"
    );
}

#[test]
fn a_mode_is_never_guessed_from_a_word_no_one_defined() {
    assert_eq!(UISelectionMode::from_authored(None), UISelectionMode::None);
    assert_eq!(UISelectionMode::from_authored(Some("")), UISelectionMode::None);
    assert_eq!(
        UISelectionMode::from_authored(Some("single")),
        UISelectionMode::None,
        "the authored word is the one the engine spells, not a legacy spelling"
    );
    assert_eq!(
        UISelectionMode::from_authored(Some("True")),
        UISelectionMode::None,
        "the authored word is lowercase, not a near miss"
    );
}

#[test]
fn a_collection_uses_aria_multiselectable_while_select_uses_multiple() {
    assert_eq!(
        UISelectionMode::for_element("select", Some("true"), None),
        UISelectionMode::Single
    );
    assert_eq!(
        UISelectionMode::for_element("select", None, Some("")),
        UISelectionMode::Multiple
    );
    assert_eq!(
        UISelectionMode::for_element("select", None, Some("true")),
        UISelectionMode::Multiple
    );
    assert_eq!(
        UISelectionMode::for_element("select", None, Some("false")),
        UISelectionMode::Single
    );
    assert_eq!(
        UISelectionMode::for_element("select", None, None),
        UISelectionMode::Single
    );
    for tag in ["acacia-list-view", "acacia-tree-view", "table"] {
        assert_eq!(UISelectionMode::for_element(tag, None, None), UISelectionMode::None);
        assert_eq!(
            UISelectionMode::for_element(tag, Some("false"), None),
            UISelectionMode::Single
        );
        assert_eq!(
            UISelectionMode::for_element(tag, Some("true"), None),
            UISelectionMode::Multiple
        );
    }
}
