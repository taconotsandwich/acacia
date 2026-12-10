/// The gradient a `background-image` declaration wrote, or a panic naming what
/// it wrote instead.
fn gradient(value: &str) -> Gradient {
    match inline_longhand("background-image", value) {
        CssProperty::BackgroundImage(images) => match images.as_slice() {
            [BackgroundImage::Gradient(gradient)] => gradient.clone(),
            other => panic!("expected a single gradient from {value:?}, got {other:?}"),
        },
        other => panic!("expected a gradient from {value:?}, got {other:?}"),
    }
}

fn degrees(degrees: f32) -> LinearDirection {
    LinearDirection::Angle(crate::dimension::Angle::from_degrees(degrees).expect("a finite angle"))
}

#[test]
fn a_linear_gradient_keeps_the_direction_it_was_written_with() {
    for (value, expected) in [
        ("linear-gradient(red, blue)", degrees(180.0)),
        ("linear-gradient(45deg, red, blue)", degrees(45.0)),
        ("linear-gradient(0.5turn, red, blue)", degrees(180.0)),
        ("linear-gradient(to top, red, blue)", degrees(0.0)),
        ("linear-gradient(to right, red, blue)", degrees(90.0)),
        ("linear-gradient(to left, red, blue)", degrees(270.0)),
        (
            "linear-gradient(to bottom left, red, blue)",
            LinearDirection::Corner {
                right: false,
                bottom: true,
            },
        ),
        (
            "linear-gradient(to right top, red, blue)",
            LinearDirection::Corner {
                right: true,
                bottom: false,
            },
        ),
    ] {
        assert_eq!(
            gradient(value).geometry,
            GradientGeometry::Linear {
                direction: expected
            },
            "for {value:?}"
        );
    }
}

#[test]
fn a_radial_gradient_defaults_to_an_ellipse_at_the_centre() {
    assert_eq!(
        gradient("radial-gradient(red, blue)").geometry,
        GradientGeometry::Radial {
            shape: UiRadialGradientShape::Ellipse,
            center: BackgroundPosition::CENTER,
        }
    );
    assert_eq!(
        gradient("radial-gradient(circle at 25% 75%, red, blue)").geometry,
        GradientGeometry::Radial {
            shape: UiRadialGradientShape::Circle,
            center: BackgroundPosition {
                x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(25.0)),
                y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(75.0)),
            },
        }
    );
    assert_eq!(
        gradient("radial-gradient(at left 10px, red, blue)").geometry,
        GradientGeometry::Radial {
            shape: UiRadialGradientShape::Ellipse,
            center: BackgroundPosition {
                x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(0.0)),
                y: BackgroundPositionAxis::Offset(LengthPercentage::Px(10.0)),
            },
        }
    );
}

#[test]
fn a_conic_gradient_defaults_to_a_turn_from_up_around_the_centre() {
    assert_eq!(
        gradient("conic-gradient(red, blue)").geometry,
        GradientGeometry::Conic {
            from: crate::dimension::Angle::ZERO,
            center: BackgroundPosition::CENTER,
        }
    );
    assert_eq!(
        gradient("conic-gradient(from 90deg at 25% 75%, red, blue)").geometry,
        GradientGeometry::Conic {
            from: crate::dimension::Angle::from_degrees(90.0).expect("a finite angle"),
            center: BackgroundPosition {
                x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(25.0)),
                y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(75.0)),
            },
        }
    );
}

/// A conic line is one turn long in every box, so an angle stop is already the
/// share of the line it names and is stored as one.
#[test]
fn a_conic_stop_is_stored_as_the_share_of_a_turn_it_names() {
    let stops = gradient("conic-gradient(red 90deg, blue 50%, white 0.75turn, black)").stops;
    let positions: Vec<_> = stops.iter().map(|stop| stop.position).collect();
    assert_eq!(
        positions,
        [
            Some(LengthPercentage::Percent(25.0)),
            Some(LengthPercentage::Percent(50.0)),
            Some(LengthPercentage::Percent(75.0)),
            None,
        ]
    );
}

#[test]
fn a_mask_image_reads_a_gradient_a_url_and_none() {
    let CssProperty::MaskImage(BackgroundImage::Gradient(fill)) = inline_longhand(
        "mask-image",
        "conic-gradient(black 0.25turn, transparent 0.25turn)",
    ) else {
        panic!("a conic mask should parse as a gradient");
    };
    assert!(matches!(fill.geometry, GradientGeometry::Conic { .. }));
    assert_eq!(
        inline_longhand("mask-image", "url(mask.png)"),
        CssProperty::MaskImage(BackgroundImage::Url("mask.png".to_string()))
    );
    assert_eq!(
        inline_longhand("mask-image", "none"),
        CssProperty::MaskImage(BackgroundImage::None)
    );
}

#[test]
fn stop_positions_survive_unresolved_and_unplaced() {
    let stops = gradient("linear-gradient(red, green, blue 80%, white)").stops;
    assert_eq!(stops.len(), 4);
    assert_eq!(stops[0].position, None);
    assert_eq!(stops[1].position, None);
    assert_eq!(stops[2].position, Some(LengthPercentage::Percent(80.0)));
    assert_eq!(stops[3].position, None);
    assert_eq!(
        stops[2].color,
        Color {
            r: 0.0,
            g: 0.0,
            b: 1.0,
            a: 1.0
        }
    );
}

#[test]
fn a_stop_written_with_two_positions_becomes_two_stops() {
    let stops = gradient("linear-gradient(red 10px 20px, blue)").stops;
    assert_eq!(stops.len(), 3);
    assert_eq!(stops[0].color, stops[1].color);
    assert_eq!(stops[0].position, Some(LengthPercentage::Px(10.0)));
    assert_eq!(stops[1].position, Some(LengthPercentage::Px(20.0)));
}

