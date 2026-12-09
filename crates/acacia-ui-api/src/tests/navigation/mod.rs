//! The words an author writes for the modes this crate names.

use crate::navigation::UiSelectionMode;

#[test]
fn a_declared_selection_mode_is_the_word_that_declares_it() {
    for mode in UiSelectionMode::ALL.iter().copied() {
        assert_eq!(
            UiSelectionMode::from_authored(mode.authored()),
            mode,
            "{mode:?} reads back the word it is written with"
        );
    }
    assert_eq!(
        UiSelectionMode::None.authored(),
        None,
        "an element that selects nothing declares nothing"
    );
}

#[test]
fn a_mode_is_never_guessed_from_a_word_no_one_defined() {
    assert_eq!(UiSelectionMode::from_authored(None), UiSelectionMode::None);
    assert_eq!(UiSelectionMode::from_authored(Some("")), UiSelectionMode::None);
    assert_eq!(
        UiSelectionMode::from_authored(Some("single")),
        UiSelectionMode::None,
        "the authored word is the one the engine spells, not a legacy spelling"
    );
    assert_eq!(
        UiSelectionMode::from_authored(Some("True")),
        UiSelectionMode::None,
        "the authored word is lowercase, not a near miss"
    );
}

#[test]
fn a_collection_uses_aria_multiselectable_while_select_uses_multiple() {
    assert_eq!(
        UiSelectionMode::for_element("select", Some("true"), None),
        UiSelectionMode::Single
    );
    assert_eq!(
        UiSelectionMode::for_element("select", None, Some("")),
        UiSelectionMode::Multiple
    );
    assert_eq!(
        UiSelectionMode::for_element("select", None, Some("true")),
        UiSelectionMode::Multiple
    );
    assert_eq!(
        UiSelectionMode::for_element("select", None, Some("false")),
        UiSelectionMode::Single
    );
    assert_eq!(
        UiSelectionMode::for_element("select", None, None),
        UiSelectionMode::Single
    );
    for tag in ["acacia-list-view", "acacia-tree-view", "table"] {
        assert_eq!(UiSelectionMode::for_element(tag, None, None), UiSelectionMode::None);
        assert_eq!(
            UiSelectionMode::for_element(tag, Some("false"), None),
            UiSelectionMode::Single
        );
        assert_eq!(
            UiSelectionMode::for_element(tag, Some("true"), None),
            UiSelectionMode::Multiple
        );
    }
}
