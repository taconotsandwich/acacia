use super::*;

#[test]
fn parse_basic_stylesheet() {
    let css = r#"
        .container {
            display: flex;
            flex-direction: column;
            width: 100px;
            height: 50%;
            color: #ff0000;
        }
    "#;
    let sheet = parse_stylesheet(css).unwrap();
    assert_eq!(sheet.rules.len(), 1);
    assert_eq!(sheet.rules[0].declarations.len(), 5);
}

#[test]
fn parse_multiple_rules() {
    let css = r#"
        .a { display: flex; }
        .b { display: grid; }
    "#;
    let sheet = parse_stylesheet(css).unwrap();
    assert_eq!(sheet.rules.len(), 2);
}

#[test]
fn parse_browserquest_layout_and_stacking_properties() {
    let css = ".x { line-height: 24px; align-self: center; flex: 1; z-index: 20; }";
    let sheet = parse_stylesheet(css).unwrap();
    let declarations = &sheet.rules[0].declarations;

    assert_eq!(
        declarations[0].property,
        CssProperty::LineHeight(LineHeight::Px(24.0))
    );
    assert_eq!(
        declarations[1].property,
        CssProperty::AlignSelf(Some(AlignItems::Center))
    );
    assert_eq!(
        declarations[2].property,
        CssProperty::Flex(1.0, 1.0, LengthPercentageAuto::Percent(0.0))
    );
    assert_eq!(
        declarations[3].property,
        CssProperty::ZIndex(ZIndex::Integer(20))
    );
}

#[test]
fn parse_named_color() {
    let css = ".x { color: red; }";
    let sheet = parse_stylesheet(css).unwrap();
    let decl = &sheet.rules[0].declarations[0];
    match &decl.property {
        CssProperty::Color(c) => {
            assert!((c.r - 1.0).abs() < 0.01);
            assert!(c.g.abs() < 0.01);
            assert!(c.b.abs() < 0.01);
        }
        other => panic!("expected Color, got {:?}", other),
    }
}

#[test]
fn parse_hex_color_variants() {
    let css = ".x { color: #00ff00; background-color: #0000ff80; }";
    let sheet = parse_stylesheet(css).unwrap();
    match &sheet.rules[0].declarations[0].property {
        CssProperty::Color(c) => {
            assert!(c.r.abs() < 0.01);
            assert!((c.g - 1.0).abs() < 0.01);
            assert!(c.b.abs() < 0.01);
        }
        other => panic!("expected Color, got {:?}", other),
    }
    match &sheet.rules[0].declarations[1].property {
        CssProperty::BackgroundColor(c) => {
            assert!(c.r.abs() < 0.01);
            assert!(c.g.abs() < 0.01);
            assert!((c.b - 1.0).abs() < 0.01);
            assert!((c.a - 0.502).abs() < 0.01);
        }
        other => panic!("expected BackgroundColor, got {:?}", other),
    }
}

#[test]
fn parse_important() {
    let css = ".x { color: red !important; }";
    let sheet = parse_stylesheet(css).unwrap();
    assert!(sheet.rules[0].declarations[0].important);
}

#[test]
fn invalid_value_skipped() {
    let css = ".x { width: banana; color: red; }";
    let sheet = parse_stylesheet(css).unwrap();
    assert_eq!(sheet.rules[0].declarations.len(), 1);
    match &sheet.rules[0].declarations[0].property {
        CssProperty::Color(_) => {}
        other => panic!("expected Color, got {:?}", other),
    }
}

#[test]
fn parse_zero_without_unit() {
    let css = ".x { padding-top: 0; }";
    let sheet = parse_stylesheet(css).unwrap();
    match &sheet.rules[0].declarations[0].property {
        CssProperty::PaddingTop(LengthPercentage::Px(v)) => {
            assert!((v - 0.0).abs() < f32::EPSILON);
        }
        other => panic!("expected PaddingTop(Px(0)), got {:?}", other),
    }
}

#[test]
fn parse_font_weight_keywords() {
    let css = ".x { font-weight: bold; }";
    let sheet = parse_stylesheet(css).unwrap();
    match &sheet.rules[0].declarations[0].property {
        CssProperty::FontWeight(700) => {}
        other => panic!("expected FontWeight(700), got {:?}", other),
    }
}