#[test]
fn a_gradient_takes_as_many_stops_as_it_is_given() {
    let many = (0..64)
        .map(|step| format!("rgb({step}, 0, 0) {step}%"))
        .collect::<Vec<_>>()
        .join(", ");
    assert_eq!(
        gradient(&format!("linear-gradient({many})")).stops.len(),
        64
    );
}

#[test]
fn a_gradient_that_cannot_be_drawn_is_a_diagnostic_rather_than_a_value() {
    for value in [
        // One stop is not a gradient.
        "linear-gradient(red)",
        // `to left right` names no corner.
        "linear-gradient(to left right, red, blue)",
        // A direction without its comma.
        "linear-gradient(45deg red, blue)",
        // The extent keywords have no storage, so they are refused rather
        // than painted at the extent the engine does have.
        "radial-gradient(closest-side, red, blue)",
        // A conic stop is a share of a turn, which a length is not.
        "conic-gradient(red 10px, blue)",
        "conic-gradient(from 10px, red, blue)",
    ] {
        let css = format!(".x {{ background-image: {value}; }}");
        let (sheet, diagnostics) = parse_stylesheet_with_diagnostics(&css);
        assert!(
            sheet.rules[0].declarations.is_empty(),
            "{value:?} should not have parsed"
        );
        assert!(!diagnostics.is_empty(), "{value:?} should say why");
    }
}

#[test]
fn repeating_gradients_preserve_repeating_flag_and_format() {
    for value in [
        "repeating-linear-gradient(45deg, red 0px, blue 20px)",
        "repeating-radial-gradient(circle at 20% 30%, red 0px, blue 10px)",
        "repeating-conic-gradient(from 90deg at 50% 50%, red 0deg, blue 45deg)",
    ] {
        let grad = gradient(value);
        assert!(grad.repeating, "{value} sets repeating=true");
        let prop = CssProperty::BackgroundImage(vec![BackgroundImage::Gradient(grad)]);
        assert!(prop.format_css().starts_with("repeating-"), "formats repeating prefix");
    }
}

#[test]
fn background_image_still_reads_a_url_and_none() {
    assert_eq!(
        inline_longhand("background-image", "url(logo.png)"),
        CssProperty::BackgroundImage(vec![BackgroundImage::Url("logo.png".to_string())])
    );
    assert_eq!(
        inline_longhand("background-image", "none"),
        CssProperty::BackgroundImage(vec![BackgroundImage::None])
    );
    assert_eq!(
        inline_longhand("background-image", "url(a.png), none, url(b.png)"),
        CssProperty::BackgroundImage(vec![
            BackgroundImage::Url("a.png".to_string()),
            BackgroundImage::None,
            BackgroundImage::Url("b.png".to_string()),
        ])
    );
}

#[test]
fn a_border_image_source_is_never_a_gradient() {
    let css = ".x { border-image-source: linear-gradient(red, blue); }";
    let (sheet, diagnostics) = parse_stylesheet_with_diagnostics(css);
    assert!(sheet.rules[0].declarations.is_empty());
    assert!(!diagnostics.is_empty());
    assert_eq!(
        inline_longhand("border-image-source", "url(frame.png)"),
        CssProperty::BorderImageSource("frame.png".to_string())
    );
}

#[test]
fn gradients_parse_color_interpolation_methods_and_format() {
    let grad = gradient("linear-gradient(in oklab, red, blue)");
    assert_eq!(grad.color_space, GradientColorSpace::Oklab);
    assert_eq!(grad.hue_interpolation, HueInterpolation::Shorter);
    assert_eq!(
        CssProperty::BackgroundImage(vec![BackgroundImage::Gradient(grad)]).format_css(),
        "linear-gradient(180deg in oklab, #ff0000, #0000ff)"
    );

    let grad2 = gradient("linear-gradient(to right in oklch longer hue, red, blue)");
    assert_eq!(grad2.color_space, GradientColorSpace::Oklch);
    assert_eq!(grad2.hue_interpolation, HueInterpolation::Longer);
    assert_eq!(
        grad2.geometry,
        GradientGeometry::Linear {
            direction: degrees(90.0)
        }
    );
    assert_eq!(
        CssProperty::BackgroundImage(vec![BackgroundImage::Gradient(grad2)]).format_css(),
        "linear-gradient(90deg in oklch longer hue, #ff0000, #0000ff)"
    );

    let grad3 = gradient("radial-gradient(in srgb-linear circle at 25% 75%, red, blue)");
    assert_eq!(grad3.color_space, GradientColorSpace::SrgbLinear);
    assert!(matches!(
        grad3.geometry,
        GradientGeometry::Radial {
            shape: UiRadialGradientShape::Circle,
            ..
        }
    ));

    let grad4 = gradient("conic-gradient(from 45deg in hsl increasing hue, red, blue)");
    assert_eq!(grad4.color_space, GradientColorSpace::Hsl);
    assert_eq!(grad4.hue_interpolation, HueInterpolation::Increasing);

    for bad in [
        "linear-gradient(in oklch red, blue)",
        "linear-gradient(in srgb longer hue, red, blue)",
        "linear-gradient(in madeup, red, blue)",
    ] {
        let (sheet, diags) = parse_stylesheet_with_diagnostics(&format!(".x {{ background-image: {bad}; }}"));
        assert!(sheet.rules[0].declarations.is_empty(), "`{bad}` must fail");
        assert!(!diags.is_empty());
    }
}
