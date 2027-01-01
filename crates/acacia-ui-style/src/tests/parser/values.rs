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
    match decl.parsed().unwrap() {
        CssProperty::Color(c) => {
            assert!((c.r() - 1.0).abs() < 0.01);
            assert!(c.g().abs() < 0.01);
            assert!(c.b().abs() < 0.01);
        }
        other => panic!("expected Color, got {:?}", other),
    }
}

#[test]
fn parse_hex_color_variants() {
    let css = ".x { color: #00ff00; background-color: #0000ff80; }";
    let sheet = parse_stylesheet(css).unwrap();
    match sheet.rules[0].declarations[0].parsed().unwrap() {
        CssProperty::Color(c) => {
            assert!(c.r().abs() < 0.01);
            assert!((c.g() - 1.0).abs() < 0.01);
            assert!(c.b().abs() < 0.01);
        }
        other => panic!("expected Color, got {:?}", other),
    }
    match sheet.rules[0].declarations[1].parsed().unwrap() {
        CssProperty::BackgroundColor(c) => {
            assert!(c.r().abs() < 0.01);
            assert!(c.g().abs() < 0.01);
            assert!((c.b() - 1.0).abs() < 0.01);
            assert!((c.a() - 0.502).abs() < 0.01);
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
    match sheet.rules[0].declarations[0].parsed().unwrap() {
        CssProperty::Color(_) => {}
        other => panic!("expected Color, got {:?}", other),
    }
}

#[test]
fn parse_zero_without_unit() {
    let css = ".x { padding-top: 0; }";
    let sheet = parse_stylesheet(css).unwrap();
    match sheet.rules[0].declarations[0].parsed().unwrap() {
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
    match sheet.rules[0].declarations[0].parsed().unwrap() {
        CssProperty::FontWeight(700) => {}
        other => panic!("expected FontWeight(700), got {:?}", other),
    }
}

#[test]
fn parse_hsl_red() {
    let css = ".x { color: hsl(0, 100%, 50%); }";
    let sheet = parse_stylesheet(css).unwrap();
    match sheet.rules[0].declarations[0].parsed().unwrap() {
        CssProperty::Color(c) => {
            assert!((c.r() - 1.0).abs() < 0.01, "r={}", c.r());
            assert!(c.g().abs() < 0.01, "g={}", c.g());
            assert!(c.b().abs() < 0.01, "b={}", c.b());
            assert!((c.a() - 1.0).abs() < 0.01, "a={}", c.a());
        }
        other => panic!("expected Color, got {:?}", other),
    }
}

#[test]
fn parse_hsl_green() {
    let css = ".x { color: hsl(120, 100%, 50%); }";
    let sheet = parse_stylesheet(css).unwrap();
    match sheet.rules[0].declarations[0].parsed().unwrap() {
        CssProperty::Color(c) => {
            assert!(c.r().abs() < 0.01, "r={}", c.r());
            assert!((c.g() - 1.0).abs() < 0.01, "g={}", c.g());
            assert!(c.b().abs() < 0.01, "b={}", c.b());
        }
        other => panic!("expected Color, got {:?}", other),
    }
}

#[test]
fn parse_hsl_blue() {
    let css = ".x { color: hsl(240, 100%, 50%); }";
    let sheet = parse_stylesheet(css).unwrap();
    match sheet.rules[0].declarations[0].parsed().unwrap() {
        CssProperty::Color(c) => {
            assert!(c.r().abs() < 0.01, "r={}", c.r());
            assert!(c.g().abs() < 0.01, "g={}", c.g());
            assert!((c.b() - 1.0).abs() < 0.01, "b={}", c.b());
        }
        other => panic!("expected Color, got {:?}", other),
    }
}

#[test]
fn parse_hsl_black() {
    let css = ".x { color: hsl(0, 0%, 0%); }";
    let sheet = parse_stylesheet(css).unwrap();
    match sheet.rules[0].declarations[0].parsed().unwrap() {
        CssProperty::Color(c) => {
            assert!(c.r().abs() < 0.01);
            assert!(c.g().abs() < 0.01);
            assert!(c.b().abs() < 0.01);
        }
        other => panic!("expected Color, got {:?}", other),
    }
}

#[test]
fn parse_hsl_white() {
    let css = ".x { color: hsl(0, 0%, 100%); }";
    let sheet = parse_stylesheet(css).unwrap();
    match sheet.rules[0].declarations[0].parsed().unwrap() {
        CssProperty::Color(c) => {
            assert!((c.r() - 1.0).abs() < 0.01);
            assert!((c.g() - 1.0).abs() < 0.01);
            assert!((c.b() - 1.0).abs() < 0.01);
        }
        other => panic!("expected Color, got {:?}", other),
    }
}

#[test]
fn parse_hsla_with_alpha() {
    let css = ".x { color: hsla(0, 100%, 50%, 0.5); }";
    let sheet = parse_stylesheet(css).unwrap();
    match sheet.rules[0].declarations[0].parsed().unwrap() {
        CssProperty::Color(c) => {
            assert!((c.r() - 1.0).abs() < 0.01, "r={}", c.r());
            assert!(c.g().abs() < 0.01, "g={}", c.g());
            assert!(c.b().abs() < 0.01, "b={}", c.b());
            assert!((c.a() - 0.5).abs() < 0.01, "a={}", c.a());
        }
        other => panic!("expected Color, got {:?}", other),
    }
}

#[test]
fn a_colour_alpha_reads_as_a_number_or_a_percentage() {
    for (css, alpha) in [
        (".x { color: rgb(255 0 0 / 40%); }", 0.4),
        (".x { color: rgba(255, 0, 0, 25%); }", 0.25),
        (".x { color: hsl(0 100% 50% / 60%); }", 0.6),
        (".x { color: rgb(255 0 0 / 0.75); }", 0.75),
    ] {
        match single_property(css) {
            CssProperty::Color(c) => assert!((c.a() - alpha).abs() < 1e-4, "{css}: a={}", c.a()),
            other => panic!("expected Color from {css}, got {other:?}"),
        }
    }
}

#[test]
fn parse_grid_template() {
    let css = ".x { grid-template-columns: 100px 1fr auto; }";
    let sheet = parse_stylesheet(css).unwrap();
    match sheet.rules[0].declarations[0].parsed().unwrap() {
        CssProperty::GridTemplateColumns(tracks) => {
            assert_eq!(tracks.len(), 3);
            assert_eq!(
                tracks[0],
                TrackComponent::Single(TrackSize::single(TrackBreadth::Px(100.0)))
            );
            assert_eq!(
                tracks[1],
                TrackComponent::Single(TrackSize::single(TrackBreadth::Fr(1.0)))
            );
            assert_eq!(
                tracks[2],
                TrackComponent::Single(TrackSize::single(TrackBreadth::Auto))
            );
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
        match sheet.rules[0].declarations[0].parsed().unwrap() {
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
        ("normal", AlignContent::Normal),
        ("start", AlignContent::Start),
        ("end", AlignContent::End),
    ] {
        match inline_longhand("align-content", value) {
            CssProperty::AlignContent(actual) => assert_eq!(actual, expected, "{value}"),
            other => panic!("expected AlignContent, got {other:?}"),
        }
    }
    assert_eq!(
        inline_longhand("width", "fit-content"),
        CssProperty::Width(LengthPercentageAuto::FitContent)
    );
    assert_eq!(
        inline_longhand("max-width", "none"),
        CssProperty::MaxWidth(LengthPercentageAuto::None)
    );
    assert_eq!(
        inline_longhand("flex-basis", "content"),
        CssProperty::FlexBasis(LengthPercentageAuto::Content)
    );
    assert_eq!(
        inline_longhand("justify-self", "self-start"),
        CssProperty::JustifySelf(Some(AlignItems::SelfStart))
    );
    assert!(parse_stylesheet_with_diagnostics(".x { max-width: auto; }").0.rules[0].declarations.is_empty());
    assert!(parse_stylesheet_with_diagnostics(".x { width: none; }").0.rules[0].declarations.is_empty());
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
            let (decls, diagnostics) = parse_inline_style_with_diagnostics(&format!("{name}: {value}"));
            assert!(decls.is_empty(), "`{name}: {value}` must be refused");
            assert_eq!(diagnostics.len(), 1, "`{name}: {value}` must emit diagnostic");
            assert_eq!(diagnostics[0].reason, CssDropReason::UnsupportedValue);
        }
    }
}

#[test]
fn parses_both_box_sizing_keywords() {
    for (value, expected) in [
        ("content-box", BoxSizing::ContentBox),
        ("border-box", BoxSizing::BorderBox),
    ] {
        match inline_longhand("box-sizing", value) {
            CssProperty::BoxSizing(actual) => assert_eq!(actual, expected, "{value}"),
            other => panic!("expected BoxSizing, got {other:?}"),
        }
    }
}

/// The ratio a declaration computes to, or `None` for `auto`.
fn aspect_ratio(value: &str) -> Option<f32> {
    match inline_longhand("aspect-ratio", value) {
        CssProperty::AspectRatio(ratio) => ratio,
        other => panic!("expected AspectRatio, got {other:?}"),
    }
}

/// A `<ratio>` is reduced to one width-to-height number here, so the two
/// spellings of the same ratio are one computed value and layout never divides.
#[test]
fn an_aspect_ratio_reduces_to_one_width_to_height_number() {
    assert_eq!(aspect_ratio("auto"), None);
    assert_eq!(aspect_ratio("1"), Some(1.0));
    assert_eq!(aspect_ratio("2 / 1"), Some(2.0));

    let sixteen_by_nine = aspect_ratio("16 / 9").expect("16 / 9 is a ratio");
    assert!(
        (sixteen_by_nine - 16.0 / 9.0).abs() < 1e-6,
        "got {sixteen_by_nine}"
    );
    let written_out = aspect_ratio("1.7777778").expect("a bare number is a ratio");
    assert!(
        (sixteen_by_nine - written_out).abs() < 1e-6,
        "`16 / 9` and its decimal must compute to the same ratio"
    );
}

/// A degenerate ratio would make a box collapse, and `auto && <ratio>` is a
/// second ratio per box that layout here cannot express. Both are refused
/// rather than stored half-applied, and the authored path refuses the trailing
/// half of `auto 16 / 9` instead of accepting `auto` and dropping the rest.
#[test]
fn a_degenerate_or_unsupported_aspect_ratio_is_refused() {
    for value in ["0", "-2", "16 / 0", "1 / -1", "auto 16 / 9", "16 /"] {
        let css = format!(".x {{ aspect-ratio: {value}; }}");
        let (sheet, diags) = parse_stylesheet_with_diagnostics(&css);
        assert!(
            sheet.rules[0].declarations.is_empty(),
            "`aspect-ratio: {value}` must be refused"
        );
        assert!(!diags.is_empty(), "`aspect-ratio: {value}` must say why");
    }
}

#[test]
fn an_unsupported_box_sizing_keyword_is_dropped_with_a_reason() {
    let (sheet, diags) = parse_stylesheet_with_diagnostics(".x { box-sizing: padding-box; }");
    assert!(sheet.rules[0].declarations.is_empty());
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].reason, CssDropReason::UnsupportedValue);
    assert_eq!(diags[0].property.as_deref(), Some("box-sizing"));
}

#[test]
fn parses_every_white_space_keyword() {
    for (css, expected) in [
        ("normal", WhiteSpace::Normal),
        ("nowrap", WhiteSpace::Nowrap),
        ("pre", WhiteSpace::Pre),
        ("pre-wrap", WhiteSpace::PreWrap),
        ("pre-line", WhiteSpace::PreLine),
        ("break-spaces", WhiteSpace::BreakSpaces),
    ] {
        let sheet = parse_stylesheet(&format!(".x {{ white-space: {css}; }}")).unwrap();
        match sheet.rules[0].declarations[0].parsed().unwrap() {
            CssProperty::WhiteSpace(mode) => assert_eq!(*mode, expected, "{css}"),
            other => panic!("expected WhiteSpace, got {other:?}"),
        }
    }
}

#[test]
fn invalid_white_space_value_reported() {
    let (sheet, diags) = parse_stylesheet_with_diagnostics(".x { white-space: banana; }");
    assert!(sheet.rules[0].declarations.is_empty());
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].reason, CssDropReason::UnsupportedValue);
    assert_eq!(diags[0].property.as_deref(), Some("white-space"));
}

