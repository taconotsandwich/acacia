#[test]
fn supports_declaration_and_boolean_combinators() {
    let css = r#"
        @supports (display: flex) { .a { color: #ff0000; } }
        @supports (display: not-a-display) { .b { color: #00ff00; } }
        @supports (unknown-prop: 1px) { .c { color: #0000ff; } }
        @supports not (unknown-prop: 1px) { .d { color: #112233; } }
        @supports (display: flex) and (gap: 4px) { .e { color: #223344; } }
        @supports (display: flex) and (unknown-prop: 1px) { .f { color: #334455; } }
        @supports (unknown-prop: 1px) or (display: grid) { .g { color: #445566; } }
        @supports not ((display: flex) and (unknown-prop: 1px)) { .h { color: #556677; } }
        @supports (--custom: 10px) { .i { color: #667788; } }
        @supports (color: var(--tint)) { .j { color: #778899; } }
        @supports (display: flex !important) { .k { color: #8899aa; } }
        @supports unknown-fn(foo) { .l { color: #99aabb; } }
        @supports (display: flex) or unknown-fn(foo) { .m { color: #aabbcc; } }
        @supports (display: flex) and unknown-fn(foo) { .n { color: #bbccdd; } }
    "#;
    let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
    let matched: Vec<String> = sheet
        .rules
        .iter()
        .map(|r| r.selectors[0].to_string())
        .collect();
    assert_eq!(matched, [".a", ".d", ".e", ".g", ".h", ".i", ".j", ".k", ".m"]);
}

#[test]
fn supports_selector_function() {
    let css = r#"
        @supports selector(div > p) { .ok-child { opacity: 0.5; } }
        @supports selector(:has(span)) { .ok-has { opacity: 0.5; } }
        @supports selector(::not-a-pseudo) { .bad-pseudo { opacity: 0.5; } }
        @supports not selector(::not-a-pseudo) { .not-bad { opacity: 0.5; } }
    "#;
    let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
    let matched: Vec<String> = sheet
        .rules
        .iter()
        .map(|r| r.selectors[0].to_string())
        .collect();
    assert_eq!(matched, [".ok-child", ".ok-has", ".not-bad"]);
}

#[test]
fn supports_rejects_mixed_and_or_without_parens() {
    let css = "@supports (display: flex) and (gap: 4px) or (color: red) { .x { opacity: 0.2; } }";
    let (sheet, diags) = parse_stylesheet_with_diagnostics(css);
    assert!(sheet.rules.is_empty());
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].reason, CssDropReason::UnsupportedAtRule);
}
