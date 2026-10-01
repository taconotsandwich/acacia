// What the engine's `scrollbar-*` look accepts: `auto` or a pixel length, and
// `auto` or a colour.

#[test]
fn a_scrollbar_length_is_auto_or_pixels() {
    assert!(matches!(
        single_property(".x { scrollbar-size: 14px; }"),
        CssProperty::ScrollbarSize(ScrollbarLength::Px(px)) if px == 14.0
    ));
    assert!(matches!(
        single_property(".x { scrollbar-thumb-size: auto; }"),
        CssProperty::ScrollbarThumbSize(ScrollbarLength::Auto)
    ));
    assert!(matches!(
        single_property(".x { scrollbar-track-inset: 0; }"),
        CssProperty::ScrollbarTrackInset(ScrollbarLength::Px(px)) if px == 0.0
    ));
}

/// A bar is no box, so a percentage has nothing to resolve against, and a
/// negative depth draws nothing anyone could take hold of.
#[test]
fn a_scrollbar_length_refuses_percentages_and_negative_lengths() {
    for css in [
        ".x { scrollbar-size: 50%; }",
        ".x { scrollbar-radius: -1px; }",
    ] {
        assert!(properties(css).is_empty(), "{css} must be refused");
    }
}

#[test]
fn a_scrollbar_colour_is_auto_or_a_colour() {
    assert!(matches!(
        single_property(".x { scrollbar-thumb-color: #ffffff14; }"),
        CssProperty::ScrollbarThumbColor(ScrollbarColor::Color(c))
            if (c.r - 1.0).abs() < 1e-6 && (c.a - 20.0 / 255.0).abs() < 1e-3
    ));
    assert!(matches!(
        single_property(".x { scrollbar-track-color: transparent; }"),
        CssProperty::ScrollbarTrackColor(ScrollbarColor::Color(c)) if c.a == 0.0
    ));
    assert!(matches!(
        single_property(".x { scrollbar-hover-track-color: auto; }"),
        CssProperty::ScrollbarHoverTrackColor(ScrollbarColor::Auto)
    ));
}