/// The three axes the rest of the engine reads off the mode, kept in one place
/// so a new keyword cannot be added without deciding all three.
#[test]
fn white_space_modes_report_their_semantics() {
    for (mode, breaks, spaces, wraps) in [
        (WhiteSpace::Normal, false, false, true),
        (WhiteSpace::Nowrap, false, false, false),
        (WhiteSpace::Pre, true, true, false),
        (WhiteSpace::PreWrap, true, true, true),
        (WhiteSpace::PreLine, true, false, true),
        (WhiteSpace::BreakSpaces, true, true, true),
    ] {
        assert_eq!(mode.preserves_breaks(), breaks, "{mode:?} breaks");
        assert_eq!(mode.preserves_spaces(), spaces, "{mode:?} spaces");
        assert_eq!(mode.wraps(), wraps, "{mode:?} wraps");
    }
}

#[test]
fn parses_letter_spacing_as_normal_or_a_signed_length() {
    for (css, expected) in [
        ("normal", TextSpacing::Normal),
        ("0", TextSpacing::Px(0.0)),
        ("2px", TextSpacing::Px(2.0)),
        ("-1.5px", TextSpacing::Px(-1.5)),
    ] {
        let sheet = parse_stylesheet(&format!(".x {{ letter-spacing: {css}; }}")).unwrap();
        match sheet.rules[0].declarations[0].parsed().unwrap() {
            CssProperty::LetterSpacing(value) => assert_eq!(*value, expected, "{css}"),
            other => panic!("expected LetterSpacing, got {other:?}"),
        }
    }
}

