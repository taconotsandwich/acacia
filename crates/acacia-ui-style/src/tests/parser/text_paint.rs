// What the text paint and fitting longhands accept: a stroke width in pixels
// and a stroke colour, alone or through the `-webkit-text-stroke` shorthand,
// a text fill colour, one shadow, and the range of sizes a text is fitted
// from.

#[test]
fn a_stroke_width_is_a_non_negative_length() {
    assert!(matches!(
        single_property(".x { -webkit-text-stroke-width: 2px; }"),
        CssProperty::TextStrokeWidth(w) if w == 2.0
    ));
    assert!(matches!(
        single_property(".x { -webkit-text-stroke-width: 0; }"),
        CssProperty::TextStrokeWidth(w) if w == 0.0
    ));
    for refused in ["-1px", "50%", "red", "thin"] {
        assert!(
            properties(&format!(".x {{ -webkit-text-stroke-width: {refused}; }}")).is_empty(),
            "`{refused}` is not a stroke width"
        );
    }
}

#[test]
fn a_stroke_colour_is_a_colour_or_currentcolor() {
    assert!(matches!(
        single_property(".x { -webkit-text-stroke-color: #ff0000; }"),
        CssProperty::TextStrokeColor(ColorOrCurrent::Color(c)) if c.r == 1.0 && c.g == 0.0
    ));
    assert!(matches!(
        single_property(".x { -webkit-text-stroke-color: currentcolor; }"),
        CssProperty::TextStrokeColor(ColorOrCurrent::CurrentColor)
    ));
    assert!(properties(".x { -webkit-text-stroke-color: 2px; }").is_empty());
}

#[test]
fn a_text_fill_colour_is_a_colour_or_currentcolor() {
    assert!(matches!(
        single_property(".x { -webkit-text-fill-color: #0000ff; }"),
        CssProperty::TextFillColor(ColorOrCurrent::Color(c)) if c.r == 0.0 && c.b == 1.0
    ));
    assert!(matches!(
        single_property(".x { -webkit-text-fill-color: currentcolor; }"),
        CssProperty::TextFillColor(ColorOrCurrent::CurrentColor)
    ));
    assert!(properties(".x { -webkit-text-fill-color: 2px; }").is_empty());
}

#[test]
fn unprefixed_text_stroke_names_are_unknown_properties() {
    let (_, diagnostics) = parse_stylesheet_with_diagnostics(
        ".x { text-stroke: 2px red; text-stroke-width: 2px; text-stroke-color: red; }",
    );
    assert_eq!(diagnostics.len(), 3);
    assert!(
        diagnostics
            .iter()
            .all(|d| d.reason == crate::parser::CssDropReason::UnknownProperty)
    );
}

