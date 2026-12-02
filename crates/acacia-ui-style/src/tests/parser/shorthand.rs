#[test]
fn parse_per_side_border_colors() {
    let css = ".x { border-top-color: #ff0000; border-right-color: #00ff00; \
               border-bottom-color: #0000ff; border-left-color: #ffffff; }";
    let sheet = parse_stylesheet(css).unwrap();
    let props: Vec<_> = sheet.rules[0]
        .declarations
        .iter()
        .map(|d| d.parsed().unwrap().clone())
        .collect();
    assert!(matches!(props[0], CssProperty::BorderTopColor(c) if (c.r - 1.0).abs() < 0.01));
    assert!(matches!(props[1], CssProperty::BorderRightColor(c) if (c.g - 1.0).abs() < 0.01));
    assert!(matches!(props[2], CssProperty::BorderBottomColor(c) if (c.b - 1.0).abs() < 0.01));
    assert!(matches!(props[3], CssProperty::BorderLeftColor(c) if (c.r - 1.0).abs() < 0.01));
}

/// The four per-side colors a `border-color` expansion writes, in the
/// top/right/bottom/left order the cascade applies them.
fn border_colors(css: &str) -> Vec<Color> {
    let props = properties(css);
    assert_eq!(props.len(), 4, "border-color expands to four longhands");
    props
        .into_iter()
        .enumerate()
        .map(|(index, property)| match (index, property) {
            (0, CssProperty::BorderTopColor(c))
            | (1, CssProperty::BorderRightColor(c))
            | (2, CssProperty::BorderBottomColor(c))
            | (3, CssProperty::BorderLeftColor(c)) => c,
            (_, other) => panic!("expected border color longhand {index}, got {other:?}"),
        })
        .collect()
}

#[test]
fn parse_border_color_shorthand_one_value_fills_all_sides() {
    for c in border_colors(".x { border-color: red; }") {
        assert!((c.r - 1.0).abs() < 0.01 && c.g.abs() < 0.01 && c.b.abs() < 0.01);
    }
}

