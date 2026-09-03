use acacia_ui_style::{Color, CssProperty, LengthPercentageAuto, Sides, Transition};

use super::*;

/// The `transition` list an author would have written.
fn declared(value: &str) -> Vec<Transition> {
    let declarations = acacia_ui_style::presentation_declarations("transition", value)
        .expect("`transition` takes this value");
    let [declaration] = declarations.as_slice() else {
        panic!("`transition: {value}` must write one declaration");
    };
    match declaration
        .value
        .compute(
            &acacia_ui_style::CustomProperties::default(),
            &acacia_ui_style::units::Context::default(),
        )
        .expect("a transition list")
        .value
        .into_owned()
    {
        CssProperty::Transition(entries) => entries,
        other => panic!("`transition: {value}` parsed into {other:?}"),
    }
}

/// The identifier of one canonical longhand, by CSS name.
fn longhand(css_name: &str) -> UiPropertyId {
    acacia_ui_style::longhand_id(css_name).expect("test names a canonical longhand")
}

fn red() -> Color {
    Color {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    }
}

// -- Easing tests -------------------------------------------------------

#[test]
fn linear_easing_identity() {
    assert!((apply_easing(TimingFunction::Linear, 0.0)).abs() < 1e-6);
    assert!((apply_easing(TimingFunction::Linear, 0.5) - 0.5).abs() < 1e-6);
    assert!((apply_easing(TimingFunction::Linear, 1.0) - 1.0).abs() < 1e-6);
}

#[test]
fn ease_endpoints() {
    assert!((apply_easing(TimingFunction::Ease, 0.0)).abs() < 1e-6);
    assert!((apply_easing(TimingFunction::Ease, 1.0) - 1.0).abs() < 1e-6);
}

#[test]
fn ease_in_endpoints() {
    assert!((apply_easing(TimingFunction::EaseIn, 0.0)).abs() < 1e-6);
    assert!((apply_easing(TimingFunction::EaseIn, 1.0) - 1.0).abs() < 1e-6);
}

#[test]
fn ease_out_endpoints() {
    assert!((apply_easing(TimingFunction::EaseOut, 0.0)).abs() < 1e-6);
    assert!((apply_easing(TimingFunction::EaseOut, 1.0) - 1.0).abs() < 1e-6);
}

#[test]
fn ease_in_out_endpoints() {
    assert!((apply_easing(TimingFunction::EaseInOut, 0.0)).abs() < 1e-6);
    assert!((apply_easing(TimingFunction::EaseInOut, 1.0) - 1.0).abs() < 1e-6);
}

#[test]
fn ease_in_out_midpoint_near_half() {
    // EaseInOut is symmetric, so at t=0.5 the output should be ~0.5
    let mid = apply_easing(TimingFunction::EaseInOut, 0.5);
    assert!((mid - 0.5).abs() < 0.05, "EaseInOut(0.5) = {mid}");
}

#[test]
fn ease_monotonically_increasing() {
    let mut prev = 0.0;
    for i in 1..=100 {
        let t = i as f32 / 100.0;
        let v = apply_easing(TimingFunction::Ease, t);
        assert!(v >= prev - 1e-6, "Ease not monotone at t={t}: {v} < {prev}");
        prev = v;
    }
}

// -- Float interpolation ------------------------------------------------

#[test]
fn interpolate_float() {
    let a = AnimatableValue::Float(0.0);
    let b = AnimatableValue::Float(10.0);
    match interpolate(&a, &b, 0.0) {
        AnimatableValue::Float(v) => assert!((v).abs() < 1e-6),
        _ => panic!("expected Float"),
    }
    match interpolate(&a, &b, 0.5) {
        AnimatableValue::Float(v) => assert!((v - 5.0).abs() < 1e-6),
        _ => panic!("expected Float"),
    }
    match interpolate(&a, &b, 1.0) {
        AnimatableValue::Float(v) => assert!((v - 10.0).abs() < 1e-6),
        _ => panic!("expected Float"),
    }
}

// -- Color interpolation ------------------------------------------------

#[test]
fn interpolate_color() {
    let a = AnimatableValue::Color(Color {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    });
    let b = AnimatableValue::Color(Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    });
    match interpolate(&a, &b, 0.5) {
        AnimatableValue::Color(c) => {
            assert!((c.r - 0.5).abs() < 1e-6);
            assert!((c.g - 0.5).abs() < 1e-6);
            assert!((c.b - 0.5).abs() < 1e-6);
            assert!((c.a - 1.0).abs() < 1e-6);
        }
        _ => panic!("expected Color"),
    }
}

// -- Starting transitions -----------------------------------------------