#[test]
fn parse_hsl_red() {
    let css = ".x { color: hsl(0, 100%, 50%); }";
    let sheet = parse_stylesheet(css).unwrap();
    match &sheet.rules[0].declarations[0].property {
        CssProperty::Color(c) => {
            assert!((c.r - 1.0).abs() < 0.01, "r={}", c.r);
            assert!(c.g.abs() < 0.01, "g={}", c.g);
            assert!(c.b.abs() < 0.01, "b={}", c.b);
            assert!((c.a - 1.0).abs() < 0.01, "a={}", c.a);
        }
        other => panic!("expected Color, got {:?}", other),
    }
}

#[test]
fn parse_hsl_green() {
    let css = ".x { color: hsl(120, 100%, 50%); }";
    let sheet = parse_stylesheet(css).unwrap();
    match &sheet.rules[0].declarations[0].property {
        CssProperty::Color(c) => {
            assert!(c.r.abs() < 0.01, "r={}", c.r);
            assert!((c.g - 1.0).abs() < 0.01, "g={}", c.g);
            assert!(c.b.abs() < 0.01, "b={}", c.b);
        }
        other => panic!("expected Color, got {:?}", other),
    }
}

#[test]
fn parse_hsl_blue() {
    let css = ".x { color: hsl(240, 100%, 50%); }";
    let sheet = parse_stylesheet(css).unwrap();
    match &sheet.rules[0].declarations[0].property {
        CssProperty::Color(c) => {
            assert!(c.r.abs() < 0.01, "r={}", c.r);
            assert!(c.g.abs() < 0.01, "g={}", c.g);
            assert!((c.b - 1.0).abs() < 0.01, "b={}", c.b);
        }
        other => panic!("expected Color, got {:?}", other),
    }
}

#[test]
fn parse_hsl_black() {
    let css = ".x { color: hsl(0, 0%, 0%); }";
    let sheet = parse_stylesheet(css).unwrap();
    match &sheet.rules[0].declarations[0].property {
        CssProperty::Color(c) => {
            assert!(c.r.abs() < 0.01);
            assert!(c.g.abs() < 0.01);
            assert!(c.b.abs() < 0.01);
        }
        other => panic!("expected Color, got {:?}", other),
    }
}

#[test]
fn parse_hsl_white() {
    let css = ".x { color: hsl(0, 0%, 100%); }";
    let sheet = parse_stylesheet(css).unwrap();
    match &sheet.rules[0].declarations[0].property {
        CssProperty::Color(c) => {
            assert!((c.r - 1.0).abs() < 0.01);
            assert!((c.g - 1.0).abs() < 0.01);
            assert!((c.b - 1.0).abs() < 0.01);
        }
        other => panic!("expected Color, got {:?}", other),
    }
}

#[test]
fn parse_hsla_with_alpha() {
    let css = ".x { color: hsla(0, 100%, 50%, 0.5); }";
    let sheet = parse_stylesheet(css).unwrap();
    match &sheet.rules[0].declarations[0].property {
        CssProperty::Color(c) => {
            assert!((c.r - 1.0).abs() < 0.01, "r={}", c.r);
            assert!(c.g.abs() < 0.01, "g={}", c.g);
            assert!(c.b.abs() < 0.01, "b={}", c.b);
            assert!((c.a - 0.5).abs() < 0.01, "a={}", c.a);
        }
        other => panic!("expected Color, got {:?}", other),
    }
}

#[test]
fn parse_grid_template() {
    let css = ".x { grid-template-columns: 100px 1fr auto; }";
    let sheet = parse_stylesheet(css).unwrap();
    match &sheet.rules[0].declarations[0].property {
        CssProperty::GridTemplateColumns(tracks) => {
            assert_eq!(tracks.len(), 3);
            assert_eq!(tracks[0], TrackSize::Px(100.0));
            assert_eq!(tracks[1], TrackSize::Fr(1.0));
            assert_eq!(tracks[2], TrackSize::Auto);
        }
        other => panic!("expected GridTemplateColumns, got {:?}", other),
    }
}

