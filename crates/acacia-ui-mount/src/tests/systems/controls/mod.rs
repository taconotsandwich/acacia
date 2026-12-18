use super::*;

mod color_inputs;
mod date_inputs;
mod field_lines;
mod file_inputs;
mod forms;
mod radio_groups;

#[test]
fn control_kind_classifies_by_tag() {
    for (tag, attrs, kind) in [
        ("button", &[][..], Some(ControlKind::Button)),
        ("input", &[("type", "checkbox")][..], Some(ControlKind::Toggle)),
        ("input", &[("type", "radio")][..], Some(ControlKind::Radio)),
        ("input", &[("type", "range")][..], Some(ControlKind::Slider)),
        ("input", &[][..], Some(ControlKind::TextInput)),
        ("input", &[("type", "hidden")][..], None),
        ("input", &[("type", "Hidden")][..], None),
        ("input", &[("type", "button")][..], Some(ControlKind::Button)),
        ("input", &[("type", "submit")][..], Some(ControlKind::Button)),
        ("input", &[("type", "RESET")][..], Some(ControlKind::Button)),
        ("textarea", &[][..], Some(ControlKind::TextInput)),
        // A fieldset arranges radios and a bar only reports; nothing presses
        // either, so neither is a control the input path drives.
        ("fieldset", &[][..], None),
        ("progress", &[][..], None),
        ("div", &[][..], None),
    ] {
        let state = mounted(tag, attrs);
        assert_eq!(control_kind(state.view(), CONTROL), kind, "<{tag}>");
    }
}

/// An `<input>` button shows its `value` as its own run, a submit or reset
/// button with none shows the label HTML gives it (§4.10.5.1.18 and
/// §4.10.5.1.20), and a `value` written at runtime relabels it.
#[test]
fn an_input_button_shows_its_value_or_its_default_label() {
    for (attrs, label) in [
        (&[("type", "submit")][..], Some("Submit")),
        (&[("type", "reset")][..], Some("Reset")),
        (&[("type", "button")][..], None),
        (&[("type", "submit"), ("value", "Send")][..], Some("Send")),
        (&[("type", "reset"), ("value", "")][..], None),
        (&[("value", "typed")][..], None),
    ] {
        let state = mounted("input", attrs);
        assert_eq!(state.view().text(CONTROL), label, "{attrs:?}");
        assert_eq!(
            crate::systems::controls::input_button_label(state.view(), CONTROL),
            label,
            "{attrs:?}"
        );
    }
    let mut state = mounted("input", &[("type", "button")]);
    assert!(state.live_node_mut(CONTROL).unwrap().set_value("value", "Go"));
    assert_eq!(state.view().text(CONTROL), Some("Go"));
    assert_eq!(mounted("div", &[("value", "x")]).view().text(CONTROL), None);
}

/// A hidden input is no labelable element, so a label naming it labels
/// nothing (HTML §4.10.2).
#[test]
fn a_label_labels_no_hidden_input() {
    let html = concat!(
        r#"<!DOCTYPE html><html><body><label id="a" for="h">A</label><input id="h" type="hidden">"#,
        r#"<label id="b" for="s">B</label><input id="s" type="submit"></body></html>"#,
    );
    let state = crate::MountedUIInstance::new(std::sync::Arc::new(crate::test_support::document(html)), None);
    let id = |name: &str| state.find_authored_node(name).expect(name);
    assert_eq!(label::labeled_control(state.view(), id("a")), None);
    assert_eq!(label::labeled_control(state.view(), id("b")), Some(id("s")));
}

#[test]
fn is_checked_treats_present_non_false_as_on() {
    assert!(!mounted("input", &[("type", "checkbox")]).is_checked(CONTROL));
    assert!(mounted("input", &[("type", "checkbox"), ("checked", "true")]).is_checked(CONTROL));
    assert!(mounted("input", &[("type", "checkbox"), ("checked", "checked")]).is_checked(CONTROL));
    assert!(!mounted("input", &[("type", "checkbox"), ("checked", "false")]).is_checked(CONTROL));
}

/// A checkbox the instance wrote reads as checked while the document it
/// mounted keeps saying what the author wrote.
#[test]
fn a_written_checked_value_shadows_the_authored_one() {
    let mut state = mounted("input", &[("type", "checkbox"), ("checked", "false")]);
    assert!(state.live_node_mut(CONTROL).unwrap().set_value("checked", "true"));
    assert!(state.is_checked(CONTROL));
    assert_eq!(
        state.dom().node(CONTROL).attribute("checked"),
        Some("false"),
        "the authored attribute is never rewritten"
    );
}

