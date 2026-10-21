use acacia_ui_api::{UiAuthoringEntryKind, UiAuthoringObligation, SELECTION_MODE_ATTRIBUTE};

use crate::authoring::{core_authoring_fragment, CORE_AUTHORING_OWNER};
use crate::compiled::CompiledBindingTarget;

fn names(kind: UiAuthoringEntryKind) -> Vec<String> {
    core_authoring_fragment()
        .entries()
        .iter()
        .filter(|entry| entry.kind() == kind)
        .map(|entry| entry.name().to_owned())
        .collect()
}

#[test]
fn the_control_elements_the_control_surface_owns_are_authorable() {
    let elements = names(UiAuthoringEntryKind::Element);

    for control in [
        "button",
        "input",
        "textarea",
        "toggle",
        "slider",
        "radio",
        "radio-group",
        "progress",
    ] {
        assert!(elements.iter().any(|name| name == control), "{control}");
    }
}

#[test]
fn every_control_attribute_the_control_surface_reads_is_authorable() {
    let attributes = names(UiAuthoringEntryKind::Attribute);

    for stated in [
        "name",
        "value",
        "checked",
        "disabled",
        "min",
        "max",
        "step",
        "indeterminate",
    ] {
        assert!(attributes.iter().any(|name| name == stated), "{stated}");
    }
}

#[test]
fn the_document_elements_the_compiler_reads_are_authorable() {
    let elements = names(UiAuthoringEntryKind::Element);

    for structural in ["html", "head", "body", "style", "link", "div", "span"] {
        assert!(
            elements.iter().any(|name| name == structural),
            "{structural}"
        );
    }
}

#[test]
fn every_binding_attribute_the_compiler_understands_is_authorable() {
    let attributes = names(UiAuthoringEntryKind::Attribute);

    for target in CompiledBindingTarget::ALL {
        assert!(
            attributes.iter().any(|name| name == target.attribute()),
            "{}",
            target.attribute()
        );
    }
    assert!(
        attributes
            .iter()
            .any(|name| name == SELECTION_MODE_ATTRIBUTE),
        "a selection binding is only writable where the selection is declared"
    );
}

#[test]
fn every_accessibility_attribute_the_semantic_tree_reads_is_authorable() {
    let attributes = names(UiAuthoringEntryKind::Attribute);

    for stated in [
        "accessibility-role",
        "accessibility-label",
        "accessibility-description",
        "accessibility-value",
    ] {
        assert!(attributes.iter().any(|name| name == stated), "{stated}");
    }
}

#[test]
fn every_focus_attribute_the_focus_model_reads_is_authorable() {
    let attributes = names(UiAuthoringEntryKind::Attribute);

    for stated in [
        "focusable",
        "key-claims",
        "tab-index",
        "default-focus",
        "focus-scope",
        "navigation-left",
        "navigation-right",
        "navigation-up",
        "navigation-down",
    ] {
        assert!(attributes.iter().any(|name| name == stated), "{stated}");
    }
}

#[test]
fn no_element_or_attribute_is_declared_twice() {
    let mut elements = names(UiAuthoringEntryKind::Element);
    let count = elements.len();
    elements.sort();
    elements.dedup();
    assert_eq!(elements.len(), count);

    let mut attributes = names(UiAuthoringEntryKind::Attribute);
    let count = attributes.len();
    attributes.sort();
    attributes.dedup();
    assert_eq!(attributes.len(), count);
}

#[test]
fn core_entries_are_engine_owned() {
    let fragment = core_authoring_fragment();

    assert_eq!(fragment.owner().as_str(), CORE_AUTHORING_OWNER);
    assert_eq!(fragment.runtime_extension(), None);
    for entry in fragment.entries() {
        assert!(matches!(
            entry.obligation(),
            UiAuthoringObligation::Core { .. }
        ));
    }
}
