//! What the style engine implements, published as one authoring fragment.
//!
//! The property and shorthand entries are generated from the registry, so a
//! row added there is authorable the moment it exists and no second list can
//! disagree with it. Selector constructs and pseudo-classes are named here
//! because the selector parser is the only place they exist.

use acacia_api_desc::DescriptorKey;
use acacia_ui_api::{UiAuthoringEntryKind, UiAuthoringFragment};

use crate::property::registry::{longhands, shorthand_css_names};

/// The owner key every style entry is filed under.
pub const STYLE_AUTHORING_OWNER: &str = "acacia-ui-style";

/// The version of the style authoring schema.
pub const STYLE_AUTHORING_SCHEMA_VERSION: u32 = 1;

/// Coverage owner of the cascade surface.
const CASCADE_SCENARIO: &str = "ui_style_cascade";

/// Coverage owner of the matching surface.
const SELECTOR_SCENARIO: &str = "ui_style_selectors";

/// Selector constructs the matcher supports.
const SELECTORS: &[&str] = &[
    "type",
    "class",
    "id",
    "universal",
    "attribute",
    "descendant",
    "child",
];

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
    "selected",
    "placeholder-shown",
    "state",
];

/// Pseudo-elements the engine gives a style of its own, in
/// [`crate::selector::PseudoElement`] order. The derived boxes are not here:
/// the runtime owns them, but no selector parses their names yet, so nothing
/// an author writes can reach one.
const PSEUDO_ELEMENTS: &[&str] = &["selection"];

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
            .core_entry(
                UiAuthoringEntryKind::Property,
                descriptor.name(),
                CASCADE_SCENARIO,
            )
            .expect("longhand names are descriptor keys");
    }
    for name in shorthand_css_names() {
        fragment = fragment
            .core_entry(UiAuthoringEntryKind::Shorthand, name, CASCADE_SCENARIO)
            .expect("shorthand names are descriptor keys");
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
            .core_entry(
                UiAuthoringEntryKind::PseudoElement,
                *name,
                SELECTOR_SCENARIO,
            )
            .expect("pseudo-element names are descriptor keys");
    }
    fragment
}

#[cfg(test)]
#[path = "tests/authoring/mod.rs"]
mod tests;
