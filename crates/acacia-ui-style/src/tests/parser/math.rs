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