/// Tracking has no percentage form, so a percentage is dropped rather than
/// silently read as pixels.
#[test]
fn invalid_letter_spacing_values_reported() {
    for css in ["banana", "50%"] {
        let (sheet, diags) =
            parse_stylesheet_with_diagnostics(&format!(".x {{ letter-spacing: {css}; }}"));
        assert!(sheet.rules[0].declarations.is_empty(), "{css}");
        assert_eq!(diags.len(), 1, "{css}");
        assert_eq!(diags[0].reason, CssDropReason::UnsupportedValue);
        assert_eq!(diags[0].property.as_deref(), Some("letter-spacing"));
    }
}

#[test]
fn normal_letter_spacing_is_zero_tracking() {
    assert_eq!(TextSpacing::Normal.resolve(), 0.0);
    assert_eq!(TextSpacing::Px(2.5).resolve(), 2.5);
    assert_eq!(TextSpacing::Px(-1.0).resolve(), -1.0);
}

/// `word-spacing` shares its grammar with `letter-spacing`, so it accepts the
/// same values and lands in its own declaration.
#[test]
fn parses_word_spacing_as_normal_or_a_signed_length() {
    for (css, expected) in [
        ("normal", TextSpacing::Normal),
        ("0", TextSpacing::Px(0.0)),
        ("4px", TextSpacing::Px(4.0)),
        ("-2px", TextSpacing::Px(-2.0)),
    ] {
        let sheet = parse_stylesheet(&format!(".x {{ word-spacing: {css}; }}")).unwrap();
        match sheet.rules[0].declarations[0].parsed().unwrap() {
            CssProperty::WordSpacing(value) => assert_eq!(*value, expected, "{css}"),
            other => panic!("expected WordSpacing, got {other:?}"),
        }
    }
}

