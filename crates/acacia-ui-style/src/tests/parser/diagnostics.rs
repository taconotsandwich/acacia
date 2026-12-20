// -----------------------------------------------------------------------
// Drop diagnostics assert classification and location while ensuring that
// diagnostics do not alter valid CSS application.
// -----------------------------------------------------------------------

#[test]
fn valid_css_yields_no_diagnostics() {
    let css = r#"
        .container {
            display: flex;
            flex-direction: column;
            width: 100px;
            height: 50%;
            color: #ff0000;
            margin: 8px 16px;
        }
        #main:hover { background-color: blue; }
        div > span { opacity: 0.5; }
    "#;
    let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
    assert!(
        diags.is_empty(),
        "valid CSS must not produce diagnostics, got {diags:?}"
    );
    assert_eq!(sheet.rules.len(), 3);
}

#[test]
fn unknown_property_reported_and_valid_decls_survive() {
    let css = ".x { wiggle: 3px; color: red; }";
    let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
    // The valid declaration still applies alongside the diagnostic.
    assert_eq!(sheet.rules[0].declarations.len(), 1);
    assert!(matches!(
        *sheet.rules[0].declarations[0].parsed().unwrap(),
        CssProperty::Color(_)
    ));
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].reason, CssDropReason::UnknownProperty);
    assert_eq!(diags[0].property.as_deref(), Some("wiggle"));
    assert_eq!(diags[0].location.line, 1);
    assert!(diags[0].snippet.contains("wiggle"));
}

#[test]
fn unsupported_value_reported() {
    let css = ".x { width: banana; }";
    let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
    assert!(sheet.rules[0].declarations.is_empty());
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].reason, CssDropReason::UnsupportedValue);
    assert_eq!(diags[0].property.as_deref(), Some("width"));
    assert_eq!(diags[0].location.line, 1);
}

#[test]
fn unsupported_selector_reported() {
    // `:target` is not in the runtime's supported pseudo-class set, and
    // `::first-line` is a pseudo-element this engine does not have. Both drop
    // the whole rule. `:checked`, `:disabled` and `:enabled` are supported, and
    // so are `::before`, `::after` and `::selection`, so none of them qualify
    // as unsupported-selector fixtures.
    for css in [
        ".x:target { color: red; }",
        ".x::first-line { color: red; }",
    ] {
        let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
        assert!(sheet.rules.is_empty(), "rule should be dropped for {css:?}");
        assert_eq!(diags.len(), 1, "one diagnostic for {css:?}");
        assert_eq!(diags[0].reason, CssDropReason::UnsupportedSelector);
        assert!(diags[0].property.is_none());
    }
}

#[test]
fn unsupported_at_rule_reported_without_leaking_inner_rules() {
    for css in [
        "@font-face { font-family: x; }",
        "@layer base { .x { color: red; } }",
        "@supports (display: flex) { .x { color: red; } }",
    ] {
        let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
        assert!(
            sheet.rules.is_empty(),
            "at-rule and its body should be dropped for {css:?}"
        );
        assert_eq!(diags.len(), 1, "one diagnostic for {css:?}");
        assert_eq!(diags[0].reason, CssDropReason::UnsupportedAtRule);
    }
}

#[test]
fn a_media_condition_the_reader_cannot_answer_drops_its_block() {
    // Accepting `@media` is accepting the conditions this reader can answer.
    // One it cannot is dropped where it is written, rather than applying its
    // rules on every surface as if nothing had been asked.
    for css in [
        "@media (unknown-feature: 600px) { .x { color: red; } }",
        "@media (min-width: 600) { .x { color: red; } }",
        "@media (min-width: 600px) and (hover: hover) or (pointer: fine) { .x { color: red; } }",
    ] {
        let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
        assert!(
            sheet.rules.is_empty(),
            "the block and its rules should be dropped for {css:?}"
        );
        assert_eq!(diags.len(), 1, "one diagnostic for {css:?}");
        assert_eq!(diags[0].reason, CssDropReason::UnsupportedAtRule);
    }
}

#[test]
fn forgiving_comma_separated_media_lists_keep_valid_branches() {
    let css = r#"
        @media (unknown-feature: 1), (min-width: 600px) { .a { color: red; } }
        @media (min-width: 600), (prefers-color-scheme: dark) { .b { color: blue; } }
        @media (bad1), (bad2) { .c { color: green; } }
    "#;
    let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
    assert!(diags.is_empty(), "valid sibling comma queries suppress at-rule drop: {diags:?}");
    assert_eq!(sheet.rules.len(), 3);
    assert_eq!(
        sheet.rules[0].condition.as_ref().unwrap().to_string(),
        "(min-width: 600px)"
    );
    assert_eq!(
        sheet.rules[1].condition.as_ref().unwrap().to_string(),
        "(prefers-color-scheme: dark)"
    );
    assert_eq!(sheet.rules[2].condition.as_ref().unwrap().to_string(), "not all");
}

#[test]
fn a_media_block_reports_what_its_own_rules_drop() {
    let css = "@media screen { .x:target { color: red; } .y { wiggle: 1px; } }";
    let (sheet, diags) = parse_stylesheet_with_diagnostics(css);

    assert_eq!(sheet.rules.len(), 1, "the readable rule still applies");
    assert_eq!(diags.len(), 2);
    assert_eq!(diags[0].reason, CssDropReason::UnsupportedSelector);
    assert_eq!(diags[1].reason, CssDropReason::UnknownProperty);
    assert_eq!(diags[1].property.as_deref(), Some("wiggle"));
}

