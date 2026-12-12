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
    assert!(matches!(
        props[0],
        CssProperty::BorderTopColor(ColorOrCurrent::Color(c)) if (c.r - 1.0).abs() < 0.01
    ));
    assert!(matches!(
        props[1],
        CssProperty::BorderRightColor(ColorOrCurrent::Color(c)) if (c.g - 1.0).abs() < 0.01
    ));
    assert!(matches!(
        props[2],
        CssProperty::BorderBottomColor(ColorOrCurrent::Color(c)) if (c.b - 1.0).abs() < 0.01
    ));
    assert!(matches!(
        props[3],
        CssProperty::BorderLeftColor(ColorOrCurrent::Color(c)) if (c.r - 1.0).abs() < 0.01
    ));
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
            (0, CssProperty::BorderTopColor(ColorOrCurrent::Color(c)))
            | (1, CssProperty::BorderRightColor(ColorOrCurrent::Color(c)))
            | (2, CssProperty::BorderBottomColor(ColorOrCurrent::Color(c)))
            | (3, CssProperty::BorderLeftColor(ColorOrCurrent::Color(c))) => c,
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
fn inline_declaration_expands_a_shorthand_into_longhands() {
    let longhands: Vec<CssProperty> = parse_decl_list("padding", "2px 4px")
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
    let declarations = parse_decl_list("margin", "1px !important")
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

    let (inline_decls, inline_diagnostics) = parse_inline_style_with_diagnostics("margin: banana");
    assert!(inline_decls.is_empty());
    assert_eq!(inline_diagnostics.len(), 1);
    assert_eq!(inline_diagnostics[0].reason, CssDropReason::UnsupportedValue);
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
fn all_shorthand_accepts_only_css_wide_keywords_and_excludes_direction_and_unicode_bidi() {
    let direction = crate::property::registry::longhand_id("direction").unwrap();
    let unicode_bidi = crate::property::registry::longhand_id("unicode-bidi").unwrap();
    for kw in ["initial", "inherit", "unset", "revert"] {
        let decls = parse_decl_list("all", kw).expect("`all` accepts CSS-wide keywords");
        assert!(decls.iter().all(|d| d.longhand() != Some(direction)));
        assert!(decls.iter().all(|d| d.longhand() != Some(unicode_bidi)));
    }
    let expanded = crate::parser::parse_property_value("all", "initial")
        .ok()
        .expect("`all: initial` expands");
    assert!(expanded.iter().all(|p| p.id() != direction && p.id() != unicode_bidi));
    for invalid in ["10px", "auto", "none", "ltr"] {
        let (decls, diagnostics) = parse_inline_style_with_diagnostics(&format!("all: {invalid}"));
        assert!(decls.is_empty(), "`all: {invalid}` must be refused");
        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].reason, CssDropReason::UnsupportedValue);
    }
}

