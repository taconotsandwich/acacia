//! Style longhands and element state share one identifier space and one set of
//! names, so a property is found by either without saying which half it is in.

use std::collections::BTreeSet;

use acacia_ui_api::{STATE_PROPERTIES, UiPropertyAccess, UiPropertyId, UiPropertyValueKind};

use super::*;

/// Every element state property with the identifier and name it keeps.
const PINNED_STATE: &[(u32, &str)] = &[
    (1000, "text"),
    (1001, "value"),
    (1002, "selected-index"),
    (1003, "selected-keys"),
    (1004, "checked"),
    (1005, "selected-key"),
    (1006, "enabled"),
    (1007, "visible"),
    (1008, "expanded"),
    (1009, "readonly"),
    (1010, "digits-only"),
    (1011, "image"),
    (1012, "class"),
    (1013, "path"),
    (1014, "key-claims"),
    (1015, "scroll-offset"),
    (1016, "rect"),
    (1017, "focus-within"),
    (1018, "stroke-width"),
];

#[test]
fn element_state_keeps_its_identifiers_and_names() {
    let rows: Vec<(u32, &str)> = STATE_PROPERTIES
        .iter()
        .map(|row| (row.id.get(), row.name))
        .collect();
    assert_eq!(rows, PINNED_STATE);
}

#[test]
fn element_state_sits_in_its_own_block_above_every_longhand() {
    let highest_longhand = longhands().last().unwrap().id().get();
    assert!(highest_longhand < 1000);
    for row in STATE_PROPERTIES {
        assert!((1000..1100).contains(&row.id.get()), "{}", row.name);
    }
}

#[test]
fn the_reserved_blocks_ascend_and_never_overlap() {
    assert_eq!(UI_PROPERTY_BLOCKS[0].first, 1, "zero names no property");
    for block in UI_PROPERTY_BLOCKS {
        assert!(block.first <= block.last, "{}", block.concern);
    }
    for pair in UI_PROPERTY_BLOCKS.windows(2) {
        assert!(
            pair[0].last < pair[1].first,
            "{} runs into {}",
            pair[0].concern,
            pair[1].concern
        );
    }
    let concerns: BTreeSet<&str> = UI_PROPERTY_BLOCKS.iter().map(|b| b.concern).collect();
    assert_eq!(concerns.len(), UI_PROPERTY_BLOCKS.len());
}

#[test]
fn every_property_lies_in_a_reserved_block_of_its_own_half() {
    for row in longhands() {
        let id = row.id().get();
        let block =
            UiPropertyBlock::of(id).unwrap_or_else(|| panic!("{} is unreserved", row.name()));
        assert!(block.last < 1000, "{} is in {}", row.name(), block.concern);
    }
    for row in STATE_PROPERTIES {
        let block = UiPropertyBlock::of(row.id.get())
            .unwrap_or_else(|| panic!("{} is unreserved", row.name));
        assert_eq!(block.concern, "element state", "{}", row.name);
    }
    assert!(UiPropertyBlock::of(0).is_none());
    assert!(UiPropertyBlock::of(999).is_none());
    assert!(UiPropertyBlock::of(1100).is_none());
}

#[test]
fn no_name_or_identifier_is_carried_by_two_properties() {
    let mut names = BTreeSet::new();
    let mut ids = BTreeSet::new();
    let style = longhands().iter().map(|row| (row.id(), row.name()));
    let state = STATE_PROPERTIES.iter().map(|row| (row.id, row.name));
    for (id, name) in style.chain(state) {
        assert!(ids.insert(id.get()), "{name} repeats identifier {id:?}");
        assert!(names.insert(name), "{name} is declared twice");
    }
}

#[test]
fn a_property_is_found_by_identifier_or_name_in_either_half() {
    let width = UiProperty::named("width").unwrap();
    assert!(matches!(width, UiProperty::Style(_)));
    assert_eq!(UiProperty::find(width.id()).unwrap().name(), "width");

    let text = UiProperty::find(UiPropertyId::TEXT).unwrap();
    assert!(matches!(text, UiProperty::State(_)));
    assert_eq!(text.name(), "text");
    assert_eq!(UiProperty::named("text").unwrap().id(), UiPropertyId::TEXT);
    assert_eq!(text.value_kinds(), [UiPropertyValueKind::String]);

    assert!(UiProperty::find(UiPropertyId::new(999)).is_none());
    assert!(UiProperty::named("margin").is_none(), "a shorthand");
}

#[test]
fn a_longhand_is_read_and_written_as_its_kinds_and_animated_as_its_row_says() {
    for row in longhands() {
        let access = row.access();
        let valued = !row.value_kinds().is_empty();
        assert_eq!(
            access.allows(UiPropertyAccess::READ),
            valued,
            "{}",
            row.name()
        );
        assert_eq!(
            access.allows(UiPropertyAccess::WRITE),
            valued,
            "{}",
            row.name()
        );
        assert_eq!(
            access.allows(UiPropertyAccess::CLEAR),
            valued,
            "{}",
            row.name()
        );
        assert_eq!(
            access.allows(UiPropertyAccess::ANIMATE),
            row.interpolation() != UiInterpolation::Discrete,
            "{}",
            row.name()
        );
        assert!(!access.allows(UiPropertyAccess::BIND), "{}", row.name());
    }
}

#[test]
fn element_state_says_what_may_be_done_with_it() {
    let access = |id| UiProperty::find(id).unwrap().access();
    let all = UiPropertyAccess::READ
        .with(UiPropertyAccess::WRITE)
        .with(UiPropertyAccess::BIND);
    assert_eq!(access(UiPropertyId::TEXT), all);
    assert_eq!(access(UiPropertyId::RECT), UiPropertyAccess::READ);
    assert!(!access(UiPropertyId::RECT).allows(UiPropertyAccess::WRITE));
    assert!(!access(UiPropertyId::EXPANDED).allows(UiPropertyAccess::READ));
    // Only state that can hold nothing can be emptied.
    assert!(!access(UiPropertyId::TEXT).allows(UiPropertyAccess::CLEAR));
    for selection in [
        UiPropertyId::SELECTED_INDEX,
        UiPropertyId::SELECTED_KEY,
        UiPropertyId::SELECTED_KEYS,
    ] {
        assert!(access(selection).allows(UiPropertyAccess::CLEAR));
    }
    for row in STATE_PROPERTIES {
        assert!(
            !row.access.allows(UiPropertyAccess::ANIMATE),
            "{}",
            row.name
        );
        assert_ne!(row.access, UiPropertyAccess::NONE, "{}", row.name);
    }
}