#[test]
fn malformed_rule_reported() {
    // A selector with no declaration block.
    let (sheet, diags) = parse_stylesheet_with_diagnostics(".x");
    assert!(sheet.rules.is_empty());
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].reason, CssDropReason::MalformedSyntax);
}

#[test]
fn stray_token_after_valid_rule_reported() {
    // The valid rule still applies; the trailing stray brace is reported.
    let (sheet, diags) = parse_stylesheet_with_diagnostics(".x { color: red; } }");
    assert_eq!(sheet.rules.len(), 1);
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].reason, CssDropReason::MalformedSyntax);
}

#[test]
fn diagnostics_are_sorted_by_source_position() {
    let css = ".a { wiggle: 1px; }\n.b:target { color: red; }\n.c { height: banana; }";
    let (_sheet, diags) = parse_stylesheet_with_diagnostics(css);
    assert_eq!(diags.len(), 3);
    // Emitted in source order across lines 1, 2, 3.
    assert_eq!(diags[0].reason, CssDropReason::UnknownProperty);
    assert_eq!(diags[0].location.line, 1);
    assert_eq!(diags[1].reason, CssDropReason::UnsupportedSelector);
    assert_eq!(diags[1].location.line, 2);
    assert_eq!(diags[2].reason, CssDropReason::UnsupportedValue);
    assert_eq!(diags[2].location.line, 3);
}

#[test]
fn multiple_declaration_drops_in_one_rule() {
    let css = ".x { wiggle: 1px; width: banana; color: red; }";
    let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
    assert_eq!(sheet.rules[0].declarations.len(), 1, "only color survives");
    assert_eq!(diags.len(), 2);
    assert_eq!(diags[0].reason, CssDropReason::UnknownProperty);
    assert_eq!(diags[1].reason, CssDropReason::UnsupportedValue);
}

#[test]
fn inline_style_diagnostics() {
    let (decls, diags) = parse_inline_style_with_diagnostics("width: banana; color: red");
    assert_eq!(decls.len(), 1, "valid color declaration survives");
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].reason, CssDropReason::UnsupportedValue);
    assert_eq!(diags[0].property.as_deref(), Some("width"));
}

#[test]
fn diagnostic_display_is_actionable() {
    let css = ".x { wiggle: 3px; }";
    let (_sheet, diags) = parse_stylesheet_with_diagnostics(css);
    let rendered = diags[0].to_string();
    assert!(rendered.contains("unknown property"), "{rendered}");
    assert!(rendered.contains("wiggle"), "{rendered}");
    assert!(rendered.contains("line 1"), "{rendered}");
    assert_eq!(diags[0].reason.slug(), "unknown-property");
}

#[test]
fn parse_stylesheet_wrapper_matches_diagnostic_variant() {
    // The thin `parse_stylesheet` wrapper produces the exact same rules the
    // diagnostic-collecting variant does.
    let css = ".x { wiggle: 3px; color: red; } .y:checked { color: blue; }";
    let sheet = parse_stylesheet(css).unwrap();
    let (sheet2, _diags) = parse_stylesheet_with_diagnostics(css);
    assert_eq!(sheet, sheet2);
}

/// `-webkit-` is spelled only where the web has no other name: the four text
/// paint names. A `-webkit-` alias of an unprefixed property names nothing,
/// though the unprefixed name takes the same value.
#[test]
fn webkit_aliases_of_unprefixed_properties_are_unknown_properties() {
    for (name, value) in [
        ("user-select", "none"),
        ("appearance", "none"),
        ("transform", "rotate(10deg)"),
        ("box-shadow", "0 0 2px red"),
        ("border-radius", "4px"),
    ] {
        let (sheet, diags) = parse_stylesheet_with_diagnostics(&format!(".x {{ {name}: {value}; }}"));
        assert!(diags.is_empty(), "`{name}: {value}` parses: {diags:?}");
        assert!(!sheet.rules[0].declarations.is_empty(), "`{name}: {value}` declares");

        let alias = format!("-webkit-{name}");
        let (sheet, diags) = parse_stylesheet_with_diagnostics(&format!(".x {{ {alias}: {value}; }}"));
        assert!(sheet.rules[0].declarations.is_empty(), "`{alias}` declares nothing");
        assert_eq!(diags.len(), 1, "one diagnostic for `{alias}`");
        assert_eq!(diags[0].reason, CssDropReason::UnknownProperty, "`{alias}`");
        assert_eq!(diags[0].property.as_deref(), Some(alias.as_str()));
    }
}

/// The web's own placeholder and the `-acacia-` scrollbar parts are the only
/// spellings of those pseudo-elements; the `-webkit-` ones drop their rule.
#[test]
fn webkit_and_acacia_scrollbar_pseudo_elements_are_unsupported_selectors() {
    for css in [
        "input::-webkit-input-placeholder { color: red; }",
        ".x::-webkit-scrollbar { width: 8px; }",
        ".x::-acacia-scrollbar { width: 8px; }",
        ".x::-acacia-scrollbar-thumb { background-color: red; }",
        ".x::-acacia-scrollbar-track { background-color: blue; }",
        ".x::-acacia-scrollbar-button { width: 8px; }",
        ".x::-acacia-scrollbar-corner { background-color: green; }",
    ] {
        let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
        assert!(sheet.rules.is_empty(), "the rule is dropped for {css:?}");
        assert_eq!(diags.len(), 1, "one diagnostic for {css:?}");
        assert_eq!(diags[0].reason, CssDropReason::UnsupportedSelector);
    }
    let (sheet, diags) = parse_stylesheet_with_diagnostics("input::placeholder { color: red; }");
    assert!(diags.is_empty(), "placeholder parses: {diags:?}");
    assert_eq!(sheet.rules.len(), 1);
}