#[test]
fn a_range_input_defaults_to_zero_through_hundred_at_midpoint() {
    let state = mounted("input", &[("type", "range")]);
    assert_eq!(control_range(state.view(), CONTROL), (0.0, 100.0));
    assert_eq!(control_value(state.view(), CONTROL), 50.0);
}

/// A number field that names no bounds keeps any finite value, below zero as
/// well as above it.
#[test]
fn a_number_field_without_bounds_keeps_a_value_below_zero() {
    let state = mounted("input", &[("type", "number"), ("value", "-5")]);
    assert_eq!(control_range(state.view(), CONTROL), (-f32::MAX, f32::MAX));
    assert_eq!(control_value(state.view(), CONTROL), -5.0);
}

/// HTML §4.10.5.1.13: a range input steps by 1 unless `step` says
/// otherwise, `step="any"` allows every value, and the value lands on the
/// nearest step from `min` that is not past `max`, the larger of two equally
/// near; its default, the midpoint, lands there too.
#[test]
fn a_range_input_value_lands_on_its_step() {
    for (attrs, value) in [
        (&[("min", "0"), ("max", "5")][..], 3.0),
        (&[("min", "0"), ("max", "5"), ("value", "2.4")][..], 2.0),
        (&[("min", "0"), ("max", "5"), ("step", "any")][..], 2.5),
        (&[("min", "0"), ("max", "5"), ("step", "-1"), ("value", "1.5")][..], 2.0),
        (&[("min", "1"), ("max", "10"), ("step", "3"), ("value", "10")][..], 10.0),
        (&[("min", "0"), ("max", "10"), ("step", "3"), ("value", "10")][..], 9.0),
        (
            &[("min", "0"), ("max", "1"), ("step", "0.25"), ("value", "0.6")][..],
            0.5,
        ),
    ] {
        let mut all = vec![("type", "range")];
        all.extend_from_slice(attrs);
        let state = mounted("input", &all);
        assert_eq!(control_value(state.view(), CONTROL), value, "{attrs:?}");
    }
    let mut state = mounted(
        "input",
        &[("type", "range"), ("min", "0"), ("max", "10"), ("step", "3")],
    );
    assert_eq!(set_control_value(&mut state, CONTROL, 7.4), Some(6.0));
    assert_eq!(state.view().value(CONTROL, "value"), Some("6"));
    let mut number = mounted("input", &[("type", "number"), ("step", "3")]);
    assert_eq!(
        set_control_value(&mut number, CONTROL, 7.4),
        Some(7.4),
        "a number field is not snapped to its step"
    );
}

#[test]
fn a_control_value_clamps_into_its_range() {
    let mut state = mounted(
        "input",
        &[("type", "range"), ("min", "10"), ("max", "20"), ("value", "100")],
    );
    assert_eq!(control_value(state.view(), CONTROL), 20.0);
    state.live_node_mut(CONTROL).unwrap().set_value("value", "-5");
    assert_eq!(control_value(state.view(), CONTROL), 10.0);
    state.live_node_mut(CONTROL).unwrap().set_value("value", "15");
    assert!((slider_fraction(state.view(), CONTROL) - 0.5).abs() < 1e-6);
}

#[test]
fn slider_fraction_is_zero_for_degenerate_range() {
    let state = mounted("input", &[("type", "range"), ("min", "5"), ("max", "5")]);
    assert_eq!(slider_fraction(state.view(), CONTROL), 0.0);
}

#[test]
fn slider_rejects_non_finite_numeric_attributes() {
    let state = mounted(
        "input",
        &[("type", "range"), ("min", "NaN"), ("max", "inf"), ("value", "-inf")],
    );

    assert_eq!(control_range(state.view(), CONTROL), (0.0, 100.0));
    assert_eq!(control_value(state.view(), CONTROL), 50.0);
    assert!((slider_fraction(state.view(), CONTROL) - 0.5).abs() < 1e-6);
}

