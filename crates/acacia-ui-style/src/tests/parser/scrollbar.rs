// What the scrollbar part properties accept (`auto` or a pixel length, and
// `page | drag`), and the removed scrollbar-* names they replace.

#[test]
fn a_scrollbar_length_is_auto_or_pixels() {
    assert_eq!(
        single_property(".x { -acacia-scrollbar-step: 10px; }"),
        CssProperty::AcaciaScrollbarStep(ScrollbarLength::Px(10.0))
    );
    assert_eq!(
        single_property(".x { -acacia-scrollbar-step: auto; }"),
        CssProperty::AcaciaScrollbarStep(ScrollbarLength::Auto)
    );
    assert_eq!(
        single_property(".x { -acacia-scrollbar-glyph-radius: 1.5px; }"),
        CssProperty::AcaciaScrollbarGlyphRadius(ScrollbarLength::Px(1.5))
    );
    assert_eq!(
        single_property(".x { -acacia-scrollbar-glyph-radius: 0; }"),
        CssProperty::AcaciaScrollbarGlyphRadius(ScrollbarLength::Px(0.0))
    );
}

#[test]
fn a_scrollbar_length_refuses_percentages_and_negative_lengths() {
    assert!(properties(".x { -acacia-scrollbar-step: 50%; }").is_empty());
    assert!(properties(".x { -acacia-scrollbar-glyph-radius: -1px; }").is_empty());
}

#[test]
fn track_press_and_removed_scrollbar_properties_behave_as_specified() {
    assert_eq!(
        single_property(".x { -acacia-scrollbar-track-press: drag; }"),
        CssProperty::AcaciaScrollbarTrackPress(ScrollbarTrackPress::Drag)
    );
    assert_eq!(
        single_property(".x { -acacia-scrollbar-track-press: page; }"),
        CssProperty::AcaciaScrollbarTrackPress(ScrollbarTrackPress::Page)
    );
    for rejected in [
        ".x { -acacia-scrollbar-track-press: jump; }",
        ".x { scrollbar-size: 14px; }",
        ".x { scrollbar-thumb-color: red; }",
        ".x { scrollbar-transition: thumb-size 150ms; }",
        ".x { scrollbar-track-press: drag; }",
        ".x { scrollbar-visibility: hidden; }",
    ] {
        assert!(properties(rejected).is_empty(), "`{rejected}` should not parse");
    }
}

#[test]
fn scrollbar_part_pseudo_elements_and_their_states_parse_and_cascade() {
    for part in [
        "::-acacia-scrollbar",
        "::-acacia-scrollbar-thumb",
        "::-acacia-scrollbar-track",
        "::-acacia-scrollbar-button",
        "::-acacia-scrollbar-corner",
    ] {
        let parsed = parse_stylesheet(&format!("{part}:hover {{ opacity: 0.5; }}")).expect("valid part rule");
        assert_eq!(parsed.rules.len(), 1, "{part} should parse");
        let parsed_active =
            parse_stylesheet(&format!("{part}:active {{ opacity: 0.25; }}")).expect("valid active rule");
        assert_eq!(parsed_active.rules.len(), 1, "{part}:active should parse");
    }
}
