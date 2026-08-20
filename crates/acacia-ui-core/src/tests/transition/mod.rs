use super::*;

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

// -- Extract / apply roundtrip ------------------------------------------

#[test]
fn extract_apply_roundtrip_opacity() {
    let style = ComputedStyle {
        opacity: 0.42,
        ..Default::default()
    };
    let val = extract_animatable(&style, "opacity").unwrap();
    assert_eq!(val, AnimatableValue::Float(0.42));

    let mut style2 = ComputedStyle::default();
    apply_animatable(&mut style2, "opacity", &val);
    assert!((style2.opacity - 0.42).abs() < 1e-6);
}

#[test]
fn extract_apply_roundtrip_color() {
    let mut style = ComputedStyle::default();
    let red = Color {
        r: 1.0,
        g: 0.0,
        b: 0.0,
        a: 1.0,
    };
    style.color = red;
    let val = extract_animatable(&style, "color").unwrap();
    assert_eq!(val, AnimatableValue::Color(red));

    let mut style2 = ComputedStyle::default();
    apply_animatable(&mut style2, "color", &val);
    assert_eq!(style2.color, red);
}

#[test]
fn extract_apply_roundtrip_background_color() {
    let mut style = ComputedStyle::default();
    let green = Color {
        r: 0.0,
        g: 1.0,
        b: 0.0,
        a: 0.8,
    };
    style.background_color = green;
    let val = extract_animatable(&style, "background-color").unwrap();
    assert_eq!(val, AnimatableValue::Color(green));

    let mut style2 = ComputedStyle::default();
    apply_animatable(&mut style2, "background-color", &val);
    assert_eq!(style2.background_color, green);
}

#[test]
fn extract_apply_roundtrip_font_size() {
    let style = ComputedStyle {
        font_size: 24.0,
        ..Default::default()
    };
    let val = extract_animatable(&style, "font-size").unwrap();
    assert_eq!(val, AnimatableValue::Float(24.0));

    let mut style2 = ComputedStyle::default();
    apply_animatable(&mut style2, "font-size", &val);
    assert!((style2.font_size - 24.0).abs() < 1e-6);
}

#[test]
fn extract_returns_none_for_unknown() {
    let style = ComputedStyle::default();
    assert!(extract_animatable(&style, "z-index").is_none());
}

#[test]
fn extract_width_auto_returns_none() {
    let style = ComputedStyle::default();
    // Default width is Auto which can't be interpolated
    assert!(extract_animatable(&style, "width").is_none());
}

#[test]
fn extract_width_px_returns_float() {
    let style = ComputedStyle {
        width: LengthPercentageAuto::Px(200.0),
        ..Default::default()
    };
    let val = extract_animatable(&style, "width").unwrap();
    assert_eq!(val, AnimatableValue::Float(200.0));
}

#[test]
fn is_layout_affecting_classification() {
    assert!(is_layout_affecting("width"));
    assert!(is_layout_affecting("height"));
    assert!(is_layout_affecting("font-size"));
    assert!(!is_layout_affecting("opacity"));
    assert!(!is_layout_affecting("color"));
    assert!(!is_layout_affecting("background-color"));
}

#[test]
fn compositor_promoted_classification() {
    assert!(is_compositor_promoted("opacity"));
    assert!(!is_compositor_promoted("color"));
    assert!(!is_compositor_promoted("background-color"));
    assert!(!is_compositor_promoted("width"));
    assert!(!is_compositor_promoted("height"));
    assert!(!is_compositor_promoted("font-size"));
    assert!(!is_compositor_promoted("border-color"));
    assert!(!is_compositor_promoted("border-radius"));
}