#[test]
fn slider_math_stays_finite_when_f32_range_span_overflows() {
    let min = -3.4e38_f32;
    let max = 3.4e38_f32;
    let state = mounted(
        "input",
        &[
            ("type", "range"),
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

#[test]
fn a_progress_bar_shows_the_fraction_of_its_maximum_and_ignores_min() {
    let state = mounted("progress", &[("min", "10"), ("max", "50"), ("value", "20")]);
    assert_eq!(
        progress::display(state.view(), CONTROL),
        Some(acacia_ui_controls::ProgressDisplay::Determinate(0.4))
    );
    assert!(!state.view().is_indeterminate(CONTROL));
}

#[test]
fn a_progress_bar_without_a_valid_value_is_indeterminate() {
    let missing = mounted("progress", &[("max", "10")]);
    assert_eq!(
        progress::display(missing.view(), CONTROL),
        Some(acacia_ui_controls::ProgressDisplay::Indeterminate)
    );
    assert!(
        missing.view().is_indeterminate(CONTROL),
        "a progress bar without a value matches :indeterminate"
    );

    let invalid = mounted("progress", &[("max", "10"), ("value", "not-a-number")]);
    assert_eq!(
        progress::display(invalid.view(), CONTROL),
        Some(acacia_ui_controls::ProgressDisplay::Indeterminate)
    );
    assert!(invalid.view().is_indeterminate(CONTROL));
}

#[test]
fn only_a_progress_bar_has_a_progress_display() {
    let state = mounted("input", &[("type", "range"), ("value", "0.5")]);
    assert_eq!(progress::display(state.view(), CONTROL), None);
}

#[test]
fn label_activatable_target_skips_nested_controls_and_command_elements() {
    let html = concat!(
        r#"<!DOCTYPE html><html><body>"#,
        r#"<label for="target"><span id="inside">Pick</span>"#,
        r#"<span id="cmd" command="--go">Cmd</span>"#,
        r#"<button id="nested"></button></label>"#,
        r#"<button id="target"></button><span id="outside"></span>"#,
        r#"</body></html>"#,
    );
    let state = crate::MountedUIInstance::new(std::sync::Arc::new(crate::test_support::document(html)), None);
    let view = state.view();
    let id = |name: &str| state.find_authored_node(name).expect(name);
    assert_eq!(label::activatable_target(view, id("inside")), Some(id("target")));
    assert_eq!(label::activatable_target(view, id("cmd")), None);
    assert_eq!(label::activatable_target(view, id("nested")), None);
    assert_eq!(label::activatable_target(view, id("outside")), None);
}

#[test]
fn indeterminate_checkbox_centers_its_dash_vertically() {
    let html = r#"<!DOCTYPE html><html><body><input id="mix" type="checkbox" checked="mixed"></body></html>"#;
    let (world, entity) = crate::test_support::systems::input_canvas(html, 100, 100);
    let state = crate::test_support::systems::canvas(&world, entity);
    let mix = crate::test_support::systems::node_index(&world, entity, "#mix");
    let rect = acacia_core::Rect {
        x: 0.0,
        y: 0.0,
        width: 16.0,
        height: 16.0,
    };
    let mut geo = crate::geometry_cache::NodeGeometry::default();
    let paint_state = TextInputPaintState {
        shaped: None,
        display_shaped: None,
        text: "",
        focused: false,
        caret: 0,
        caret_shown: false,
        selection: 0..0,
        composition_range: None,
        clip: None,
    };
    append_control_parts(&mut geo, state.view(), mix, &rect, &rect, paint_state, 1.0);
    assert_eq!(geo.control_rects.len(), 1);
    assert!((geo.control_rects[0].position[1] - 6.72).abs() < 1e-4);
}

use crate::test_support::systems::controls::{CONTROL, mounted};

/// A text rect the field's clip does not cut keeps the position and size it
/// was given, fractions and all; a side the clip cuts ends at the clip, and a
/// rect wholly outside it is gone.
#[test]
fn a_clip_keeps_every_edge_it_does_not_cut() {
    let rect = UIRectInstance::solid([10.3, 20.7], [33.9, 17.599955], [1.0; 4]);
    let wide = Rect::new(0.0, 0.0, 100.0, 100.0);
    let kept = clip_rect(rect, Some(&wide)).expect("inside the clip");
    assert_eq!((kept.position, kept.size), (rect.position, rect.size));

    let narrow = Rect::new(20.0, 0.0, 100.0, 100.0);
    let cut = clip_rect(rect, Some(&narrow)).expect("partly inside the clip");
    assert_eq!(cut.position, [20.0, 20.7], "cut on the left only");
    assert_eq!(cut.size[1], rect.size[1], "its height untouched");
    assert_eq!(cut.size[0], 10.3 + 33.9 - 20.0, "its right edge kept: {cut:?}");

    let beside = Rect::new(50.0, 0.0, 10.0, 100.0);
    assert!(clip_rect(rect, Some(&beside)).is_none());
}