#[test]
fn invalid_word_spacing_values_reported() {
    for css in ["banana", "50%"] {
        let (sheet, diags) =
            parse_stylesheet_with_diagnostics(&format!(".x {{ word-spacing: {css}; }}"));
        assert!(sheet.rules[0].declarations.is_empty(), "{css}");
        assert_eq!(diags.len(), 1, "{css}");
        assert_eq!(diags[0].reason, CssDropReason::UnsupportedValue);
        assert_eq!(diags[0].property.as_deref(), Some("word-spacing"));
    }
}

#[test]
fn text_decoration_style_keywords_parse() {
    for (css, expected) in [
        ("solid", TextDecorationStyle::Solid),
        ("double", TextDecorationStyle::Double),
        ("dotted", TextDecorationStyle::Dotted),
        ("dashed", TextDecorationStyle::Dashed),
        ("wavy", TextDecorationStyle::Wavy),
    ] {
        match inline_longhand("text-decoration-style", css) {
            CssProperty::TextDecorationStyle(value) => assert_eq!(value, expected, "{css}"),
            other => panic!("expected TextDecorationStyle, got {other:?}"),
        }
    }
}

#[test]
fn a_style_no_rule_is_drawn_in_is_reported() {
    let (sheet, diags) =
        parse_stylesheet_with_diagnostics(".x { text-decoration-style: squiggly; }");
    assert!(sheet.rules[0].declarations.is_empty());
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].reason, CssDropReason::UnsupportedValue);
    assert_eq!(diags[0].property.as_deref(), Some("text-decoration-style"));
}