#[test]
fn parses_visibility_keyword() {
    for (css, expected) in [
        (".x { visibility: hidden; }", Visibility::Hidden),
        (".x { visibility: visible; }", Visibility::Visible),
    ] {
        let sheet = parse_stylesheet(css).unwrap();
        match &sheet.rules[0].declarations[0].property {
            CssProperty::Visibility(v) => assert_eq!(*v, expected),
            other => panic!("expected Visibility, got {other:?}"),
        }
    }
}

#[test]
fn invalid_visibility_value_reported() {
    let (sheet, diags) = parse_stylesheet_with_diagnostics(".x { visibility: banana; }");
    assert!(sheet.rules[0].declarations.is_empty());
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].reason, CssDropReason::UnsupportedValue);
    assert_eq!(diags[0].property.as_deref(), Some("visibility"));
}

#[test]
fn parses_background_image_fitting_properties() {
    let css = ".x { background-size: contain; background-position: center; background-repeat: no-repeat; }";
    let (sheet, diagnostics) = parse_stylesheet_with_diagnostics(css);

    assert!(diagnostics.is_empty(), "diagnostics: {diagnostics:?}");
    assert_eq!(
        sheet.rules[0].declarations[0].property,
        CssProperty::BackgroundSize(BackgroundSize::Contain)
    );
    assert_eq!(
        sheet.rules[0].declarations[1].property,
        CssProperty::BackgroundPosition(BackgroundPosition {
            x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(50.0)),
            y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(50.0)),
        })
    );
    assert_eq!(
        sheet.rules[0].declarations[2].property,
        CssProperty::BackgroundRepeat(BackgroundRepeat {
            x: BackgroundRepeatStyle::NoRepeat,
            y: BackgroundRepeatStyle::NoRepeat,
        })
    );
}

#[test]
fn parses_explicit_background_sizes() {
    for (value, expected) in [
        (
            "auto",
            BackgroundSize::Explicit {
                width: BackgroundSizeValue::Auto,
                height: BackgroundSizeValue::Auto,
            },
        ),
        (
            "24px",
            BackgroundSize::Explicit {
                width: BackgroundSizeValue::Length(LengthPercentage::Px(24.0)),
                height: BackgroundSizeValue::Auto,
            },
        ),
        (
            "50% 25%",
            BackgroundSize::Explicit {
                width: BackgroundSizeValue::Length(LengthPercentage::Percent(50.0)),
                height: BackgroundSizeValue::Length(LengthPercentage::Percent(25.0)),
            },
        ),
        ("cover", BackgroundSize::Cover),
    ] {
        let declaration = parse_inline_declaration("background-size", value).unwrap();
        assert_eq!(declaration.property, CssProperty::BackgroundSize(expected));
    }
}

#[test]
fn parses_background_position_axes_and_edge_offsets() {
    for (value, expected) in [
        (
            "right bottom",
            BackgroundPosition {
                x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(100.0)),
                y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(100.0)),
            },
        ),
        (
            "top left",
            BackgroundPosition {
                x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(0.0)),
                y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(0.0)),
            },
        ),
        (
            "25% 12px",
            BackgroundPosition {
                x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(25.0)),
                y: BackgroundPositionAxis::Offset(LengthPercentage::Px(12.0)),
            },
        ),
        (
            "right 10px bottom 20%",
            BackgroundPosition {
                x: BackgroundPositionAxis::End(LengthPercentage::Px(10.0)),
                y: BackgroundPositionAxis::End(LengthPercentage::Percent(20.0)),
            },
        ),
    ] {
        let declaration = parse_inline_declaration("background-position", value).unwrap();
        assert_eq!(
            declaration.property,
            CssProperty::BackgroundPosition(expected),
            "value: {value}"
        );
    }
}

