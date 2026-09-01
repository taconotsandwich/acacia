use std::collections::BTreeSet;

use super::*;
use crate::parser::parse_inline_declaration;

/// Every canonical longhand with the identifier it must keep forever, and a
/// value the parser accepts for it.
///
/// Adding a longhand adds one row here and changes no other row. If a future
/// edit renumbers an existing property, this list stops matching.
const PINNED: &[(u32, &str, &str)] = &[
    (1, "display", "flex"),
    (2, "position", "absolute"),
    (3, "overflow", "hidden"),
    (4, "visibility", "hidden"),
    (5, "pointer-events", "none"),
    (6, "cursor", "pointer"),
    (7, "z-index", "3"),
    (20, "flex-direction", "column"),
    (21, "flex-wrap", "wrap"),
    (22, "justify-content", "center"),
    (23, "align-items", "center"),
    (24, "align-self", "center"),
    (25, "flex-grow", "1"),
    (26, "flex-shrink", "0"),
    (27, "flex-basis", "10px"),
    (28, "gap", "4px"),
    (40, "grid-template-columns", "1fr 2fr"),
    (41, "grid-template-rows", "auto"),
    (42, "grid-column", "1"),
    (43, "grid-row", "2"),
    (60, "width", "10px"),
    (61, "height", "20px"),
    (62, "min-width", "1px"),
    (63, "min-height", "2px"),
    (64, "max-width", "100px"),
    (65, "max-height", "200px"),
    (80, "top", "1px"),
    (81, "right", "2px"),
    (82, "bottom", "3px"),
    (83, "left", "4px"),
    (90, "margin-top", "1px"),
    (91, "margin-right", "2px"),
    (92, "margin-bottom", "3px"),
    (93, "margin-left", "4px"),
    (100, "padding-top", "1px"),
    (101, "padding-right", "2px"),
    (102, "padding-bottom", "3px"),
    (103, "padding-left", "4px"),
    (110, "border-top-width", "1px"),
    (111, "border-right-width", "2px"),
    (112, "border-bottom-width", "3px"),
    (113, "border-left-width", "4px"),
    (120, "border-top-color", "red"),
    (121, "border-right-color", "green"),
    (122, "border-bottom-color", "blue"),
    (123, "border-left-color", "white"),
    (130, "border-top-left-radius", "1px"),
    (131, "border-top-right-radius", "2px"),
    (132, "border-bottom-right-radius", "3px"),
    (133, "border-bottom-left-radius", "4px"),
    (140, "border-image-source", "url(\"panel.png\")"),
    (141, "border-image-slice", "10 fill"),
    (142, "border-image-width", "4px"),
    (143, "border-image-repeat", "stretch"),
    (150, "background-color", "blue"),
    (151, "background-image", "url(\"bg.png\")"),
    (152, "background-size", "cover"),
    (153, "background-position", "center"),
    (154, "background-repeat", "no-repeat"),
    (170, "color", "red"),
    (171, "font-family", "\"Roboto\""),
    (172, "font-size", "12px"),
    (173, "font-weight", "bold"),
    (174, "line-height", "1.5"),
    (175, "text-align", "center"),
    (190, "opacity", "0.5"),
    (191, "box-shadow", "0 2px 4px red"),
    (192, "transition", "opacity 0.2s ease"),
];

#[test]
fn longhand_ids_are_pinned_so_inserting_a_property_renumbers_nothing() {
    let declared: Vec<(u32, &str)> = LONGHANDS
        .iter()
        .map(|(id, name)| (id.get(), *name))
        .collect();
    let pinned: Vec<(u32, &str)> = PINNED.iter().map(|(id, name, _)| (*id, *name)).collect();
    assert_eq!(declared, pinned);
}

#[test]
fn longhand_ids_and_names_are_unique_and_never_zero() {
    let ids: BTreeSet<u32> = LONGHANDS.iter().map(|(id, _)| id.get()).collect();
    let names: BTreeSet<&str> = LONGHANDS.iter().map(|(_, name)| *name).collect();
    assert_eq!(ids.len(), LONGHANDS.len(), "duplicate property id");
    assert_eq!(names.len(), LONGHANDS.len(), "duplicate property name");
    assert!(
        LONGHANDS.iter().all(|(id, _)| !id.is_zero()),
        "zero is reserved for 'no property'"
    );
}

#[test]
fn longhand_ids_are_explicit_not_declaration_positions() {
    // Reserved ranges keep spare numbers in every group, so an identifier can
    // never coincide with its position in the table for the whole list.
    let positional = LONGHANDS
        .iter()
        .enumerate()
        .all(|(index, (id, _))| id.get() as usize == index || id.get() as usize == index + 1);
    assert!(!positional, "identifiers must not follow declaration order");

    let highest = LONGHANDS.last().expect("table is not empty").0.get() as usize;
    assert!(
        highest > LONGHANDS.len(),
        "reserved ranges must leave room for future longhands"
    );
}

#[test]
fn every_longhand_name_parses_back_to_its_own_identifier() {
    for (id, name, value) in PINNED {
        let declarations = parse_inline_declaration(name, value);
        assert_eq!(
            declarations.len(),
            1,
            "`{name}: {value}` must produce exactly one longhand"
        );
        assert_eq!(
            declarations[0].property.id().get(),
            *id,
            "`{name}` parsed into the wrong identifier"
        );
        assert_eq!(longhand_id(name), Some(UiPropertyId::new(*id)));
        assert_eq!(longhand_css_name(UiPropertyId::new(*id)), Some(*name));
    }
}

#[test]
fn shorthands_have_no_identifier_and_are_not_longhands() {
    for name in shorthand_css_names() {
        assert!(is_shorthand(name), "`{name}` must be a shorthand");
        assert_eq!(
            longhand_id(name),
            None,
            "shorthand `{name}` must not receive an identifier"
        );
    }
    for (_, name) in LONGHANDS {
        assert!(
            !is_shorthand(name),
            "longhand `{name}` must not also be a shorthand"
        );
    }
}

#[test]
fn unknown_names_have_no_identifier() {
    assert_eq!(longhand_id("wiggle"), None);
    assert!(!is_shorthand("wiggle"));
    assert_eq!(longhand_css_name(UiPropertyId::ZERO), None);
    assert_eq!(longhand_css_name(UiPropertyId::new(u32::MAX)), None);
}