#[test]
fn direction_keywords_parse() {
    for (css, expected) in [("ltr", Direction::Ltr), ("rtl", Direction::Rtl)] {
        match inline_longhand("direction", css) {
            CssProperty::Direction(value) => assert_eq!(value, expected, "{css}"),
            other => panic!("expected Direction, got {other:?}"),
        }
    }
}

#[test]
fn a_direction_nobody_can_lay_text_out_in_is_reported() {
    for invalid in ["auto", "sideways"] {
        let (sheet, diags) = parse_stylesheet_with_diagnostics(&format!(".x {{ direction: {invalid}; }}"));
        assert!(sheet.rules[0].declarations.is_empty(), "{invalid}");
        assert_eq!(diags.len(), 1, "{invalid}");
        assert_eq!(diags[0].reason, CssDropReason::UnsupportedValue, "{invalid}");
        assert_eq!(diags[0].property.as_deref(), Some("direction"), "{invalid}");
    }
}

#[test]
fn text_transform_keywords_parse() {
    for (css, expected) in [
        ("none", TextTransform::None),
        ("uppercase", TextTransform::Uppercase),
        ("lowercase", TextTransform::Lowercase),
        ("capitalize", TextTransform::Capitalize),
    ] {
        match inline_longhand("text-transform", css) {
            CssProperty::TextTransform(value) => assert_eq!(value, expected, "{css}"),
            other => panic!("expected TextTransform, got {other:?}"),
        }
    }
}

#[test]
fn a_case_nobody_can_render_text_in_is_reported() {
    let (sheet, diags) = parse_stylesheet_with_diagnostics(".x { text-transform: full-width; }");
    assert!(sheet.rules[0].declarations.is_empty());
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].reason, CssDropReason::UnsupportedValue);
    assert_eq!(diags[0].property.as_deref(), Some("text-transform"));
}

#[test]
fn font_style_keywords_parse() {
    for (css, expected) in [
        ("normal", FontStyle::Normal),
        ("italic", FontStyle::Italic),
        ("oblique", FontStyle::Oblique),
    ] {
        match inline_longhand("font-style", css) {
            CssProperty::FontStyle(value) => assert_eq!(value, expected, "{css}"),
            other => panic!("expected FontStyle, got {other:?}"),
        }
    }
}

#[test]
fn a_slant_nobody_can_set_text_in_is_reported() {
    let (sheet, diags) = parse_stylesheet_with_diagnostics(".x { font-style: slanted; }");
    assert!(sheet.rules[0].declarations.is_empty());
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].reason, CssDropReason::UnsupportedValue);
    assert_eq!(diags[0].property.as_deref(), Some("font-style"));
}

#[test]
fn an_oblique_angle_is_dropped_rather_than_read_as_the_bare_keyword() {
    let (sheet, diags) = parse_stylesheet_with_diagnostics(".x { font-style: oblique 30deg; }");
    assert!(sheet.rules[0].declarations.is_empty());
    assert_eq!(diags.len(), 1);
}