#[test]
fn parse_border_image_slice_single_number_fills_all_sides() {
    match single_property(".x { border-image-slice: 30; }") {
        CssProperty::BorderImageSlice((sides, fill)) => {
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
        CssProperty::BorderImageSlice((sides, fill)) => {
            assert!(fill);
            assert_eq!(sides.top, BorderImageSliceValue::Percent(25.0));
        }
        other => panic!("expected BorderImageSlice, got {other:?}"),
    }
}

#[test]
fn parse_border_image_slice_fill_before_values() {
    match single_property(".x { border-image-slice: fill 10 20; }") {
        CssProperty::BorderImageSlice((sides, fill)) => {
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
        CssProperty::BorderImageSlice((sides, _)) => {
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
        CssProperty::BorderImageRepeat(BorderImageRepeat::Stretch)
    ));

    let (sheet, diagnostics) =
        parse_stylesheet_with_diagnostics(".x { border-image-repeat: round space; }");
    assert!(sheet.rules[0].declarations.is_empty());
    assert_eq!(diagnostics.len(), 1);
}

/// The border-image the shorthand expands into: every longhand it writes,
/// folded back together the way the cascade folds them.
fn border_image(css: &str) -> BorderImage {
    let props = properties(css);
    assert_eq!(props.len(), 4, "border-image expands to four longhands");
    let mut value = BorderImage::default();
    for property in props {
        match property {
            CssProperty::BorderImageSource(source) => value.source = source,
            CssProperty::BorderImageSlice((sides, fill)) => {
                value.slice = sides;
                value.fill = fill;
            }
            CssProperty::BorderImageWidth(sides) => value.width = sides,
            CssProperty::BorderImageRepeat(BorderImageRepeat::Stretch) => {}
            other => panic!("expected a border-image longhand, got {other:?}"),
        }
    }
    value
}

#[test]
fn parse_border_image_shorthand_source_slice_fill() {
    let bi = border_image(".x { border-image: url(\"ui/frame.png\") 30 fill; }");
    assert_eq!(bi.source, "ui/frame.png");
    assert!(bi.fill);
    assert_eq!(bi.slice.top, BorderImageSliceValue::Number(30.0));
    // width unspecified -> initial `auto`.
    assert_eq!(bi.width.top, BorderImageWidthValue::Auto);
}

#[test]
fn parse_border_image_shorthand_slice_slash_width() {
    let bi = border_image(".x { border-image: url(\"f.png\") 12 24 / 6px 8px; }");
    assert_eq!(bi.slice.top, BorderImageSliceValue::Number(12.0));
    assert_eq!(bi.slice.right, BorderImageSliceValue::Number(24.0));
    assert_eq!(bi.width.top, BorderImageWidthValue::Px(6.0));
    assert_eq!(bi.width.right, BorderImageWidthValue::Px(8.0));
}

#[test]
fn parse_border_image_shorthand_with_outset_and_stretch() {
    let bi = border_image(".x { border-image: url(\"f.png\") 30 fill / 30px / 4 stretch; }");
    assert!(bi.fill);
    assert_eq!(bi.width.top, BorderImageWidthValue::Px(30.0));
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
    let colors = border_colors(".x { border-color: #ff0000 #00ff00; }");
    assert!((colors[0].r - 1.0).abs() < 0.01, "top red");
    assert!((colors[1].g - 1.0).abs() < 0.01, "right green");
    assert!((colors[2].r - 1.0).abs() < 0.01, "bottom red");
    assert!((colors[3].g - 1.0).abs() < 0.01, "left green");
}

#[test]
fn flex_shorthand_expands_to_its_three_longhands() {
    for (value, grow, shrink, basis) in [
        ("none", 0.0, 0.0, LengthPercentageAuto::Auto),
        ("auto", 1.0, 1.0, LengthPercentageAuto::Auto),
        ("initial", 0.0, 1.0, LengthPercentageAuto::Auto),
        ("2", 2.0, 1.0, LengthPercentageAuto::Percent(0.0)),
        ("2 3 20px", 2.0, 3.0, LengthPercentageAuto::Px(20.0)),
    ] {
        assert_eq!(
            properties(&format!(".x {{ flex: {value}; }}")),
            vec![
                CssProperty::FlexGrow(grow),
                CssProperty::FlexShrink(shrink),
                CssProperty::FlexBasis(basis),
            ],
            "flex: {value}"
        );
    }
}

#[test]
fn shorthand_expands_in_place_so_a_later_longhand_wins() {
    // The expansion lands exactly where the shorthand was authored: a longhand
    // after it overrides that one side, and a longhand before it is overridden
    // by every side the shorthand writes.
    assert_eq!(
        properties(".x { margin: 4px; margin-left: 10px; }"),
        vec![
            CssProperty::MarginTop(LengthPercentageAuto::Px(4.0)),
            CssProperty::MarginRight(LengthPercentageAuto::Px(4.0)),
            CssProperty::MarginBottom(LengthPercentageAuto::Px(4.0)),
            CssProperty::MarginLeft(LengthPercentageAuto::Px(4.0)),
            CssProperty::MarginLeft(LengthPercentageAuto::Px(10.0)),
        ]
    );
    assert_eq!(
        properties(".x { margin-left: 10px; margin: 4px; }"),
        vec![
            CssProperty::MarginLeft(LengthPercentageAuto::Px(10.0)),
            CssProperty::MarginTop(LengthPercentageAuto::Px(4.0)),
            CssProperty::MarginRight(LengthPercentageAuto::Px(4.0)),
            CssProperty::MarginBottom(LengthPercentageAuto::Px(4.0)),
            CssProperty::MarginLeft(LengthPercentageAuto::Px(4.0)),
        ]
    );
}

#[test]
fn runtime_declaration_expands_a_shorthand_into_longhands() {
    let longhands: Vec<CssProperty> = presentation_declarations("padding", "2px 4px")
        .expect("`padding: 2px 4px` is a value the grammar accepts")
        .iter()
        .map(|d| {
            d.value
                .compute(&CustomProperties::default(), &units::Context::default())
                .expect("a padding value")
                .value
                .into_owned()
        })
        .collect();
    assert_eq!(
        longhands,
        vec![
            CssProperty::PaddingTop(LengthPercentage::Px(2.0)),
            CssProperty::PaddingRight(LengthPercentage::Px(4.0)),
            CssProperty::PaddingBottom(LengthPercentage::Px(2.0)),
            CssProperty::PaddingLeft(LengthPercentage::Px(4.0)),
        ]
    );
}

#[test]
fn important_reaches_every_longhand_a_shorthand_expands_to() {
    let declarations = presentation_declarations("margin", "1px !important")
        .expect("`margin: 1px` is a value the grammar accepts");
    assert_eq!(declarations.len(), 4);
    assert!(declarations.iter().all(|d| d.important));

    let sheet = parse_stylesheet(".x { border-width: 2px !important; }").unwrap();
    assert_eq!(sheet.rules[0].declarations.len(), 4);
    assert!(sheet.rules[0].declarations.iter().all(|d| d.important));
}

#[test]
fn unparseable_shorthand_expands_to_nothing_and_is_reported_once() {
    let (sheet, diagnostics) = parse_stylesheet_with_diagnostics(".x { margin: banana; }");
    assert!(sheet.rules[0].declarations.is_empty());
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].reason, CssDropReason::UnsupportedValue);
    assert_eq!(diagnostics[0].property.as_deref(), Some("margin"));

    // A shorthand that says the same thing for every element is read where it
    // is written, so the surface that wrote it is told rather than left waiting.
    assert_eq!(
        presentation_declarations("margin", "banana"),
        Err(crate::specified::PresentationRefusal::UnsupportedValue),
        "a runtime shorthand the grammar refuses writes nothing"
    );
}

