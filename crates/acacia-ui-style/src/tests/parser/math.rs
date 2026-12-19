// -----------------------------------------------------------------------
// Math functions stand where the values they work out to stand
// -----------------------------------------------------------------------

#[test]
fn a_length_may_be_written_as_a_math_function() {
    assert_eq!(
        single_property(".x { width: calc(100% / 4); }"),
        CssProperty::Width(LengthPercentageAuto::Percent(25.0))
    );
    assert_eq!(
        single_property(".x { height: calc(10px + 2px * 3); }"),
        CssProperty::Height(LengthPercentageAuto::Px(16.0))
    );
    assert_eq!(
        single_property(".x { padding-top: max(4px, 6px); }"),
        CssProperty::PaddingTop(LengthPercentage::Px(6.0))
    );
    assert_eq!(
        single_property(".x { line-height: clamp(8px, 20px, 16px); }"),
        CssProperty::LineHeight(LineHeight::Px(16.0))
    );
}

#[test]
fn a_number_may_be_written_as_a_math_function() {
    assert_eq!(
        single_property(".x { flex-grow: calc(1 / 4); }"),
        CssProperty::FlexGrow(0.25)
    );
    assert_eq!(
        single_property(".x { opacity: min(0.5, 1); }"),
        CssProperty::Opacity(0.5)
    );
}

#[test]
fn every_part_of_a_shorthand_may_be_written_as_a_math_function() {
    assert_eq!(
        properties(".x { padding: calc(2px * 2) min(1px, 3px); }"),
        vec![
            CssProperty::PaddingTop(LengthPercentage::Px(4.0)),
            CssProperty::PaddingRight(LengthPercentage::Px(1.0)),
            CssProperty::PaddingBottom(LengthPercentage::Px(4.0)),
            CssProperty::PaddingLeft(LengthPercentage::Px(1.0)),
        ]
    );
}

#[test]
fn a_math_function_may_be_written_in_a_runtime_override() {
    assert_eq!(
        inline_longhand("width", "calc(30px / 2)"),
        CssProperty::Width(LengthPercentageAuto::Px(15.0))
    );
}

/// A math function has one dimension, and it has to be the one the longhand
/// takes: the value is refused where it is written, like any other value the
/// grammar cannot read.
#[test]
fn a_math_function_of_the_wrong_dimension_is_reported() {
    for css in [
        "calc(1 + 2)",
        "calc(10deg + 20px)",
        "calc(10px * 2px)",
        "calc(10px / 0)",
        "min(10px, 5s)",
    ] {
        let (sheet, diags) = parse_stylesheet_with_diagnostics(&format!(".x {{ width: {css}; }}"));
        assert!(sheet.rules[0].declarations.is_empty(), "{css}");
        assert_eq!(diags.len(), 1, "{css}");
        assert_eq!(diags[0].reason, CssDropReason::UnsupportedValue, "{css}");
        assert_eq!(diags[0].property.as_deref(), Some("width"), "{css}");
    }
}

#[test]
fn mixed_length_percentage_calc_expressions_and_physical_units_work() {
    let CssProperty::Width(LengthPercentageAuto::Calc(calc_id)) = single_property(".x { width: calc(100% - 20px); }")
    else {
        panic!("expected mixed CalcId on width");
    };
    assert!((calc_id.evaluate(200.0) - 180.0).abs() < 1e-4);
    assert_eq!(
        CssProperty::Width(LengthPercentageAuto::Calc(calc_id)).format_css(),
        "calc(100% - 20px)"
    );

    // Structural deduplication: parsing equivalent expressions reuses the same CalcId,
    // and serde round-trips back to the same CalcId.
    let CssProperty::Width(LengthPercentageAuto::Calc(calc_id2)) =
        single_property(".x { width: calc(100% - 20px); }")
    else {
        panic!("expected CalcId");
    };
    assert_eq!(calc_id, calc_id2);
    let bytes = postcard::to_allocvec(&LengthPercentage::Calc(calc_id)).unwrap();
    let round_tripped: LengthPercentage = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(round_tripped, LengthPercentage::Calc(calc_id));

    let CssProperty::Width(LengthPercentageAuto::Calc(min_id)) = single_property(".x { width: min(50%, 120px); }")
    else {
        panic!("expected min CalcId");
    };
    assert!((min_id.evaluate(400.0) - 120.0).abs() < 1e-4);
    assert!((min_id.evaluate(100.0) - 50.0).abs() < 1e-4);

    // Physical units convert cleanly at 96 DPI.
    assert_eq!(single_property(".x { width: 1in; }"), CssProperty::Width(LengthPercentageAuto::Px(96.0)));
    assert_eq!(single_property(".x { width: 12pt; }"), CssProperty::Width(LengthPercentageAuto::Px(16.0)));
    assert_eq!(single_property(".x { width: 1pc; }"), CssProperty::Width(LengthPercentageAuto::Px(16.0)));
    assert!(matches!(
        single_property(".x { width: calc(2.54cm + 25.4mm + 101.6q); }"),
        CssProperty::Width(LengthPercentageAuto::Px(px)) if (px - 288.0).abs() < 1e-2
    ));
}

