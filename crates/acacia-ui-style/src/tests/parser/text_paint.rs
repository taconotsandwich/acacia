// What the text paint longhands accept: a stroke width in pixels and a stroke
// colour, alone or through the `text-stroke` shorthand.

#[test]
fn a_stroke_width_is_a_non_negative_length() {
    assert!(matches!(
        single_property(".x { text-stroke-width: 2px; }"),
        CssProperty::TextStrokeWidth(w) if w == 2.0
    ));
    assert!(matches!(
        single_property(".x { text-stroke-width: 0; }"),
        CssProperty::TextStrokeWidth(w) if w == 0.0
    ));
    for refused in ["-1px", "50%", "red", "thin"] {
        assert!(
            properties(&format!(".x {{ text-stroke-width: {refused}; }}")).is_empty(),
            "`{refused}` is not a stroke width"
        );
    }
}

#[test]
fn a_stroke_colour_is_a_colour_or_currentcolor() {
    assert!(matches!(
        single_property(".x { text-stroke-color: #ff0000; }"),
        CssProperty::TextStrokeColor(ColorOrCurrent::Color(c)) if c.r == 1.0 && c.g == 0.0
    ));
    assert!(matches!(
        single_property(".x { text-stroke-color: currentcolor; }"),
        CssProperty::TextStrokeColor(ColorOrCurrent::CurrentColor)
    ));
    assert!(properties(".x { text-stroke-color: 2px; }").is_empty());
}

#[test]
fn the_stroke_shorthand_writes_both_longhands_in_either_order() {
    for value in ["3px #ff0000", "#ff0000 3px"] {
        let props = properties(&format!(".x {{ text-stroke: {value}; }}"));
        assert_eq!(props.len(), 2, "`text-stroke: {value}` writes two longhands");
        assert!(matches!(props[0], CssProperty::TextStrokeWidth(w) if w == 3.0));
        assert!(matches!(
            props[1],
            CssProperty::TextStrokeColor(ColorOrCurrent::Color(c)) if c.r == 1.0
        ));
    }
}

/// A component the shorthand leaves out is reset, the way `outline` resets
/// the ones it is not given.
#[test]
fn the_stroke_shorthand_resets_what_it_leaves_out() {
    let props = properties(".x { text-stroke: 2px; }");
    assert!(matches!(props[0], CssProperty::TextStrokeWidth(w) if w == 2.0));
    assert!(matches!(
        props[1],
        CssProperty::TextStrokeColor(ColorOrCurrent::CurrentColor)
    ));
    let props = properties(".x { text-stroke: red; }");
    assert!(matches!(props[0], CssProperty::TextStrokeWidth(w) if w == 0.0));
}

#[test]
fn the_stroke_shorthand_refuses_a_repeated_or_unknown_component() {
    for refused in ["2px 3px", "red blue", "2px red solid", "-2px red"] {
        assert!(
            properties(&format!(".x {{ text-stroke: {refused}; }}")).is_empty(),
            "`text-stroke: {refused}` must be refused"
        );
    }
}
