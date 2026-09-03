use acacia_ui_api::{UiAuthoringEntryKind, UiAuthoringObligation};

use crate::authoring::{style_authoring_fragment, STYLE_AUTHORING_OWNER};
use crate::property::registry::{longhands, shorthand_css_names};
use crate::selector::PseudoClass;

#[test]
fn every_registry_longhand_is_authorable() {
    let fragment = style_authoring_fragment();

    let properties: Vec<&str> = fragment
        .entries()
        .iter()
        .filter(|entry| entry.kind() == UiAuthoringEntryKind::Property)
        .map(|entry| entry.name())
        .collect();
    let expected: Vec<&str> = longhands()
        .iter()
        .map(|descriptor| descriptor.name())
        .collect();
    assert_eq!(properties, expected);
}

#[test]
fn every_shorthand_is_authorable() {
    let fragment = style_authoring_fragment();

    let shorthands: Vec<&str> = fragment
        .entries()
        .iter()
        .filter(|entry| entry.kind() == UiAuthoringEntryKind::Shorthand)
        .map(|entry| entry.name())
        .collect();
    let expected: Vec<&str> = shorthand_css_names().collect();
    assert_eq!(shorthands, expected);
}

#[test]
fn every_matched_pseudo_class_is_authorable() {
    let fragment = style_authoring_fragment();

    let declared: Vec<&str> = fragment
        .entries()
        .iter()
        .filter(|entry| entry.kind() == UiAuthoringEntryKind::PseudoClass)
        .map(|entry| entry.name())
        .collect();
    let matched = [
        PseudoClass::Hover,
        PseudoClass::Active,
        PseudoClass::Focus,
        PseudoClass::FocusVisible,
        PseudoClass::FocusWithin,
        PseudoClass::FirstChild,
        PseudoClass::LastChild,
        PseudoClass::Checked,
        PseudoClass::Indeterminate,
        PseudoClass::Disabled,
        PseudoClass::Selected,
        PseudoClass::PlaceholderShown,
        PseudoClass::State(crate::custom_state::intern_custom_state("authorable")),
    ];
    assert_eq!(declared.len(), matched.len());
}

#[test]
fn every_authorable_pseudo_element_is_one_a_selector_parses() {
    let fragment = style_authoring_fragment();

    let declared: Vec<&str> = fragment
        .entries()
        .iter()
        .filter(|entry| entry.kind() == UiAuthoringEntryKind::PseudoElement)
        .map(|entry| entry.name())
        .collect();

    assert_eq!(declared, ["selection"]);
    // The derived boxes exist in the runtime but nothing parses their names,
    // so declaring them here would promise an author something no rule can
    // reach.
    for name in declared {
        let text = format!("div::{name}");
        assert!(
            crate::parser::parse_style_rule(&text, None, Vec::new(), Vec::new()).is_ok(),
            "`{text}` is declared authorable, so it has to parse"
        );
    }
}

#[test]
fn style_entries_are_engine_owned_and_keyed_by_the_style_crate() {
    let fragment = style_authoring_fragment();

    assert_eq!(fragment.owner().as_str(), STYLE_AUTHORING_OWNER);
    assert_eq!(fragment.runtime_extension(), None);
    for entry in fragment.entries() {
        assert!(matches!(
            entry.obligation(),
            UiAuthoringObligation::Core { .. }
        ));
        assert!(entry
            .key()
            .as_str()
            .starts_with(&format!("{STYLE_AUTHORING_OWNER}.")));
    }
}

#[test]
fn the_color_longhand_keeps_one_identity_across_calls() {
    let first = style_authoring_fragment();
    let second = style_authoring_fragment();

    let color = first
        .entries()
        .iter()
        .find(|entry| entry.kind() == UiAuthoringEntryKind::Property && entry.name() == "color")
        .expect("color longhand");
    let again = second
        .entries()
        .iter()
        .find(|entry| entry.kind() == UiAuthoringEntryKind::Property && entry.name() == "color")
        .expect("color longhand");
    assert_eq!(color.id(), again.id());
    assert_eq!(color.key().as_str(), "acacia-ui-style.property.color");
}
