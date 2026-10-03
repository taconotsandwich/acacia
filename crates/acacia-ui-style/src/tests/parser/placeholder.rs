// `placeholder-color` takes `auto`, the engine's muted hint, or a colour.

#[test]
fn a_placeholder_colour_is_auto_or_a_colour() {
    assert!(matches!(
        single_property(".x { placeholder-color: #9a9a9a; }"),
        CssProperty::PlaceholderColor(PlaceholderColor::Color(c))
            if (c.r - 154.0 / 255.0).abs() < 1e-6 && c.a == 1.0
    ));
    assert!(matches!(
        single_property(".x { placeholder-color: auto; }"),
        CssProperty::PlaceholderColor(PlaceholderColor::Auto)
    ));
    assert!(properties(".x { placeholder-color: 4px; }").is_empty());
}