#[test]
fn border_and_border_side_shorthands_expand_correctly() {
    let props = properties(".x { border: 2px dashed red; }");
    assert_eq!(props.len(), 12);
    assert!(matches!(props[0], CssProperty::BorderTopWidth(LengthPercentage::Px(2.0))));
    assert!(matches!(props[4], CssProperty::BorderTopStyle(BorderStyle::Dashed)));
    assert!(matches!(
        props[8],
        CssProperty::BorderTopColor(ColorOrCurrent::Color(c)) if (c.r - 1.0).abs() < 1e-4
    ));

    let side = properties(".x { border-left: solid 3px #00ff00; }");
    assert_eq!(
        side,
        vec![
            CssProperty::BorderLeftWidth(LengthPercentage::Px(3.0)),
            CssProperty::BorderLeftStyle(BorderStyle::Solid),
            CssProperty::BorderLeftColor(ColorOrCurrent::Color(Color {
                r: 0.0,
                g: 1.0,
                b: 0.0,
                a: 1.0
            })),
        ]
    );

    let omitted = properties(".x { border-top: 2px solid; }");
    assert_eq!(omitted[2], CssProperty::BorderTopColor(ColorOrCurrent::CurrentColor));

    let bare_solid = properties(".x { border: solid; }");
    assert_eq!(bare_solid.len(), 12);
    assert_eq!(bare_solid[0], CssProperty::BorderTopWidth(LengthPercentage::Px(3.0)));
    assert_eq!(bare_solid[4], CssProperty::BorderTopStyle(BorderStyle::Solid));
    assert_eq!(bare_solid[8], CssProperty::BorderTopColor(ColorOrCurrent::CurrentColor));

    let bare_none = properties(".x { border: none; }");
    assert_eq!(bare_none[0], CssProperty::BorderTopWidth(LengthPercentage::Px(3.0)));
    assert_eq!(bare_none[4], CssProperty::BorderTopStyle(BorderStyle::None));

    let width_keywords = properties(".x { border-width: thin medium thick 2px; }");
    assert_eq!(
        width_keywords,
        vec![
            CssProperty::BorderTopWidth(LengthPercentage::Px(1.0)),
            CssProperty::BorderRightWidth(LengthPercentage::Px(3.0)),
            CssProperty::BorderBottomWidth(LengthPercentage::Px(5.0)),
            CssProperty::BorderLeftWidth(LengthPercentage::Px(2.0)),
        ]
    );
    assert_eq!(
        single_property(".x { border-top-width: thin; }"),
        CssProperty::BorderTopWidth(LengthPercentage::Px(1.0))
    );
    assert_eq!(
        single_property(".x { border-right-width: medium; }"),
        CssProperty::BorderRightWidth(LengthPercentage::Px(3.0))
    );
    assert_eq!(
        single_property(".x { border-bottom-width: thick; }"),
        CssProperty::BorderBottomWidth(LengthPercentage::Px(5.0))
    );
    assert_eq!(
        single_property(".x { border-left-width: calc(1px + 3px); }"),
        CssProperty::BorderLeftWidth(LengthPercentage::Px(4.0))
    );
    assert_eq!(
        single_property(".x { border-left-width: calc(1px - 5px); }"),
        CssProperty::BorderLeftWidth(LengthPercentage::Px(0.0))
    );
    for invalid in [
        ".x { border-top-width: -1px; }",
        ".x { border-top-width: 10%; }",
        ".x { border-top-width: calc(50% + 2px); }",
        ".x { border-width: -2px; }",
        ".x { border-width: 10%; }",
        ".x { border: -1px solid red; }",
        ".x { border: 10% solid red; }",
        ".x { border-left: -1px solid red; }",
        ".x { border-left: 10% solid red; }",
    ] {
        assert!(properties(invalid).is_empty(), "`{invalid}` must be rejected");
    }

    let bstyle = properties(".x { border-style: solid dotted; }");
    assert_eq!(
        bstyle,
        vec![
            CssProperty::BorderTopStyle(BorderStyle::Solid),
            CssProperty::BorderRightStyle(BorderStyle::Dotted),
            CssProperty::BorderBottomStyle(BorderStyle::Solid),
            CssProperty::BorderLeftStyle(BorderStyle::Dotted),
        ]
    );
}