#[test]
fn parses_css_color_4_spaces_and_syntaxes() {
    let close = |c: Color, expected: [f32; 4]| {
        (c.r() - expected[0]).abs() < 0.02
            && (c.g() - expected[1]).abs() < 0.02
            && (c.b() - expected[2]).abs() < 0.02
            && (c.a() - expected[3]).abs() < 0.02
    };

    for (css, expected) in [
        ("rgb(100%, 0%, 50%)", [1.0, 0.0, 0.5, 1.0]),
        ("rgb(100% 0 50% / 50%)", [1.0, 0.0, 0.5, 0.5]),
        ("rgb(none 255 none)", [0.0, 1.0, 0.0, 1.0]),
        ("hsl(120deg, 100%, 50%)", [0.0, 1.0, 0.0, 1.0]),
        ("hsl(200grad 100 50 / 0.25)", [0.0, 1.0, 1.0, 0.25]),
        ("hsl(none 100% 50%)", [1.0, 0.0, 0.0, 1.0]),
        ("hwb(0deg 0% 0%)", [1.0, 0.0, 0.0, 1.0]),
        ("hwb(120deg 20% 20% / 50%)", [0.2, 0.8, 0.2, 0.5]),
        ("hwb(240deg 20% 20%)", [0.2, 0.2, 0.8, 1.0]),
        ("oklab(1 0 0)", [1.0, 1.0, 1.0, 1.0]),
        ("oklab(0 0 0 / 0.4)", [0.0, 0.0, 0.0, 0.4]),
        ("oklch(0.62796 0.25768 29.23deg)", [1.0, 0.0, 0.0, 1.0]),
        ("oklch(0.45201 0.31321 264.05deg)", [0.0, 0.0, 1.0, 1.0]),
        ("color(srgb 1 0.5 0 / 80%)", [1.0, 0.5, 0.0, 0.8]),
        ("color(srgb-linear 1 0 0)", [1.0, 0.0, 0.0, 1.0]),
        ("color(srgb-linear 0.21404 0.21404 0.21404)", [0.5, 0.5, 0.5, 1.0]),
        // sRGB red and the D65 white point, as CIE XYZ.
        ("color(xyz-d65 0.41239 0.21264 0.01933)", [1.0, 0.0, 0.0, 1.0]),
        ("color(xyz 0.95047 1 1.08883)", [1.0, 1.0, 1.0, 1.0]),
    ] {
        match inline_longhand("color", css) {
            CssProperty::Color(c) => assert!(close(c, expected), "`{css}` parsed to {c:?}"),
            other => panic!("expected Color from `{css}`, got {other:?}"),
        }
    }

    for invalid in [
        "rgb(100%, 0, 0)",
        "hwb(0deg, 0%, 0%)",
        "color(unknown-space 1 0 0)",
        "color(a98-rgb 1 0 0)",
        "color(display-p3-linear 1 0 0)",
        "lab(50% 40 59)",
        "lch(50% 40 30)",
        "rgb(255 0 0, 0.5)",
    ] {
        assert!(
            properties(&format!(".x {{ color: {invalid}; }}")).is_empty(),
            "`{invalid}` must be refused"
        );
    }
}

