// What an `outline` declaration says: the four longhands it writes, the values
// each of them accepts, and the ones they refuse.

/// The longhands `outline: <value>` expands to, in cascade order.
fn outline_shorthand(value: &str) -> Vec<CssProperty> {
    properties(&format!(".x {{ outline: {value}; }}"))
}

#[test]
fn a_shorthand_writes_the_width_the_colour_and_the_style() {
    let props = outline_shorthand("2px dashed #00ff00");
    assert!(matches!(props[0], CssProperty::OutlineWidth(w) if w == 2.0));
    assert!(matches!(props[1], CssProperty::OutlineColor(
        ColorOrCurrent::Color(c)) if (c.g() - 1.0).abs() < 0.01));
    assert!(matches!(
        props[2],
        CssProperty::OutlineStyle(OutlineStyle::Dashed)
    ));
    assert_eq!(props.len(), 3, "the offset is not part of the shorthand");
}

/// The three components may be written in any order, because none of them can
/// be mistaken for another.
#[test]
fn the_components_may_be_written_in_any_order() {
    for value in [
        "2px dashed #00ff00",
        "dashed #00ff00 2px",
        "#00ff00 2px dashed",
    ] {
        let props = outline_shorthand(value);
        assert!(
            matches!(props[0], CssProperty::OutlineWidth(w) if w == 2.0),
            "`{value}` should state a 2px width"
        );
        assert!(
            matches!(props[2], CssProperty::OutlineStyle(OutlineStyle::Dashed)),
            "`{value}` should state a dashed style"
        );
    }
}

/// A shorthand resets what it does not mention to its CSS initial value
/// (`medium` = 3px for width, `none` for style).
#[test]
fn a_component_left_out_is_reset_to_its_initial_value() {
    let props = outline_shorthand("red");
    assert!(matches!(props[0], CssProperty::OutlineWidth(w) if w == 3.0));
    assert!(matches!(
        props[2],
        CssProperty::OutlineStyle(OutlineStyle::None)
    ));

    let solid = outline_shorthand("solid red");
    assert!(matches!(solid[0], CssProperty::OutlineWidth(w) if w == 3.0));
    assert!(matches!(
        solid[2],
        CssProperty::OutlineStyle(OutlineStyle::Solid)
    ));
}

/// `outline-width` accepts `<line-width>` keywords (`thin`, `medium`, `thick`)
/// and length `calc()` expressions, clamping negative `calc()` results to 0.
#[test]
fn outline_width_accepts_line_width_keywords_and_calc() {
    assert!(matches!(
        single_property(".x { outline-width: thin; }"),
        CssProperty::OutlineWidth(w) if w == 1.0
    ));
    assert!(matches!(
        single_property(".x { outline-width: medium; }"),
        CssProperty::OutlineWidth(w) if w == 3.0
    ));
    assert!(matches!(
        single_property(".x { outline-width: thick; }"),
        CssProperty::OutlineWidth(w) if w == 5.0
    ));
    assert!(matches!(
        single_property(".x { outline-width: calc(2px + 3px); }"),
        CssProperty::OutlineWidth(w) if w == 5.0
    ));
    assert!(matches!(
        single_property(".x { outline-width: calc(2px - 5px); }"),
        CssProperty::OutlineWidth(w) if w == 0.0
    ));
    assert!(properties(".x { outline-width: calc(10% + 2px); }").is_empty());

    let kw = outline_shorthand("thick solid red");
    assert!(matches!(kw[0], CssProperty::OutlineWidth(w) if w == 5.0));
}

#[test]
fn a_shorthand_that_says_nothing_it_can_use_is_refused() {
    for value in ["", "2px 4px", "solid dashed", "wavy", "50%"] {
        assert!(
            properties(&format!(".x {{ outline: {value}; }}")).is_empty(),
            "`outline: {value}` should be refused"
        );
    }
}

/// `outline-offset` is signed and is the one outline longhand that is: an
/// outline can be pulled back over the box it rings.
#[test]
fn an_offset_may_be_negative_where_a_width_may_not() {
    assert!(matches!(
        single_property(".x { outline-offset: -3px; }"),
        CssProperty::OutlineOffset(offset) if offset == -3.0
    ));
    assert!(properties(".x { outline-width: -3px; }").is_empty());
}

/// Neither length resolves against a box edge, because the outline is drawn
/// outside every edge there is.
#[test]
fn a_percentage_is_no_outline_length() {
    assert!(properties(".x { outline-width: 10%; }").is_empty());
    assert!(properties(".x { outline-offset: 10%; }").is_empty());
}

#[test]
fn an_unstated_colour_follows_the_element_s_own() {
    assert!(matches!(
        single_property(".x { outline-color: currentcolor; }"),
        CssProperty::OutlineColor(ColorOrCurrent::CurrentColor)
    ));
}

/// The five CSS styles this engine does not draw are refused rather than
/// aliased onto one it does.
#[test]
fn a_style_the_engine_cannot_draw_is_refused() {
    for style in ["double", "groove", "ridge", "inset", "outset", "auto"] {
        assert!(
            properties(&format!(".x {{ outline-style: {style}; }}")).is_empty(),
            "`outline-style: {style}` should be refused"
        );
    }
}
