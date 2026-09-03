use std::sync::Arc;

use super::*;
use crate::document::UIDocument;
use crate::dom::DomTree;

/// Mount a document holding one control, so the readers can be asked what that
/// control says. The control is the root's only child, at index 1.
fn mounted(tag: &str, attributes: &[(&str, &str)]) -> MountedUiInstance {
    let mut dom = DomTree::new();
    let control = dom.add_node(dom.root, tag);
    for (name, value) in attributes {
        dom.nodes[control as usize]
            .attributes
            .push(((*name).to_owned(), (*value).to_owned()));
    }
    MountedUiInstance::new(Arc::new(UIDocument::new(dom, Vec::new())), None)
}

/// The index every `mounted` document gives its control.
const CONTROL: u32 = 1;

#[test]
fn control_kind_classifies_by_tag() {
    for (tag, kind) in [
        ("button", Some(ControlKind::Button)),
        ("toggle", Some(ControlKind::Toggle)),
        ("slider", Some(ControlKind::Slider)),
        ("input", Some(ControlKind::TextInput)),
        ("div", None),
    ] {
        let state = mounted(tag, &[]);
        assert_eq!(control_kind(state.view(), CONTROL), kind, "<{tag}>");
    }
}

#[test]
fn is_checked_treats_present_non_false_as_on() {
    assert!(!mounted("toggle", &[]).is_checked(CONTROL));
    assert!(mounted("toggle", &[("checked", "true")]).is_checked(CONTROL));
    assert!(mounted("toggle", &[("checked", "checked")]).is_checked(CONTROL));
    assert!(!mounted("toggle", &[("checked", "false")]).is_checked(CONTROL));
}

/// A toggle the instance wrote reads as toggled while the document it mounted
/// keeps saying what the author wrote.
#[test]
fn a_written_checked_value_shadows_the_authored_one() {
    let mut state = mounted("toggle", &[("checked", "false")]);
    assert!(state.set_value_at(CONTROL, "checked", "true"));
    assert!(state.is_checked(CONTROL));
    assert_eq!(
        state.dom().node(CONTROL).attribute("checked"),
        Some("false"),
        "the authored attribute is never rewritten"
    );
}

#[test]
fn slider_range_defaults_to_unit_interval() {
    let state = mounted("slider", &[]);
    assert_eq!(slider_range(state.view(), CONTROL), (0.0, 1.0));
}

#[test]
fn slider_value_clamps_into_range() {
    let mut state = mounted("slider", &[("min", "10"), ("max", "20"), ("value", "100")]);
    assert_eq!(slider_value(state.view(), CONTROL), 20.0);
    state.set_value_at(CONTROL, "value", "-5");
    assert_eq!(slider_value(state.view(), CONTROL), 10.0);
    state.set_value_at(CONTROL, "value", "15");
    assert!((slider_fraction(state.view(), CONTROL) - 0.5).abs() < 1e-6);
}

#[test]
fn slider_fraction_is_zero_for_degenerate_range() {
    let state = mounted("slider", &[("min", "5"), ("max", "5")]);
    assert_eq!(slider_fraction(state.view(), CONTROL), 0.0);
}

#[test]
fn slider_rejects_non_finite_numeric_attributes() {
    let state = mounted(
        "slider",
        &[("min", "NaN"), ("max", "inf"), ("value", "-inf")],
    );

    assert_eq!(slider_range(state.view(), CONTROL), (0.0, 1.0));
    assert_eq!(slider_value(state.view(), CONTROL), 0.0);
    assert_eq!(slider_fraction(state.view(), CONTROL), 0.0);
}

#[test]
fn slider_math_stays_finite_when_f32_range_span_overflows() {
    let min = -3.4e38_f32;
    let max = 3.4e38_f32;
    let state = mounted(
        "slider",
        &[
            ("min", &min.to_string()),
            ("max", &max.to_string()),
            ("value", "0"),
        ],
    );

    assert!((slider_fraction(state.view(), CONTROL) - 0.5).abs() < 1e-6);
    assert!(acacia_ui_controls::value_at_fraction(min, max, 0.25).is_finite());
    assert_eq!(acacia_ui_controls::value_at_fraction(min, max, 0.0), min);
    assert_eq!(acacia_ui_controls::value_at_fraction(min, max, 1.0), max);
}

#[test]
fn caret_offset_x_is_zero_without_glyphs() {
    assert_eq!(caret_offset_x(None, "", 0), 0.0);
    assert_eq!(caret_offset_x(None, "hello", 5), 0.0);
}