/// The two axis lengths a `gap` expansion writes, in the row/column order the
/// cascade applies them.
fn axis_gaps(css: &str) -> (LengthPercentage, LengthPercentage) {
    let props = properties(css);
    assert_eq!(props.len(), 2, "gap expands to two longhands");
    match (&props[0], &props[1]) {
        (CssProperty::RowGap(row), CssProperty::ColumnGap(column)) => (*row, *column),
        other => panic!("expected row-gap then column-gap, got {other:?}"),
    }
}

#[test]
fn parse_gap_shorthand_one_value_fills_both_axes() {
    assert_eq!(
        axis_gaps(".x { gap: 6px; }"),
        (LengthPercentage::Px(6.0), LengthPercentage::Px(6.0))
    );
}

#[test]
fn parse_gap_shorthand_two_values_are_row_then_column() {
    assert_eq!(
        axis_gaps(".x { gap: 4px 8px; }"),
        (LengthPercentage::Px(4.0), LengthPercentage::Px(8.0))
    );
    assert_eq!(
        axis_gaps(".x { gap: normal 25%; }"),
        (LengthPercentage::Px(0.0), LengthPercentage::Percent(25.0))
    );
}

#[test]
fn an_invalid_gap_shorthand_writes_no_axis() {
    let (sheet, diags) = parse_stylesheet_with_diagnostics(".x { gap: -4px; }");
    assert!(sheet.rules[0].declarations.is_empty());
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].reason, CssDropReason::UnsupportedValue);
    assert_eq!(diags[0].property.as_deref(), Some("gap"));

    // A rejected second value drops the whole declaration, so a half-parsed
    // shorthand never writes one axis and leaves the other at its initial.
    let (sheet, _) = parse_stylesheet_with_diagnostics(".x { gap: 4px -8px; }");
    assert!(sheet.rules[0].declarations.is_empty());
}

/// The drawn style a `text-decoration` expansion writes.
fn decoration_style(css: &str) -> TextDecorationStyle {
    let props = properties(css);
    match props.last() {
        Some(CssProperty::TextDecorationStyle(style)) => *style,
        other => panic!("expected a decoration style last, got {other:?}"),
    }
}

#[test]
fn the_text_decoration_shorthand_reads_a_style_wherever_it_is_written() {
    assert_eq!(
        decoration_style(".x { text-decoration: underline wavy; }"),
        TextDecorationStyle::Wavy
    );
    assert_eq!(
        decoration_style(".x { text-decoration: dotted underline; }"),
        TextDecorationStyle::Dotted
    );
    assert_eq!(
        decoration_style(".x { text-decoration: underline dashed 2px red; }"),
        TextDecorationStyle::Dashed
    );
    // A part left out of a shorthand resets to its initial value, so text a
    // later rule decorates is drawn solid again.
    assert_eq!(
        decoration_style(".x { text-decoration: underline red; }"),
        TextDecorationStyle::Solid
    );
}

#[test]
fn a_text_decoration_shorthand_naming_two_styles_writes_nothing() {
    let (sheet, diags) = parse_stylesheet_with_diagnostics(".x { text-decoration: wavy dotted; }");
    assert!(sheet.rules[0].declarations.is_empty());
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].reason, CssDropReason::UnsupportedValue);
    assert_eq!(diags[0].property.as_deref(), Some("text-decoration"));
}

/// `overflow` writes both axes, so a stylesheet that names one value still
/// says what the box does in either direction.
#[test]
fn parse_overflow_shorthand_one_value_sets_both_axes() {
    assert_eq!(
        properties(".x { overflow: hidden; }"),
        vec![
            CssProperty::OverflowX(Overflow::Hidden),
            CssProperty::OverflowY(Overflow::Hidden),
        ]
    );
}

#[test]
fn parse_overflow_shorthand_takes_the_x_axis_first() {
    assert_eq!(
        properties(".x { overflow: clip scroll; }"),
        vec![
            CssProperty::OverflowX(Overflow::Clip),
            CssProperty::OverflowY(Overflow::Scroll),
        ]
    );
}

#[test]
fn parse_overflow_axes_are_authored_separately() {
    assert_eq!(
        properties(".x { overflow-y: auto; overflow-x: visible; }"),
        vec![
            CssProperty::OverflowY(Overflow::Auto),
            CssProperty::OverflowX(Overflow::Visible),
        ]
    );
}

#[test]
fn parse_overflow_rejects_a_keyword_no_axis_accepts() {
    assert!(parse_stylesheet(".x { overflow: sideways; }")
        .unwrap()
        .rules[0]
        .declarations
        .iter()
        .all(|declaration| declaration.parsed().is_none()));
}

#[test]
fn all_shorthand_accepts_only_css_wide_keywords_and_excludes_direction() {
    for kw in ["initial", "inherit", "unset", "revert"] {
        let decls = presentation_declarations("all", kw).expect("`all` accepts CSS-wide keywords");
        let direction = crate::property::registry::longhand_id("direction").unwrap();
        assert!(decls.iter().all(|d| d.longhand() != Some(direction)));
    }
    for invalid in ["10px", "auto", "none", "ltr"] {
        assert_eq!(
            presentation_declarations("all", invalid),
            Err(crate::specified::PresentationRefusal::UnsupportedValue)
        );
    }
}
