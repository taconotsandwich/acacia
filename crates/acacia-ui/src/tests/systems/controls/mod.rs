use super::*;
use crate::dom::DomNode;

fn toggle(checked: Option<&str>) -> DomNode {
    let mut node = DomNode::new("toggle");
    if let Some(value) = checked {
        node.set_attribute("checked", value);
    }
    node
}

#[test]
fn control_kind_classifies_by_tag() {
    assert_eq!(
        control_kind(&DomNode::new("button")),
        Some(ControlKind::Button)
    );
    assert_eq!(
        control_kind(&DomNode::new("toggle")),
        Some(ControlKind::Toggle)
    );
    assert_eq!(
        control_kind(&DomNode::new("slider")),
        Some(ControlKind::Slider)
    );
    assert_eq!(
        control_kind(&DomNode::new("input")),
        Some(ControlKind::TextInput)
    );
    assert_eq!(control_kind(&DomNode::new("div")), None);
}

#[test]
fn is_checked_treats_present_non_false_as_on() {
    assert!(!toggle(None).is_checked());
    assert!(toggle(Some("true")).is_checked());
    assert!(toggle(Some("checked")).is_checked());
    assert!(!toggle(Some("false")).is_checked());
}

#[test]
fn slider_range_defaults_to_unit_interval() {
    assert_eq!(slider_range(&DomNode::new("slider")), (0.0, 1.0));
}

#[test]
fn slider_value_clamps_into_range() {
    let mut node = DomNode::new("slider");
    node.set_attribute("min", "10");
    node.set_attribute("max", "20");
    node.set_attribute("value", "100");
    assert_eq!(slider_value(&node), 20.0);
    node.set_attribute("value", "-5");
    assert_eq!(slider_value(&node), 10.0);
    node.set_attribute("value", "15");
    assert!((slider_fraction(&node) - 0.5).abs() < 1e-6);
}

#[test]
fn slider_fraction_is_zero_for_degenerate_range() {
    let mut node = DomNode::new("slider");
    node.set_attribute("min", "5");
    node.set_attribute("max", "5");
    assert_eq!(slider_fraction(&node), 0.0);
}

#[test]
fn slider_rejects_non_finite_numeric_attributes() {
    let mut node = DomNode::new("slider");
    node.set_attribute("min", "NaN");
    node.set_attribute("max", "inf");
    node.set_attribute("value", "-inf");

    assert_eq!(slider_range(&node), (0.0, 1.0));
    assert_eq!(slider_value(&node), 0.0);
    assert_eq!(slider_fraction(&node), 0.0);
}

#[test]
fn slider_math_stays_finite_when_f32_range_span_overflows() {
    let min = -3.4e38_f32;
    let max = 3.4e38_f32;
    let mut node = DomNode::new("slider");
    node.set_attribute("min", &min.to_string());
    node.set_attribute("max", &max.to_string());
    node.set_attribute("value", "0");

    assert!((slider_fraction(&node) - 0.5).abs() < 1e-6);
    assert!(acacia_ui_controls::value_at_fraction(min, max, 0.25).is_finite());
    assert_eq!(acacia_ui_controls::value_at_fraction(min, max, 0.0), min);
    assert_eq!(acacia_ui_controls::value_at_fraction(min, max, 1.0), max);
}

#[test]
fn caret_offset_x_is_zero_without_glyphs() {
    assert_eq!(caret_offset_x(None, "", 0), 0.0);
    assert_eq!(caret_offset_x(None, "hello", 5), 0.0);
}