#[test]
fn parses_color_mix_spaces_and_hue_interpolation() {
    let close = |c: Color, expected: [f32; 4]| {
        (c.r() - expected[0]).abs() < 0.02
            && (c.g() - expected[1]).abs() < 0.02
            && (c.b() - expected[2]).abs() < 0.02
            && (c.a() - expected[3]).abs() < 0.02
    };

    for (css, expected) in [
        ("color-mix(in srgb, red, blue)", [0.5, 0.0, 0.5, 1.0]),
        ("color-mix(in srgb, 25% red, blue)", [0.25, 0.0, 0.75, 1.0]),
        ("color-mix(in srgb, red, blue 25%)", [0.75, 0.0, 0.25, 1.0]),
        ("color-mix(in srgb, red 20%, blue 20%)", [0.5, 0.0, 0.5, 0.4]),
        ("color-mix(in srgb-linear, red, black)", [0.735, 0.0, 0.0, 1.0]),
        (
            "color-mix(in hsl shorter hue, hsl(120deg 100% 50%), hsl(240deg 100% 50%))",
            [0.0, 1.0, 1.0, 1.0],
        ),
        (
            "color-mix(in hsl longer hue, hsl(120deg 100% 50%), hsl(240deg 100% 50%))",
            [1.0, 0.0, 0.0, 1.0],
        ),
        (
            "color-mix(in hsl increasing hue, hsl(240deg 100% 50%), hsl(120deg 100% 50%))",
            [1.0, 0.0, 0.0, 1.0],
        ),
        (
            "color-mix(in hsl decreasing hue, hsl(120deg 100% 50%), hsl(240deg 100% 50%))",
            [1.0, 0.0, 0.0, 1.0],
        ),
        // Powerless hue on white carries forward red's hue cleanly.
        ("color-mix(in hsl, red, white)", [0.875, 0.625, 0.625, 1.0]),
        // Recursive color-mix (`lime` is #00ff00, whereas CSS `green` is #008000).
        (
            "color-mix(in srgb, color-mix(in srgb, red, lime), white)",
            [0.75, 0.75, 0.5, 1.0],
        ),
    ] {
        match inline_longhand("color", css) {
            CssProperty::Color(c) => assert!(close(c, expected), "`{css}` -> {c:?}"),
            other => panic!("expected Color from `{css}`, got {other:?}"),
        }
    }

    // Oklab interpolation differs from sRGB interpolation.
    let CssProperty::Color(oklab_mix) = inline_longhand("color", "color-mix(in oklab, red, blue)") else {
        panic!("expected oklab color-mix");
    };
    assert!(oklab_mix.r() > 0.5 && oklab_mix.b() > 0.5);

    for invalid in [
        "color-mix(in srgb longer hue, red, blue)",
        "color-mix(in oklch longer, red, blue)",
        "color-mix(in srgb, red 0%, blue 0%)",
        "color-mix(in srgb, red 150%, blue)",
    ] {
        assert!(
            properties(&format!(".x {{ color: {invalid}; }}")).is_empty(),
            "`{invalid}` must be refused"
        );
    }
}

#[test]
fn color_mix_with_zero_interpolated_alpha_avoids_nan() {
    let CssProperty::Color(mixed) = inline_longhand(
        "color",
        "color-mix(in srgb, rgb(255 0 0 / 0), rgb(0 0 255 / 0))",
    ) else {
        panic!("expected Color from color-mix");
    };
    assert!((mixed.r() - 0.5).abs() < 1e-5, "r = {}", mixed.r());
    assert!(mixed.g().abs() < 1e-5, "g = {}", mixed.g());
    assert!((mixed.b() - 0.5).abs() < 1e-5, "b = {}", mixed.b());
    assert!(mixed.a().abs() < 1e-5, "a = {}", mixed.a());
}

#[test]
fn color_mix_in_hwb_interpolates_hue_whiteness_and_blackness() {
    let close = |c: Color, expected: [f32; 4]| {
        (c.r() - expected[0]).abs() < 0.02
            && (c.g() - expected[1]).abs() < 0.02
            && (c.b() - expected[2]).abs() < 0.02
            && (c.a() - expected[3]).abs() < 0.02
    };
    for (css, expected) in [
        (
            "color-mix(in hwb, hwb(120deg 20% 20%), hwb(240deg 20% 20%))",
            [0.2, 0.8, 0.8, 1.0],
        ),
        ("color-mix(in hwb, red, white)", [1.0, 0.5, 0.5, 1.0]),
    ] {
        match inline_longhand("color", css) {
            CssProperty::Color(c) => assert!(close(c, expected), "`{css}` -> {c:?}"),
            other => panic!("expected Color from `{css}`, got {other:?}"),
        }
    }
}

#[test]
fn oklab_near_srgb_gamut_clips_within_jnd() {
    let CssProperty::Color(c) = inline_longhand("color", "oklab(0.9 -0.14 -0.06)") else {
        panic!("expected Color from oklab");
    };
    assert!((c.r() - 0.054_347_9).abs() < 1e-5, "r = {}", c.r());
    assert!((c.g() - 0.983_288_7).abs() < 1e-5, "g = {}", c.g());
    assert!((c.b() - 1.0).abs() < 1e-5, "b = {}", c.b());
    assert!((c.a() - 1.0).abs() < 1e-5, "a = {}", c.a());
}