#[test]
fn parses_background_repeat_axis_forms() {
    for (value, expected) in [
        (
            "repeat-x",
            BackgroundRepeat {
                x: BackgroundRepeatStyle::Repeat,
                y: BackgroundRepeatStyle::NoRepeat,
            },
        ),
        (
            "repeat-y",
            BackgroundRepeat {
                x: BackgroundRepeatStyle::NoRepeat,
                y: BackgroundRepeatStyle::Repeat,
            },
        ),
        (
            "space round",
            BackgroundRepeat {
                x: BackgroundRepeatStyle::Space,
                y: BackgroundRepeatStyle::Round,
            },
        ),
    ] {
        let declaration = parse_inline_declaration("background-repeat", value).unwrap();
        assert_eq!(
            declaration.property,
            CssProperty::BackgroundRepeat(expected)
        );
    }

    let important = parse_stylesheet(".x { background-repeat: no-repeat !important; }").unwrap();
    assert!(important.rules[0].declarations[0].important);
}

#[test]
fn rejects_background_values_without_supported_semantics() {
    for css in [
        ".x { background-size: -1px; }",
        ".x { background-size: 10em; }",
        ".x { background-repeat: repeat banana; }",
        ".x { background-position: left right top; }",
    ] {
        let (sheet, diagnostics) = parse_stylesheet_with_diagnostics(css);
        assert!(sheet.rules[0].declarations.is_empty(), "css: {css}");
        assert_eq!(diagnostics.len(), 1, "css: {css}");
        assert_eq!(
            diagnostics[0].reason,
            CssDropReason::UnsupportedValue,
            "css: {css}"
        );
    }
}

#[test]
fn checked_and_disabled_pseudo_classes_are_supported_selectors() {
    // These parse cleanly and produce a rule with no diagnostics.
    for css in [
        ".toggle:checked { background-color: red; }",
        "input:disabled { opacity: 0.5; }",
    ] {
        let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
        assert_eq!(sheet.rules.len(), 1, "rule should survive for {css:?}");
        assert!(
            diags.is_empty(),
            "no diagnostics for {css:?}, got {diags:?}"
        );
    }
}

// -----------------------------------------------------------------------
// Drop diagnostics assert classification and location while ensuring that
// diagnostics do not alter valid CSS application.
// -----------------------------------------------------------------------

#[test]
fn valid_css_yields_no_diagnostics() {
    let css = r#"
        .container {
            display: flex;
            flex-direction: column;
            width: 100px;
            height: 50%;
            color: #ff0000;
            margin: 8px 16px;
        }
        #main:hover { background-color: blue; }
        div > span { opacity: 0.5; }
    "#;
    let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
    assert!(
        diags.is_empty(),
        "valid CSS must not produce diagnostics, got {diags:?}"
    );
    assert_eq!(sheet.rules.len(), 3);
}

#[test]
fn unknown_property_reported_and_valid_decls_survive() {
    let css = ".x { wiggle: 3px; color: red; }";
    let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
    // The valid declaration still applies alongside the diagnostic.
    assert_eq!(sheet.rules[0].declarations.len(), 1);
    assert!(matches!(
        sheet.rules[0].declarations[0].property,
        CssProperty::Color(_)
    ));
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].reason, CssDropReason::UnknownProperty);
    assert_eq!(diags[0].property.as_deref(), Some("wiggle"));
    assert_eq!(diags[0].location.line, 1);
    assert!(diags[0].snippet.contains("wiggle"));
}

#[test]
fn unsupported_value_reported() {
    let css = ".x { width: banana; }";
    let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
    assert!(sheet.rules[0].declarations.is_empty());
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].reason, CssDropReason::UnsupportedValue);
    assert_eq!(diags[0].property.as_deref(), Some("width"));
    assert_eq!(diags[0].location.line, 1);
}

#[test]
fn unsupported_selector_reported() {
    // `:enabled` is not in the runtime's supported pseudo-class set, and a
    // pseudo-element is never supported. Both drop the whole rule.
    // `:checked` and `:disabled` are supported, so they do not qualify as
    // unsupported-selector fixtures.
    for css in [".x:enabled { color: red; }", ".x::before { color: red; }"] {
        let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
        assert!(sheet.rules.is_empty(), "rule should be dropped for {css:?}");
        assert_eq!(diags.len(), 1, "one diagnostic for {css:?}");
        assert_eq!(diags[0].reason, CssDropReason::UnsupportedSelector);
        assert!(diags[0].property.is_none());
    }
}

