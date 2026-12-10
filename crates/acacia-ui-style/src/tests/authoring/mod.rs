use acacia_ui_api::{UiAuthoringEntryKind, UiAuthoringObligation, UiPropertyValue, UiPropertyValueData};
use std::collections::BTreeMap;

use crate::authoring::{STYLE_AUTHORING_OWNER, style_authoring_fragment};
use crate::property::registry::{longhands, shorthand_css_names};
use crate::selector::PseudoClass;

mod compound;

#[test]
fn every_registry_longhand_is_authorable() {
    let fragment = style_authoring_fragment();

    let properties: Vec<&str> = fragment
        .entries()
        .iter()
        .filter(|entry| entry.kind() == UiAuthoringEntryKind::Property)
        .map(|entry| entry.name())
        .collect();
    let expected: Vec<&str> = longhands().iter().map(|descriptor| descriptor.name()).collect();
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
        PseudoClass::Enabled,
        PseudoClass::ReadOnly,
        PseudoClass::ReadWrite,
        PseudoClass::InRange,
        PseudoClass::OutOfRange,
        PseudoClass::Default,
        PseudoClass::Open,
        PseudoClass::PopoverOpen,
        PseudoClass::Modal,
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

    assert_eq!(
        declared,
        [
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
        ]
    );
    // Declaring a name here promises an author a rule can be written against
    // it, so every one of them has to parse.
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
        assert!(matches!(entry.obligation(), UiAuthoringObligation::Core { .. }));
        assert!(entry.key().as_str().starts_with(&format!("{STYLE_AUTHORING_OWNER}.")));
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

/// Every keyword any row accepts is authorable, once. A keyword is one entry
/// however many properties take it, because it is one spelling with one
/// meaning; which properties accept it is the row's business, not the
/// manifest's.
#[test]
fn every_declared_keyword_is_authorable_once() {
    let fragment = style_authoring_fragment();

    let keywords: Vec<&str> = fragment
        .entries()
        .iter()
        .filter(|entry| entry.kind() == UiAuthoringEntryKind::Keyword)
        .map(|entry| entry.name())
        .collect();
    let expected: Vec<&str> = crate::authoring::keyword_spellings();
    assert!(!expected.is_empty(), "the registry declares keywords");
    assert_eq!(keywords, expected);
}

/// A keyword identifier is derived from its spelling, so one spelling is one
/// number everywhere. Two spellings sharing a number would make two keywords
/// indistinguishable to every surface that names one, so the derivation is
/// pinned by checking that none do.
#[test]
fn keyword_identifiers_are_derived_from_the_spelling_and_do_not_collide() {
    let mut seen: BTreeMap<u32, &str> = BTreeMap::new();
    for spelling in crate::authoring::keyword_spellings() {
        let id = crate::authoring::keyword_identity(spelling);
        assert!(!id.is_zero(), "`{spelling}` must have an identifier");
        assert_eq!(
            id,
            crate::authoring::keyword_identity(spelling),
            "`{spelling}` derives the same identifier every time"
        );
        if let Some(other) = seen.insert(id.get(), spelling) {
            panic!("`{spelling}` and `{other}` derive the same identifier {}", id.get());
        }
    }
}

/// The typed write path and the CSS parser accept the same keywords: every
/// spelling a row lists parses as that row's value, and the canonical value
/// naming it reads as the very same declaration. The registry row is the one
/// place either path asks.
#[test]
fn a_declared_keyword_reads_the_same_typed_as_it_does_parsed() {
    for row in longhands() {
        for spelling in row.keywords() {
            let parsed = row
                .parse_value(spelling)
                .unwrap_or_else(|error| panic!("`{}` parses `{spelling}`: {error}", row.name()));
            let value = UiPropertyValue::new(UiPropertyValueData::Keyword(crate::authoring::keyword_identity(
                spelling,
            )));
            assert_eq!(
                row.declaration_from_value(&value, &[]),
                Ok(parsed),
                "`{}` reads `{spelling}` the same either way",
                row.name()
            );
        }
    }
}

/// A keyword a row does not list is refused by that row, even though the same
/// spelling is a value somewhere else. The identifier says which keyword, and
/// the row says whether this property takes it.
#[test]
fn a_keyword_one_property_accepts_is_not_a_value_for_another() {
    let display = longhands()
        .iter()
        .find(|row| row.name() == "display")
        .expect("display is a longhand");
    let width = longhands()
        .iter()
        .find(|row| row.name() == "width")
        .expect("width is a longhand");
    let flex = UiPropertyValue::new(UiPropertyValueData::Keyword(crate::authoring::keyword_identity("flex")));
    let auto = UiPropertyValue::new(UiPropertyValueData::Keyword(crate::authoring::keyword_identity("auto")));

    assert!(display.declaration_from_value(&flex, &[]).is_ok());
    assert!(width.declaration_from_value(&auto, &[]).is_ok());
    assert_eq!(
        width.declaration_from_value(&flex, &[]),
        Err(crate::property::registry::UiValueRefusal::UnsupportedValue),
        "`flex` is a display value and not a width one"
    );
}
#[test]
fn background_image_reads_a_catalog_key_from_a_typed_value() {
    let row = longhands()
        .iter()
        .find(|row| row.name() == "background-image")
        .expect("background-image is a longhand");
    let arena = b"..logo.png";
    let url = UiPropertyValue::new(UiPropertyValueData::String(acacia_ui_api::UiStringRef {
        offset: 2,
        byte_len: 8,
    }));
    assert_eq!(
        row.declaration_from_value(&url, arena),
        Ok(crate::property::CssProperty::BackgroundImage(vec![
            crate::property::BackgroundImage::Url("logo.png".to_owned())
        ]))
    );
}