#[test]
fn the_stroke_shorthand_writes_both_longhands_in_either_order() {
    for value in ["3px #ff0000", "#ff0000 3px"] {
        let props = properties(&format!(".x {{ -webkit-text-stroke: {value}; }}"));
        assert_eq!(props.len(), 2, "`-webkit-text-stroke: {value}` writes two longhands");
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
    let props = properties(".x { -webkit-text-stroke: 2px; }");
    assert!(matches!(props[0], CssProperty::TextStrokeWidth(w) if w == 2.0));
    assert!(matches!(
        props[1],
        CssProperty::TextStrokeColor(ColorOrCurrent::CurrentColor)
    ));
    let props = properties(".x { -webkit-text-stroke: red; }");
    assert!(matches!(props[0], CssProperty::TextStrokeWidth(w) if w == 0.0));
}

#[test]
fn the_stroke_shorthand_refuses_a_repeated_or_unknown_component() {
    for refused in ["2px 3px", "red blue", "2px red solid", "-2px red"] {
        assert!(
            properties(&format!(".x {{ -webkit-text-stroke: {refused}; }}")).is_empty(),
            "`-webkit-text-stroke: {refused}` must be refused"
        );
    }
}

#[test]
fn a_text_shadow_is_two_offsets_and_a_colour_on_either_side() {
    for value in ["2px -3px #ff0000", "#ff0000 2px -3px"] {
        assert!(
            matches!(
                single_property(&format!(".x {{ text-shadow: {value}; }}")),
                CssProperty::TextShadow(TextShadow::Offset { x, y, blur, color })
                    if x == 2.0 && y == -3.0 && blur == 0.0 && color.r == 1.0 && color.g == 0.0
            ),
            "`text-shadow: {value}`"
        );
    }
    assert!(matches!(
        single_property(".x { text-shadow: 0 4px; }"),
        CssProperty::TextShadow(TextShadow::Offset { x, y, blur, color })
            if x == 0.0 && y == 4.0 && blur == 0.0 && color == Color::BLACK
    ));
    assert!(matches!(
        single_property(".x { text-shadow: none; }"),
        CssProperty::TextShadow(TextShadow::None)
    ));
}

/// A third length is the blur radius, on either side of a colour, and a blur
/// of none is a hard shadow.
#[test]
fn a_text_shadow_takes_a_blur_radius_after_its_offsets() {
    for value in ["2px -3px 4px #ff0000", "#ff0000 2px -3px 4px"] {
        assert!(
            matches!(
                single_property(&format!(".x {{ text-shadow: {value}; }}")),
                CssProperty::TextShadow(TextShadow::Offset { x, y, blur, color })
                    if x == 2.0 && y == -3.0 && blur == 4.0 && color.r == 1.0
            ),
            "`text-shadow: {value}`"
        );
    }
    let CssProperty::TextShadow(blurred) = single_property(".x { text-shadow: 1px 2px 6px; }")
    else {
        panic!("`text-shadow` parses to itself");
    };
    let shadow = blurred.blurred().expect("a 6px blur is a blurred shadow");
    assert_eq!([shadow.offset_x, shadow.offset_y], [1.0, 2.0]);
    assert_eq!(shadow.deviation(), 3.0, "a radius blurs by half its length");
    assert_eq!(shadow.color, ColorOrCurrent::Color(Color::BLACK));
    let CssProperty::TextShadow(hard) = single_property(".x { text-shadow: 1px 2px 0; }") else {
        panic!("`text-shadow` parses to itself");
    };
    assert_eq!(hard.blurred(), None, "a shadow with no blur needs no effect");
}

/// A negative blur, a spread, an inset shadow and a second shadow are all
/// things a `box-shadow` spells that one text shadow cannot draw.
#[test]
fn a_text_shadow_refuses_spread_lists_and_half_offsets() {
    for refused in [
        "2px",
        "2px 3px -4px",
        "2px 3px 4px 5px",
        "inset 2px 3px",
        "2px 3px red, 1px 1px blue",
        "red 2px 3px blue",
        "2px 50%",
        "none 2px 3px",
    ] {
        assert!(
            properties(&format!(".x {{ text-shadow: {refused}; }}")).is_empty(),
            "`text-shadow: {refused}` must be refused"
        );
    }
}

#[test]
fn text_fit_accepts_web_methods_consistent_and_percentage() {
    assert!(matches!(
        single_property(".x { text-fit: none; }"),
        CssProperty::TextFit(TextFit::None)
    ));
    assert!(matches!(
        single_property(".x { text-fit: shrink; }"),
        CssProperty::TextFit(TextFit::Fit {
            method: TextFitMethod::Shrink,
            consistent: false,
            limit_percent: None,
        })
    ));
    assert!(matches!(
        single_property(".x { text-fit: grow consistent; }"),
        CssProperty::TextFit(TextFit::Fit {
            method: TextFitMethod::Grow,
            consistent: true,
            limit_percent: None,
        })
    ));
    assert!(matches!(
        single_property(".x { text-fit: shrink 50%; }"),
        CssProperty::TextFit(TextFit::Fit {
            method: TextFitMethod::Shrink,
            consistent: false,
            limit_percent: Some(pct),
        }) if pct == 50.0
    ));
    assert!(matches!(
        single_property(".x { text-fit: grow consistent 200%; }"),
        CssProperty::TextFit(TextFit::Fit {
            method: TextFitMethod::Grow,
            consistent: true,
            limit_percent: Some(pct),
        }) if pct == 200.0
    ));
}

#[test]
fn text_fit_refuses_per_line_bad_order_and_font_size_fit() {
    for refused in [
        "per-line",
        "shrink per-line",
        "consistent",
        "50%",
        "shrink 50% consistent",
        "shrink -10%",
        "8px 32px",
        "none shrink",
    ] {
        assert!(
            properties(&format!(".x {{ text-fit: {refused}; }}")).is_empty(),
            "`text-fit: {refused}` must be refused"
        );
    }
    let (_, diagnostics) = parse_stylesheet_with_diagnostics(".x { font-size-fit: 8px 32px; }");
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].reason, crate::parser::CssDropReason::UnknownProperty);
}