#[test]
fn background_mask_and_font_shorthands_expand_and_validate_layers() {
    let bg = properties(
        ".x { background: repeating-linear-gradient(red, blue), \
                          url(\"bg.png\") center / cover content-box padding-box white; }",
    );
    assert_eq!(bg.len(), 7);
    assert!(matches!(bg[0], CssProperty::BackgroundColor(c) if (c.r - 1.0).abs() < 1e-4));
    assert!(matches!(
        &bg[1],
        CssProperty::BackgroundImage(imgs)
            if imgs.len() == 2
                && matches!(&imgs[0], BackgroundImage::Gradient(g) if g.repeating)
                && imgs[1] == BackgroundImage::Url("bg.png".to_owned())
    ));
    assert_eq!(
        bg[2],
        CssProperty::BackgroundSize(vec![BackgroundSize::default(), BackgroundSize::Cover])
    );
    assert_eq!(
        bg[3],
        CssProperty::BackgroundPosition(vec![
            BackgroundPosition::default(),
            BackgroundPosition {
                x: BackgroundPositionAxis::Offset(LengthPercentage::Percent(50.0)),
                y: BackgroundPositionAxis::Offset(LengthPercentage::Percent(50.0)),
            },
        ])
    );
    assert_eq!(
        bg[5],
        CssProperty::BackgroundOrigin(vec![BackgroundBox::PaddingBox, BackgroundBox::ContentBox])
    );
    assert_eq!(
        bg[6],
        CssProperty::BackgroundClip(vec![BackgroundBox::BorderBox, BackgroundBox::PaddingBox])
    );
    assert!(properties(".x { background: red, url(\"bg.png\"); }").is_empty());

    let bg_boxes = properties(".x { background: content-box; }");
    assert!(bg_boxes.contains(&CssProperty::BackgroundOrigin(vec![BackgroundBox::ContentBox])));
    assert!(bg_boxes.contains(&CssProperty::BackgroundClip(vec![BackgroundBox::ContentBox])));

    let mask_props = properties(
        ".x { mask: url(\"m.png\") 10px 20% / contain no-repeat luminance padding-box no-clip; }",
    );
    assert_eq!(mask_props.len(), 7);
    assert!(mask_props.contains(&CssProperty::MaskMode(MaskMode::Luminance)));
    assert!(mask_props.contains(&CssProperty::MaskOrigin(BackgroundBox::PaddingBox)));
    assert!(mask_props.contains(&CssProperty::MaskClip(MaskClip::NoClip)));
    assert!(mask_props.contains(&CssProperty::MaskSize(BackgroundSize::Contain)));

    let font_props = properties(".x { font: italic small-caps bold 18px/1.5 \"Inter\", sans-serif; }");
    assert_eq!(
        font_props,
        vec![
            CssProperty::FontStyle(FontStyle::Italic),
            CssProperty::FontWeight(700),
            CssProperty::FontSize(LengthPercentage::Px(18.0)),
            CssProperty::LineHeight(LineHeight::Number(1.5)),
            CssProperty::FontFamily(String::from("Inter,sans-serif")),
        ]
    );
}

