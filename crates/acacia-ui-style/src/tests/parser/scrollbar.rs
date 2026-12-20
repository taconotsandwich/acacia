// Standard scrollbar properties parse while removed scrollbar extensions are rejected.

#[test]
fn removed_scrollbar_properties_are_rejected() {
    for rejected in [
        ".x { -acacia-scrollbar-step: 10px; }",
        ".x { -acacia-scrollbar-glyph-radius: 1.5px; }",
        ".x { -acacia-scrollbar-track-press: drag; }",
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
fn removed_scrollbar_part_pseudo_elements_are_rejected() {
    for part in [
        "::-acacia-scrollbar",
        "::-acacia-scrollbar-thumb",
        "::-acacia-scrollbar-track",
        "::-acacia-scrollbar-button",
        "::-acacia-scrollbar-corner",
    ] {
        for suffix in [":hover", ":active"] {
            let css = format!("{part}{suffix} {{ opacity: 0.5; }}");
            let (sheet, diags) = parse_stylesheet_with_diagnostics(&css);
            assert!(sheet.rules.is_empty(), "{css} should be dropped");
            assert_eq!(diags.len(), 1, "one diagnostic for {css}");
            assert_eq!(diags[0].reason, CssDropReason::UnsupportedSelector);
        }
    }
}
