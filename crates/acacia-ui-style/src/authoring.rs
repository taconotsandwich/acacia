//! What the style engine implements, published as one authoring fragment.
//!
//! The property, shorthand, and keyword entries are generated from the
//! registry, so a row added there is authorable the moment it exists and no
//! second list can disagree with it. Selector constructs and pseudo-classes
//! are named here because the selector parser is the only place they exist.
//!
//! A keyword is filed once for the whole engine rather than once per property
//! that accepts it: the spelling is what carries the identity, and a property
//! says which spellings it takes by publishing its own keyword list. That is
//! what makes [`acacia_ui_api::UiKeywordId::from_spelling`] answer the same
//! number as the entry a manifest files the keyword under.

use acacia_api_desc::DescriptorKey;
use acacia_ui_api::{UiAuthoringEntryKind, UiAuthoringFragment, UiKeywordId};

use crate::property::registry::{longhands, shorthand_css_names};

/// The owner key every style entry is filed under.
pub const STYLE_AUTHORING_OWNER: &str = "acacia-ui-style";

/// The version of the style authoring schema.
pub const STYLE_AUTHORING_SCHEMA_VERSION: u32 = 0;

/// Coverage owner of the cascade surface.
const CASCADE_SCENARIO: &str = "ui_style_cascade";

/// Coverage owner of the matching surface.
const SELECTOR_SCENARIO: &str = "ui_style_selectors";

/// Selector constructs the matcher supports.
const SELECTORS: &[&str] = &["type", "class", "id", "universal", "attribute", "descendant", "child"];

/// Pseudo-classes the matcher supports, in [`crate::selector::PseudoClass`]
/// order.
const PSEUDO_CLASSES: &[&str] = &[
    "hover",
    "active",
    "focus",
    "focus-visible",
    "focus-within",
    "first-child",
    "last-child",
    "checked",
    "indeterminate",
    "disabled",
    "enabled",
    "read-only",
    "read-write",
    "in-range",
    "out-of-range",
    "default",
    "open",
    "popover-open",
    "modal",
    "placeholder-shown",
    "link",
    "any-link",
    "state",
    "dir",
    "lang",
];

/// Pseudo-elements the engine gives a style of its own, in
/// [`crate::selector::PseudoElement`] order. A name CSS defines and this
/// engine does not is refused by the selector parser, so nothing an author
/// writes can reach anything not named here.
const PSEUDO_ELEMENTS: &[&str] = &[
    "before",
    "after",
    "selection",
    "placeholder",
    "backdrop",
    "-acacia-scrollbar",
    "-acacia-scrollbar-thumb",
    "-acacia-scrollbar-track",
    "-acacia-scrollbar-button",
    "-acacia-scrollbar-corner",
    "-acacia-tooltip",
    "marker",
    "details-content",
    "picker(select)",
    "picker-icon",
    "checkmark",
    "slider-track",
    "slider-fill",
    "slider-thumb",
    "-acacia-picker",
    "color-swatch",
    "file-selector-button",
];

/// Every style surface an author may write.
///
/// # Panics
///
/// Panics when a registry row or selector name is not a valid descriptor key,
/// which would mean an entry could never be addressed by identity.
pub fn style_authoring_fragment() -> UiAuthoringFragment {
    let owner = DescriptorKey::new(STYLE_AUTHORING_OWNER).expect("style owner key");
    let mut fragment = UiAuthoringFragment::new(owner, STYLE_AUTHORING_SCHEMA_VERSION);
    for descriptor in longhands() {
        fragment = fragment
            .core_entry(UiAuthoringEntryKind::Property, descriptor.name(), CASCADE_SCENARIO)
            .expect("longhand names are descriptor keys");
    }
    for name in shorthand_css_names() {
        fragment = fragment
            .core_entry(UiAuthoringEntryKind::Shorthand, name, CASCADE_SCENARIO)
            .expect("shorthand names are descriptor keys");
    }
    for spelling in keyword_spellings() {
        fragment = fragment
            .core_entry(UiAuthoringEntryKind::Keyword, spelling, CASCADE_SCENARIO)
            .expect("keyword spellings are descriptor keys");
    }
    for name in SELECTORS {
        fragment = fragment
            .core_entry(UiAuthoringEntryKind::Selector, *name, SELECTOR_SCENARIO)
            .expect("selector names are descriptor keys");
    }
    for name in PSEUDO_CLASSES {
        fragment = fragment
            .core_entry(UiAuthoringEntryKind::PseudoClass, *name, SELECTOR_SCENARIO)
            .expect("pseudo-class names are descriptor keys");
    }
    for name in PSEUDO_ELEMENTS {
        fragment = fragment
            .core_entry(UiAuthoringEntryKind::PseudoElement, *name, SELECTOR_SCENARIO)
            .expect("pseudo-element names are descriptor keys");
    }
    fragment
}

/// Every keyword spelling any registry row accepts, once each and ordered.
///
/// Two properties that accept the same spelling file one entry between them,
/// so the manifest describes the engine's keyword vocabulary rather than the
/// cross product of properties and their values.
pub fn keyword_spellings() -> Vec<&'static str> {
    let mut spellings: Vec<&'static str> = longhands()
        .iter()
        .flat_map(|descriptor| descriptor.keywords().iter().copied())
        .collect();
    spellings.sort_unstable();
    spellings.dedup();
    spellings
}

/// The identifier `spelling` carries wherever it is accepted.
///
/// A keyword is one entry in the manifest and one number everywhere, so this
/// is the same identity [`style_authoring_fragment`] files it under and the
/// one a generated language surface publishes.
pub fn keyword_identity(spelling: &str) -> UiKeywordId {
    UiKeywordId::from_spelling(spelling)
}

#[cfg(test)]
#[path = "tests/authoring/mod.rs"]
mod tests;