#[test]
fn unsupported_at_rule_reported_without_leaking_inner_rules() {
    for css in [
        "@media screen { .x { color: red; } }",
        "@font-face { font-family: x; }",
        "@keyframes spin { from { opacity: 0; } }",
    ] {
        let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
        assert!(
            sheet.rules.is_empty(),
            "at-rule and its body should be dropped for {css:?}"
        );
        assert_eq!(diags.len(), 1, "one diagnostic for {css:?}");
        assert_eq!(diags[0].reason, CssDropReason::UnsupportedAtRule);
    }
}

#[test]
fn malformed_rule_reported() {
    // A selector with no declaration block.
    let (sheet, diags) = parse_stylesheet_with_diagnostics(".x");
    assert!(sheet.rules.is_empty());
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].reason, CssDropReason::MalformedSyntax);
}

#[test]
fn stray_token_after_valid_rule_reported() {
    // The valid rule still applies; the trailing stray brace is reported.
    let (sheet, diags) = parse_stylesheet_with_diagnostics(".x { color: red; } }");
    assert_eq!(sheet.rules.len(), 1);
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].reason, CssDropReason::MalformedSyntax);
}

#[test]
fn diagnostics_are_sorted_by_source_position() {
    let css = ".a { wiggle: 1px; }\n.b:enabled { color: red; }\n.c { height: banana; }";
    let (_sheet, diags) = parse_stylesheet_with_diagnostics(css);
    assert_eq!(diags.len(), 3);
    // Emitted in source order across lines 1, 2, 3.
    assert_eq!(diags[0].reason, CssDropReason::UnknownProperty);
    assert_eq!(diags[0].location.line, 1);
    assert_eq!(diags[1].reason, CssDropReason::UnsupportedSelector);
    assert_eq!(diags[1].location.line, 2);
    assert_eq!(diags[2].reason, CssDropReason::UnsupportedValue);
    assert_eq!(diags[2].location.line, 3);
}

#[test]
fn multiple_declaration_drops_in_one_rule() {
    let css = ".x { wiggle: 1px; width: banana; color: red; }";
    let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
    assert_eq!(sheet.rules[0].declarations.len(), 1, "only color survives");
    assert_eq!(diags.len(), 2);
    assert_eq!(diags[0].reason, CssDropReason::UnknownProperty);
    assert_eq!(diags[1].reason, CssDropReason::UnsupportedValue);
}

#[test]
fn inline_style_diagnostics() {
    let (decls, diags) = parse_inline_style_with_diagnostics("width: banana; color: red");
    assert_eq!(decls.len(), 1, "valid color declaration survives");
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].reason, CssDropReason::UnsupportedValue);
    assert_eq!(diags[0].property.as_deref(), Some("width"));
}

#[test]
fn diagnostic_display_is_actionable() {
    let css = ".x { wiggle: 3px; }";
    let (_sheet, diags) = parse_stylesheet_with_diagnostics(css);
    let rendered = diags[0].to_string();
    assert!(rendered.contains("unknown property"), "{rendered}");
    assert!(rendered.contains("wiggle"), "{rendered}");
    assert!(rendered.contains("line 1"), "{rendered}");
    assert_eq!(diags[0].reason.slug(), "unknown-property");
}

#[test]
fn parse_stylesheet_wrapper_matches_diagnostic_variant() {
    // The thin `parse_stylesheet` wrapper produces the exact same rules the
    // diagnostic-collecting variant does.
    let css = ".x { wiggle: 3px; color: red; } .y:checked { color: blue; }";
    let sheet = parse_stylesheet(css).unwrap();
    let (sheet2, _diags) = parse_stylesheet_with_diagnostics(css);
    assert_eq!(sheet, sheet2);
}

