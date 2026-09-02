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

    // `flex` expands in place, so the shorthand never reaches the cascade and
    // the declarations around it keep their authored order.
    assert_eq!(
        properties(css),
        vec![
            CssProperty::LineHeight(LineHeight::Px(24.0)),
            CssProperty::AlignSelf(Some(AlignItems::Center)),
            CssProperty::FlexGrow(1.0),
            CssProperty::FlexShrink(1.0),
            CssProperty::FlexBasis(LengthPercentageAuto::Percent(0.0)),
            CssProperty::ZIndex(ZIndex::Integer(20)),
        ]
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
fn parses_align_content_keywords() {
    for (value, expected) in [
        ("flex-start", AlignContent::FlexStart),
        ("flex-end", AlignContent::FlexEnd),
        ("center", AlignContent::Center),
        ("space-between", AlignContent::SpaceBetween),
        ("space-around", AlignContent::SpaceAround),
        ("space-evenly", AlignContent::SpaceEvenly),
        ("stretch", AlignContent::Stretch),
    ] {
        match inline_longhand("align-content", value) {
            CssProperty::AlignContent(actual) => assert_eq!(actual, expected, "{value}"),
            other => panic!("expected AlignContent, got {other:?}"),
        }
    }
}

#[test]
fn an_align_content_keyword_outside_the_grammar_is_dropped_with_a_reason() {
    let (sheet, diags) = parse_stylesheet_with_diagnostics(".x { align-content: middle; }");
    assert!(sheet.rules[0].declarations.is_empty());
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].reason, CssDropReason::UnsupportedValue);
    assert_eq!(diags[0].property.as_deref(), Some("align-content"));
}

/// The one length an axis-gap declaration computes to.
fn gap_value(name: &str, value: &str) -> LengthPercentage {
    match inline_longhand(name, value) {
        CssProperty::RowGap(length) | CssProperty::ColumnGap(length) => length,
        other => panic!("expected an axis gap, got {other:?}"),
    }
}

/// `normal` is zero in both layout modes this engine has, so it computes to a
/// length like every other accepted value instead of surviving as a keyword.
#[test]
fn axis_gaps_accept_normal_lengths_and_percentages() {
    for name in ["row-gap", "column-gap"] {
        assert_eq!(gap_value(name, "normal"), LengthPercentage::Px(0.0));
        assert_eq!(gap_value(name, "0"), LengthPercentage::Px(0.0));
        assert_eq!(gap_value(name, "12px"), LengthPercentage::Px(12.0));
        assert_eq!(gap_value(name, "25%"), LengthPercentage::Percent(25.0));
    }
}

#[test]
fn a_negative_axis_gap_is_refused() {
    for name in ["row-gap", "column-gap"] {
        for value in ["-4px", "-10%"] {
            assert!(
                parse_inline_declaration(name, value).is_empty(),
                "`{name}: {value}` must be refused"
            );
        }
    }
}
