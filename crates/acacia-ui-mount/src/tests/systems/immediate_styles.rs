#[test]
fn immediate_runtime_values_override_css_samples_and_compositor_until_restored() {
    use acacia_ui_api::{UiPropertyValue, UiPropertyValueData};
    let mut state = fading_canvas(
        "@keyframes fade { from { opacity: 0; width: 10px; } to { opacity: 1; width: 30px; } }",
    );
    mount_at(&mut state, &declaring("fade", 1.), 0.);
    let element = state.identify(0);
    let opacity = acacia_ui_style::longhand_id("opacity").unwrap();
    let _lease = state.reserve_style(element, opacity).unwrap();
    assert_eq!(
        opacity_at(&mut state, 0.25),
        0.25,
        "reservation does not claim the property"
    );
    let original = state.capture_style(element, opacity).unwrap();
    state
        .write_style_now(
            element,
            opacity,
            &UiPropertyValue::new(UiPropertyValueData::Number(0.8)),
        )
        .unwrap();
    assert!(
        state.compositor_opacity.is_empty(),
        "a stale opacity multiplier must not survive"
    );
    assert_eq!(opacity_at(&mut state, 0.5), 0.8);
    assert!(state.compositor_opacity.is_empty());
    assert_eq!(
        state.style(0).width,
        acacia_ui_style::LengthPercentageAuto::Px(20.)
    );
    state.restore_style(element, &original).unwrap();
    assert_eq!(state.style(0).opacity, 0.25);
    assert_eq!(
        opacity_at(&mut state, 0.75),
        0.75,
        "restoration returns ownership without restarting the CSS clock"
    );
    assert_eq!(state.compositor_opacity.get(&0), Some(&0.75));
}

#[test]
fn ordinary_style_write_and_clear_return_an_immediate_property_to_css() {
    use acacia_ui_api::{UiPropertyValue, UiPropertyValueData};
    let mut state = fading_canvas(FADE);
    mount_at(&mut state, &declaring("fade", 1.), 0.);
    let element = state.identify(0);
    let opacity = acacia_ui_style::longhand_id("opacity").unwrap();
    let value = UiPropertyValue::new(UiPropertyValueData::Number(0.8));
    state.write_style_now(element, opacity, &value).unwrap();
    let immediate = state.capture_style(element, opacity).unwrap();
    assert!(
        state.write_style_at(0, opacity, &value, &[]).unwrap(),
        "equal values still change ownership"
    );
    assert_eq!(opacity_at(&mut state, 0.25), 0.25);
    state.restore_style(element, &immediate).unwrap();
    assert_eq!(
        opacity_at(&mut state, 0.5),
        0.8,
        "restoring an immediate override restores its precedence"
    );
    state.clear_style_at(0, opacity).unwrap();
    assert_eq!(opacity_at(&mut state, 0.75), 0.75);
}

#[test]
fn immediate_style_does_not_start_or_sample_css_transitions() {
    use acacia_ui_api::{UiPropertyValue, UiPropertyValueData};
    let document = crate::test_support::document(
        "<div id='box' style='opacity: 1; transition: opacity 1s linear'></div>",
    );
    let mut state = build_test_state(&document, None);
    let element = state.element_handle("box").unwrap();
    let index = state.resolve(element).unwrap();
    let opacity = acacia_ui_style::longhand_id("opacity").unwrap();
    resolve_styles_for_canvas(&mut state, acacia_ui_style::MediaEnvironment::default(), 0.);
    state.transitions.clear();
    state
        .write_style_now(
            element,
            opacity,
            &UiPropertyValue::new(UiPropertyValueData::Number(0.8)),
        )
        .unwrap();
    resolve_styles_for_canvas(
        &mut state,
        acacia_ui_style::MediaEnvironment::default(),
        0.25,
    );
    assert!(state.transitions.is_empty());
    state.transitions.insert(
        index,
        vec![running(
            "opacity",
            acacia_value::Value::Float(1.),
            acacia_value::Value::Float(0.),
            0.,
        )],
    );
    let mut scratch = Vec::new();
    tick_transitions_for_canvas(&mut state, 0.5, &mut scratch);
    assert_eq!(state.style(index).opacity, 0.8);
    assert!(state.compositor_opacity.is_empty());
    tick_transitions_for_canvas(&mut state, 2., &mut scratch);
    assert_eq!(state.style(index).opacity, 0.8);
    assert!(
        state.transitions.is_empty(),
        "suppressed transitions still retire"
    );
}

#[test]
fn immediate_material_property_suppresses_and_retires_css_transitions() {
    use acacia_ui_core::transition::{Segment, TransitionState};
    use acacia_ui_style::AnimationTarget;
    let document = crate::test_support::document(
        "<div id='box' style='material-mix: 1; transition: material-mix 1s linear'></div>",
    );
    let mut state = build_test_state(&document, None);
    let element = state.element_handle("box").unwrap();
    let index = state.resolve(element).unwrap();
    resolve_styles_for_canvas(&mut state, acacia_ui_style::MediaEnvironment::default(), 0.);
    state.transitions.clear();
    let _lease = state.reserve_material_property(element, "mix").unwrap();
    state
        .write_material_property_now(element, "mix", acacia_value::Value::Float(0.4))
        .unwrap();
    resolve_styles_for_canvas(&mut state, acacia_ui_style::MediaEnvironment::default(), 0.25);
    assert!(state.transitions.is_empty());
    state.transitions.insert(
        index,
        vec![TransitionState::new(
            Segment {
                target: AnimationTarget::MaterialProperty("mix".to_owned()),
                start: acacia_value::Value::Float(1.),
                end: acacia_value::Value::Float(0.),
                duration_secs: 1.,
                timing: acacia_curve::Ease::Linear,
            },
            0.,
            0.,
        )],
    );
    let mut scratch = Vec::new();
    tick_transitions_for_canvas(&mut state, 0.5, &mut scratch);
    assert_eq!(
        state.style(index).material_properties.get("mix"),
        Some(&acacia_value::Value::Float(0.4))
    );
    tick_transitions_for_canvas(&mut state, 2., &mut scratch);
    assert!(state.transitions.is_empty());
}