#[test]
fn layout_shorthands_inset_flow_place_grid_and_container_expand() {
    assert_eq!(
        properties(".x { inset: 1px auto; }"),
        vec![
            CssProperty::Top(LengthPercentageAuto::Px(1.0)),
            CssProperty::Right(LengthPercentageAuto::Auto),
            CssProperty::Bottom(LengthPercentageAuto::Px(1.0)),
            CssProperty::Left(LengthPercentageAuto::Auto),
        ]
    );
    assert_eq!(
        properties(
            ".x { inset-block: 4px; inset-block-start: 1px; inset-block-end: 2px; \
             inset-inline: 5px 6px; inset-inline-start: 7px; inset-inline-end: 8px; }"
        ),
        vec![
            CssProperty::Top(LengthPercentageAuto::Px(4.0)),
            CssProperty::Bottom(LengthPercentageAuto::Px(4.0)),
            CssProperty::Top(LengthPercentageAuto::Px(1.0)),
            CssProperty::Bottom(LengthPercentageAuto::Px(2.0)),
            CssProperty::Left(LengthPercentageAuto::Px(5.0)),
            CssProperty::Right(LengthPercentageAuto::Px(6.0)),
            CssProperty::Left(LengthPercentageAuto::Px(7.0)),
            CssProperty::Right(LengthPercentageAuto::Px(8.0)),
        ]
    );
    assert!(properties(".x { inset-block: 1px 2px 3px; }").is_empty());
    assert!(properties(".x { inset-inline: 1px 2px 3px; }").is_empty());
    assert!(properties(".x { inset-inline-start: 1px 2px; }").is_empty());
    assert_eq!(
        properties(".x { flex-flow: wrap column-reverse; }"),
        vec![
            CssProperty::FlexDirection(FlexDirection::ColumnReverse),
            CssProperty::FlexWrap(FlexWrap::Wrap),
        ]
    );
    assert_eq!(
        properties(".x { place-items: center; place-self: flex-end auto; place-content: center space-evenly; }"),
        vec![
            CssProperty::AlignItems(AlignItems::Center),
            CssProperty::JustifyItems(AlignItems::Center),
            CssProperty::AlignSelf(Some(AlignItems::FlexEnd)),
            CssProperty::JustifySelf(None),
            CssProperty::AlignContent(AlignContent::Center),
            CssProperty::JustifyContent(JustifyContent::SpaceEvenly),
        ]
    );
    assert_eq!(
        properties(".x { grid-template: 40px 1fr / repeat(2, 100px); grid-area: 1 / 2 / 3; container: card / size; }"),
        vec![
            CssProperty::GridTemplateRows(vec![
                TrackComponent::Single(TrackSize::single(TrackBreadth::Px(40.0))),
                TrackComponent::Single(TrackSize::single(TrackBreadth::Fr(1.0))),
            ]),
            CssProperty::GridTemplateColumns(vec![TrackComponent::Repeat {
                count: TrackRepeat::Count(2),
                tracks: vec![TrackSize::single(TrackBreadth::Px(100.0))],
            }]),
            CssProperty::GridTemplateAreas(GridTemplateAreas::default()),
            CssProperty::GridRowStart(GridEdge::Line(1)),
            CssProperty::GridColumnStart(GridEdge::Line(2)),
            CssProperty::GridRowEnd(GridEdge::Line(3)),
            CssProperty::GridColumnEnd(GridEdge::Auto),
            CssProperty::ContainerName(Some(String::from("card"))),
            CssProperty::ContainerType(ContainerType::Size),
        ]
    );
    assert_eq!(
        properties(".x { grid-column: 1 / span 2; grid-row: 3; }"),
        vec![
            CssProperty::GridColumnStart(GridEdge::Line(1)),
            CssProperty::GridColumnEnd(GridEdge::Span(2)),
            CssProperty::GridRowStart(GridEdge::Line(3)),
            CssProperty::GridRowEnd(GridEdge::Auto),
        ]
    );
    assert_eq!(
        properties(concat!(
            ".x { border-radius: 10px 20px / 5px 15px 25px; ",
            r#"grid-template: "head head" 40px "nav main" 1fr / 120px 1fr; "#,
            "grid-area: head; place-content: stretch start; }",
        )),
        vec![
            CssProperty::BorderTopLeftRadius(CornerRadius::elliptical(
                LengthPercentage::Px(10.0),
                LengthPercentage::Px(5.0),
            )),
            CssProperty::BorderTopRightRadius(CornerRadius::elliptical(
                LengthPercentage::Px(20.0),
                LengthPercentage::Px(15.0),
            )),
            CssProperty::BorderBottomRightRadius(CornerRadius::elliptical(
                LengthPercentage::Px(10.0),
                LengthPercentage::Px(25.0),
            )),
            CssProperty::BorderBottomLeftRadius(CornerRadius::elliptical(
                LengthPercentage::Px(20.0),
                LengthPercentage::Px(15.0),
            )),
            CssProperty::GridTemplateRows(vec![
                TrackComponent::Single(TrackSize::single(TrackBreadth::Px(40.0))),
                TrackComponent::Single(TrackSize::single(TrackBreadth::Fr(1.0))),
            ]),
            CssProperty::GridTemplateColumns(vec![
                TrackComponent::Single(TrackSize::single(TrackBreadth::Px(120.0))),
                TrackComponent::Single(TrackSize::single(TrackBreadth::Fr(1.0))),
            ]),
            CssProperty::GridTemplateAreas(GridTemplateAreas(vec![
                vec![Some(String::from("head")), Some(String::from("head"))],
                vec![Some(String::from("nav")), Some(String::from("main"))],
            ])),
            CssProperty::GridRowStart(GridEdge::Named(String::from("head"))),
            CssProperty::GridColumnStart(GridEdge::Named(String::from("head"))),
            CssProperty::GridRowEnd(GridEdge::Named(String::from("head"))),
            CssProperty::GridColumnEnd(GridEdge::Named(String::from("head"))),
            CssProperty::AlignContent(AlignContent::Stretch),
            CssProperty::JustifyContent(JustifyContent::Start),
        ]
    );
}

#[test]
fn parse_interest_delay_shorthand() {
    assert_eq!(
        properties(".x { interest-delay: 200ms; }"),
        vec![
            CssProperty::InterestDelayStart(InterestDelay::Seconds(0.2)),
            CssProperty::InterestDelayEnd(InterestDelay::Seconds(0.2)),
        ]
    );
    assert_eq!(
        properties(".x { interest-delay: 100ms normal; }"),
        vec![
            CssProperty::InterestDelayStart(InterestDelay::Seconds(0.1)),
            CssProperty::InterestDelayEnd(InterestDelay::Normal),
        ]
    );
}
