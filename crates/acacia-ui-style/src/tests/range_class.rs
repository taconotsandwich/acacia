//! What a text range class resolves to, and the classes a range refuses.

use super::*;
use crate::parse_stylesheet;
use acacia_core::Color;
use acacia_text::{TextDecorationLine, TextDecorationStyle, TextDecorationThickness};

const fn rgb(r: f32, g: f32, b: f32) -> Color {
    Color { r, g, b, a: 1.0 }
}

fn resolve(css: &str, class: &str) -> Result<RangeClass, RangeClassError> {
    resolve_range_class(&[parse_stylesheet(css).expect("the sheet parses")], class)
}

#[test]
fn a_class_takes_colour_weight_and_decoration_from_its_rule() {
    let class = resolve(
        ".keyword { color: #ff0000; font-weight: 700; \
         text-decoration: underline wavy #00ff00; text-decoration-thickness: 2px; }",
        "keyword",
    )
    .unwrap();
    assert_eq!(class.color, Some(rgb(1.0, 0.0, 0.0)));
    assert_eq!(class.font_weight, Some(700));
    assert_eq!(
        class.text_decoration_line,
        Some(TextDecorationLine {
            underline: true,
            ..TextDecorationLine::NONE
        })
    );
    assert_eq!(class.text_decoration_color, Some(rgb(0.0, 1.0, 0.0)));
    assert_eq!(class.text_decoration_style, Some(TextDecorationStyle::Wavy));
    assert_eq!(class.text_decoration_thickness, Some(TextDecorationThickness::Px(2.0)));
}

#[test]
fn what_no_rule_declares_stays_unset() {
    let class = resolve(".string { color: #00ff00; }", "string").unwrap();
    assert_eq!(
        class,
        RangeClass {
            color: Some(rgb(0.0, 1.0, 0.0)),
            ..RangeClass::default()
        }
    );
}

#[test]
fn later_rules_win_and_other_selectors_are_ignored() {
    let class = resolve(
        ".kw { color: #ff0000; font-weight: 700; } \
         p .kw { font-size: 40px; } .kw:hover { padding: 4px; } \
         @media (min-width: 1px) { .kw { margin: 2px; } } \
         .other, .kw { color: #0000ff; }",
        "kw",
    )
    .unwrap();
    assert_eq!(class.color, Some(rgb(0.0, 0.0, 1.0)));
    assert_eq!(class.font_weight, Some(700));
}

#[test]
fn a_class_no_bare_rule_selects_is_unknown() {
    assert_eq!(
        resolve("p.kw { color: #ff0000; }", "kw"),
        Err(RangeClassError::Unknown("kw".to_owned()))
    );
}

#[test]
fn a_class_that_sets_anything_else_is_refused() {
    assert_eq!(
        resolve(".kw { color: #ff0000; padding: 2px; }", "kw"),
        Err(RangeClassError::UnsupportedProperty {
            class: "kw".to_owned(),
            property: "padding".to_owned(),
        })
    );
    assert!(matches!(
        resolve(".kw { font-size: 20px; }", "kw"),
        Err(RangeClassError::UnsupportedProperty { .. })
    ));
    assert!(matches!(
        resolve(".kw { --accent: red; }", "kw"),
        Err(RangeClassError::UnsupportedProperty { .. })
    ));
}

#[test]
fn each_refusal_names_the_class_and_the_property_it_stopped_at() {
    let unknown = RangeClassError::Unknown("kw".to_owned()).to_string();
    assert!(unknown.contains("`.kw`"), "{unknown}");

    let refused = RangeClassError::UnsupportedProperty {
        class: "kw".to_owned(),
        property: "padding".to_owned(),
    }
    .to_string();
    assert!(refused.contains("`.kw`") && refused.contains("`padding`"), "{refused}");

    let deferred = RangeClassError::Deferred {
        class: "kw".to_owned(),
        property: "color".to_owned(),
    }
    .to_string();
    assert!(deferred.contains("`.kw`") && deferred.contains("`color`"), "{deferred}");
    assert_ne!(refused, deferred, "a refused property and a deferred value read apart");
}

#[test]
fn a_value_only_an_element_resolves_is_refused() {
    assert_eq!(
        resolve(".kw { color: var(--accent); }", "kw"),
        Err(RangeClassError::Deferred {
            class: "kw".to_owned(),
            property: "color".to_owned(),
        })
    );
}