#[test]
fn parse_per_side_border_colors() {
    let css = ".x { border-top-color: #ff0000; border-right-color: #00ff00; \
               border-bottom-color: #0000ff; border-left-color: #ffffff; }";
    let sheet = parse_stylesheet(css).unwrap();
    let props: Vec<_> = sheet.rules[0]
        .declarations
        .iter()
        .map(|d| d.property.clone())
        .collect();
    assert!(matches!(props[0], CssProperty::BorderTopColor(c) if (c.r - 1.0).abs() < 0.01));
    assert!(matches!(props[1], CssProperty::BorderRightColor(c) if (c.g - 1.0).abs() < 0.01));
    assert!(matches!(props[2], CssProperty::BorderBottomColor(c) if (c.b - 1.0).abs() < 0.01));
    assert!(matches!(props[3], CssProperty::BorderLeftColor(c) if (c.r - 1.0).abs() < 0.01));
}

#[test]
fn parse_border_color_shorthand_one_value_fills_all_sides() {
    let css = ".x { border-color: red; }";
    let sheet = parse_stylesheet(css).unwrap();
    match &sheet.rules[0].declarations[0].property {
        CssProperty::BorderColor(t, r, b, l) => {
            for c in [t, r, b, l] {
                assert!((c.r - 1.0).abs() < 0.01 && c.g.abs() < 0.01 && c.b.abs() < 0.01);
            }
        }
        other => panic!("expected BorderColor, got {other:?}"),
    }
}

fn single_property(css: &str) -> CssProperty {
    let sheet = parse_stylesheet(css).unwrap();
    sheet.rules[0].declarations[0].property.clone()
}

#[test]
fn parse_border_image_slice_single_number_fills_all_sides() {
    match single_property(".x { border-image-slice: 30; }") {
        CssProperty::BorderImageSlice(sides, fill) => {
            assert!(!fill);
            for v in [sides.top, sides.right, sides.bottom, sides.left] {
                assert_eq!(v, BorderImageSliceValue::Number(30.0));
            }
        }
        other => panic!("expected BorderImageSlice, got {other:?}"),
    }
}

#[test]
fn parse_border_image_slice_percent_and_fill() {
    match single_property(".x { border-image-slice: 25% fill; }") {
        CssProperty::BorderImageSlice(sides, fill) => {
            assert!(fill);
            assert_eq!(sides.top, BorderImageSliceValue::Percent(25.0));
        }
        other => panic!("expected BorderImageSlice, got {other:?}"),
    }
}

#[test]
fn parse_border_image_slice_fill_before_values() {
    match single_property(".x { border-image-slice: fill 10 20; }") {
        CssProperty::BorderImageSlice(sides, fill) => {
            assert!(fill);
            assert_eq!(sides.top, BorderImageSliceValue::Number(10.0));
            assert_eq!(sides.right, BorderImageSliceValue::Number(20.0));
            assert_eq!(sides.bottom, BorderImageSliceValue::Number(10.0));
            assert_eq!(sides.left, BorderImageSliceValue::Number(20.0));
        }
        other => panic!("expected BorderImageSlice, got {other:?}"),
    }
}

#[test]
fn parse_border_image_slice_four_values() {
    match single_property(".x { border-image-slice: 1 2 3 4; }") {
        CssProperty::BorderImageSlice(sides, _) => {
            assert_eq!(sides.top, BorderImageSliceValue::Number(1.0));
            assert_eq!(sides.right, BorderImageSliceValue::Number(2.0));
            assert_eq!(sides.bottom, BorderImageSliceValue::Number(3.0));
            assert_eq!(sides.left, BorderImageSliceValue::Number(4.0));
        }
        other => panic!("expected BorderImageSlice, got {other:?}"),
    }
}

#[test]
fn parse_border_image_width_px_number_auto() {
    match single_property(".x { border-image-width: 8px 2 auto 4px; }") {
        CssProperty::BorderImageWidth(sides) => {
            assert_eq!(sides.top, BorderImageWidthValue::Px(8.0));
            assert_eq!(sides.right, BorderImageWidthValue::Number(2.0));
            assert_eq!(sides.bottom, BorderImageWidthValue::Auto);
            assert_eq!(sides.left, BorderImageWidthValue::Px(4.0));
        }
        other => panic!("expected BorderImageWidth, got {other:?}"),
    }
}

