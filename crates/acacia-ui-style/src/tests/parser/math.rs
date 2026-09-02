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
        "calc(100% - 20px)",
        "calc(10px * 2px)",
        "calc(10px / 0)",
        "min(10px, 5%)",
    ] {
        let (sheet, diags) = parse_stylesheet_with_diagnostics(&format!(".x {{ width: {css}; }}"));
        assert!(sheet.rules[0].declarations.is_empty(), "{css}");
        assert_eq!(diags.len(), 1, "{css}");
        assert_eq!(diags[0].reason, CssDropReason::UnsupportedValue, "{css}");
        assert_eq!(diags[0].property.as_deref(), Some("width"), "{css}");
    }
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