/// `auto` and the keywords around it still win where they are written: a math
/// function is one more way to write a length, not a new grammar.
#[test]
fn keywords_still_stand_beside_math_functions() {
    assert_eq!(
        single_property(".x { width: auto; }"),
        CssProperty::Width(LengthPercentageAuto::Auto)
    );
    assert_eq!(
        single_property(".x { column-gap: calc(2px + 2px); }"),
        CssProperty::ColumnGap(LengthPercentage::Px(4.0))
    );
}

/// `anchor()` is a length in `top`, `right`, `bottom`, `left` and the
/// shorthands that set them, and nowhere else: any other property refuses
/// the declaration where it is parsed (CSS Anchor Positioning 1 § 3.2).
#[test]
fn an_anchor_function_stands_for_a_length_in_the_inset_properties_alone() {
    let CssProperty::Left(LengthPercentageAuto::Calc(left)) = single_property(".x { left: anchor(--a right); }") else {
        panic!("left reads anchor()");
    };
    assert_eq!(left.format_css(), "anchor(--a right)");
    let CssProperty::Top(LengthPercentageAuto::Calc(top)) =
        single_property(".x { top: calc(anchor(--a bottom) + 4px); }")
    else {
        panic!("top reads anchor() inside calc()");
    };
    assert_eq!(top.format_css(), "calc(anchor(--a bottom) + 4px)");
    for (css, longhands) in [
        (".x { right: anchor(--a left, 0); }", 1),
        (".x { bottom: min(anchor(--a top), 10%); }", 1),
        (".x { inset: anchor(--a bottom) auto auto anchor(--a right); }", 4),
        (".x { inset-block: anchor(--a top) anchor(--a bottom); }", 2),
        (".x { inset-block-start: anchor(--a top); }", 1),
        (".x { inset-block-end: anchor(--a bottom); }", 1),
        (".x { inset-inline: anchor(--a start) anchor(--a end); }", 2),
        (".x { inset-inline-start: calc(anchor(--a center) - 6px); }", 1),
        (".x { inset-inline-end: anchor(--a self-end); }", 1),
    ] {
        let set = properties(css);
        assert_eq!(set.len(), longhands, "{css}");
        assert!(
            set.iter().any(|property| matches!(
                property,
                CssProperty::Top(LengthPercentageAuto::Calc(_))
                    | CssProperty::Right(LengthPercentageAuto::Calc(_))
                    | CssProperty::Bottom(LengthPercentageAuto::Calc(_))
                    | CssProperty::Left(LengthPercentageAuto::Calc(_))
            )),
            "{css} keeps its anchor() for layout"
        );
    }
    for (name, value) in [
        ("width", "anchor(--a right)"),
        ("margin-left", "anchor(--a right)"),
        ("margin", "anchor(--a right)"),
        ("padding-top", "calc(anchor(--a top) + 1px)"),
        ("translate", "anchor(--a right)"),
        ("flex-basis", "anchor(--a right, 10px)"),
        ("left", "anchor(--a right) 1px"),
    ] {
        assert!(
            parse_decl_list(name, value).is_err(),
            "`{name}: {value}` is refused where it is parsed"
        );
    }
}

/// An `anchor()` whose fallback measures in the element's font is read once
/// the font is known, as any length is, and keeps its anchor.
#[test]
fn an_anchor_function_with_a_relative_fallback_is_read_in_the_cascade() {
    let declarations = parse_decl_list("left", "anchor(--a right, 2em)").expect("left reads anchor()");
    let mut style = crate::computed::ComputedStyle::default();
    for declaration in declarations {
        declaration
            .value
            .apply_to_style(&CustomProperties::none(), &units::Context::default(), &mut style)
            .expect("the fallback resolves");
    }
    let LengthPercentageAuto::Calc(left) = style.inset.left else {
        panic!("left keeps its anchor(): {:?}", style.inset.left);
    };
    assert_eq!(left.format_css(), "anchor(--a right, 32px)");
}