#[test]
fn parse_border_image_source_url_and_none() {
    match single_property(".x { border-image-source: url(\"ui/panel.png\"); }") {
        CssProperty::BorderImageSource(s) => assert_eq!(s, "ui/panel.png"),
        other => panic!("expected BorderImageSource, got {other:?}"),
    }
    match single_property(".x { border-image-source: none; }") {
        CssProperty::BorderImageSource(s) => assert!(s.is_empty()),
        other => panic!("expected BorderImageSource, got {other:?}"),
    }
}

#[test]
fn parse_border_image_repeat_accepts_stretch_only() {
    assert!(matches!(
        single_property(".x { border-image-repeat: stretch; }"),
        CssProperty::BorderImageRepeat
    ));

    let (sheet, diagnostics) =
        parse_stylesheet_with_diagnostics(".x { border-image-repeat: round space; }");
    assert!(sheet.rules[0].declarations.is_empty());
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn parse_border_image_shorthand_source_slice_fill() {
    match single_property(".x { border-image: url(\"ui/frame.png\") 30 fill; }") {
        CssProperty::BorderImage(bi) => {
            assert_eq!(bi.source, "ui/frame.png");
            assert!(bi.fill);
            assert_eq!(bi.slice.top, BorderImageSliceValue::Number(30.0));
            // width unspecified -> initial `auto`.
            assert_eq!(bi.width.top, BorderImageWidthValue::Auto);
        }
        other => panic!("expected BorderImage, got {other:?}"),
    }
}

#[test]
fn parse_border_image_shorthand_slice_slash_width() {
    match single_property(".x { border-image: url(\"f.png\") 12 24 / 6px 8px; }") {
        CssProperty::BorderImage(bi) => {
            assert_eq!(bi.slice.top, BorderImageSliceValue::Number(12.0));
            assert_eq!(bi.slice.right, BorderImageSliceValue::Number(24.0));
            assert_eq!(bi.width.top, BorderImageWidthValue::Px(6.0));
            assert_eq!(bi.width.right, BorderImageWidthValue::Px(8.0));
        }
        other => panic!("expected BorderImage, got {other:?}"),
    }
}

#[test]
fn parse_border_image_shorthand_with_outset_and_stretch() {
    match single_property(".x { border-image: url(\"f.png\") 30 fill / 30px / 4 stretch; }") {
        CssProperty::BorderImage(bi) => {
            assert!(bi.fill);
            assert_eq!(bi.width.top, BorderImageWidthValue::Px(30.0));
        }
        other => panic!("expected BorderImage, got {other:?}"),
    }
}

#[test]
fn parse_border_image_shorthand_rejects_unsupported_repeat() {
    let (sheet, diagnostics) = parse_stylesheet_with_diagnostics(
        ".x { border-image: url(\"f.png\") 30 fill / 30px / 4 round; }",
    );
    assert!(sheet.rules[0].declarations.is_empty());
    assert_eq!(diagnostics.len(), 1);
}

#[test]
fn border_image_is_not_reported_as_unknown_property() {
    // Border-image longhands and shorthand parse without unknown-property
    // diagnostics.
    for css in [
        ".x { border-image-source: url(\"a.png\"); }",
        ".x { border-image-slice: 10 fill; }",
        ".x { border-image-width: 4px; }",
        ".x { border-image: url(\"a.png\") 10 fill; }",
    ] {
        let (_sheet, diags) = parse_stylesheet_with_diagnostics(css);
        assert!(
            diags.is_empty(),
            "unexpected diagnostics for {css:?}: {diags:?}"
        );
    }
}

#[test]
fn parse_border_color_shorthand_two_values_vertical_horizontal() {
    // Two values -> top/bottom = first, right/left = second (CSS box rule).
    let css = ".x { border-color: #ff0000 #00ff00; }";
    let sheet = parse_stylesheet(css).unwrap();
    match &sheet.rules[0].declarations[0].property {
        CssProperty::BorderColor(t, r, b, l) => {
            assert!((t.r - 1.0).abs() < 0.01, "top red");
            assert!((b.r - 1.0).abs() < 0.01, "bottom red");
            assert!((r.g - 1.0).abs() < 0.01, "right green");
            assert!((l.g - 1.0).abs() < 0.01, "left green");
        }
        other => panic!("expected BorderColor, got {other:?}"),
    }
}