#[test]
fn a_declared_transition_starts_when_its_own_property_changes() {
    let old = ComputedStyle::default();
    let new = ComputedStyle {
        opacity: 0.5,
        transition: declared("opacity 0.2s"),
        ..Default::default()
    };
    let mut active = Vec::new();
    detect_transitions(&old, &new, &mut active, 1.0);

    assert_eq!(active.len(), 1);
    assert_eq!(active[0].property, longhand("opacity"));
    assert_eq!(active[0].start_value, AnimatableValue::Float(1.0));
    assert_eq!(active[0].end_value, AnimatableValue::Float(0.5));
    assert_eq!(active[0].duration_secs, 0.2);
    assert_eq!(active[0].start_time_secs, 1.0);
}

#[test]
fn a_change_nothing_declared_a_transition_for_starts_nothing() {
    let old = ComputedStyle::default();
    let undeclared = ComputedStyle {
        opacity: 0.5,
        ..Default::default()
    };
    let other_property = ComputedStyle {
        opacity: 0.5,
        transition: declared("color 0.2s"),
        ..Default::default()
    };
    let no_duration = ComputedStyle {
        opacity: 0.5,
        transition: declared("opacity 0s"),
        ..Default::default()
    };
    let none = ComputedStyle {
        opacity: 0.5,
        transition: declared("none"),
        ..Default::default()
    };
    for new in [undeclared, other_property, no_duration, none] {
        let mut active = Vec::new();
        detect_transitions(&old, &new, &mut active, 0.0);
        assert!(active.is_empty(), "nothing asked for this transition");
    }
}

/// A shorthand names every longhand it writes, so `transition: border-color`
/// animates all four edges.
#[test]
fn a_shorthand_transitions_every_longhand_it_writes() {
    let old = ComputedStyle::default();
    let new = ComputedStyle {
        border_color: Sides::all(red()),
        transition: declared("border-color 0.2s"),
        ..Default::default()
    };
    let mut active = Vec::new();
    detect_transitions(&old, &new, &mut active, 0.0);

    let animated: Vec<UiPropertyId> = active.iter().map(|ts| ts.property).collect();
    assert_eq!(
        animated,
        acacia_ui_style::shorthand_longhands("border-color")
    );
}

#[test]
fn all_transitions_every_interpolating_property_that_changed() {
    let old = ComputedStyle::default();
    let new = ComputedStyle {
        opacity: 0.5,
        color: red(),
        transition: declared("all 0.2s"),
        ..Default::default()
    };
    let mut active = Vec::new();
    detect_transitions(&old, &new, &mut active, 0.0);

    let animated: Vec<UiPropertyId> = active.iter().map(|ts| ts.property).collect();
    assert_eq!(animated, [longhand("color"), longhand("opacity")]);
}

/// `auto` has no pixel value this frame, so there is nothing to move from.
#[test]
fn a_value_with_no_pixel_form_starts_no_transition() {
    let old = ComputedStyle::default();
    let new = ComputedStyle {
        width: LengthPercentageAuto::Px(100.0),
        transition: declared("width 1s"),
        ..Default::default()
    };
    let mut active = Vec::new();
    detect_transitions(&old, &new, &mut active, 0.0);
    assert!(active.is_empty(), "`auto` cannot be interpolated");

    let sized = ComputedStyle {
        width: LengthPercentageAuto::Px(50.0),
        ..Default::default()
    };
    detect_transitions(&sized, &new, &mut active, 0.0);
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].start_value, AnimatableValue::Float(50.0));
    assert_eq!(active[0].end_value, AnimatableValue::Float(100.0));
}

#[test]
fn reversing_a_transition_starts_from_the_value_on_screen() {
    let mut active = vec![TransitionState {
        property: longhand("opacity"),
        start_value: AnimatableValue::Float(0.0),
        end_value: AnimatableValue::Float(1.0),
        start_time_secs: 0.0,
        duration_secs: 1.0,
        timing_function: TimingFunction::Linear,
    }];
    let old = ComputedStyle::default();
    let new = ComputedStyle {
        opacity: 0.0,
        transition: declared("opacity 1s linear"),
        ..Default::default()
    };

    // Half a second into a linear fade in, the value on screen is 0.5.
    detect_transitions(&old, &new, &mut active, 0.5);

    assert_eq!(active.len(), 1, "the reversed transition replaces the old");
    assert_eq!(active[0].start_value, AnimatableValue::Float(0.5));
    assert_eq!(active[0].end_value, AnimatableValue::Float(0.0));
    assert_eq!(active[0].start_time_secs, 0.5);
}
