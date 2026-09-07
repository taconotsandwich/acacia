// -----------------------------------------------------------------------
// `@media` blocks: the rules under one keep the condition they were written
// under, and the document keeps them in the order they were authored in.
// -----------------------------------------------------------------------

/// The condition each rule of `css` carries, in authored order.
fn conditions(css: &str) -> Vec<Option<String>> {
    parse_stylesheet(css)
        .expect("test css must parse")
        .rules
        .iter()
        .map(|rule| rule.condition.as_ref().map(MediaCondition::to_string))
        .collect()
}

#[test]
fn the_rules_of_a_media_block_carry_its_condition() {
    let css = r#"
        .a { color: red; }
        @media (min-width: 600px) {
            .b { color: green; }
            .c { color: blue; }
        }
        .d { color: white; }
    "#;

    assert_eq!(
        conditions(css),
        vec![
            None,
            Some("(min-width: 600px)".to_owned()),
            Some("(min-width: 600px)".to_owned()),
            None,
        ],
        "a block hands its condition to each rule under it and to nothing else"
    );
}

#[test]
fn a_media_block_inside_another_asks_both_conditions() {
    let css = r#"
        @media (min-width: 600px) {
            .a { color: red; }
            @media (pointer: coarse) {
                .b { color: green; }
            }
        }
    "#;

    assert_eq!(
        conditions(css),
        vec![
            Some("(min-width: 600px)".to_owned()),
            Some("(min-width: 600px) and (pointer: coarse)".to_owned()),
        ]
    );
}

#[test]
fn declarations_under_a_condition_are_read_where_they_are_written() {
    let sheet = parse_stylesheet("@media screen { .x { margin: 4px; } }").unwrap();
    let rule = &sheet.rules[0];

    assert_eq!(
        rule.declarations.len(),
        4,
        "a shorthand expands before the cascade wherever it is written"
    );
    assert!(
        rule.condition.is_none(),
        "`screen` is answered where it is written, leaving nothing to ask"
    );
}

#[test]
fn a_rule_applies_only_on_a_surface_its_condition_holds_on() {
    let sheet = parse_stylesheet("@media (min-width: 600px) { .x { color: red; } }").unwrap();
    let rule = &sheet.rules[0];

    let wide = MediaEnvironment {
        viewport: crate::units::Viewport {
            width: 800.0,
            height: 600.0,
        },
        ..Default::default()
    };
    assert!(rule.applies_in(wide));
    assert!(!rule.applies_in(MediaEnvironment::default()));
}

#[test]
fn a_stored_rule_comes_back_asking_what_it_was_written_with() {
    let sheet = parse_stylesheet("@media (max-width: 480px) { .x:hover { color: red; } }").unwrap();
    let rule = &sheet.rules[0];
    let selector = rule.selectors.clone().remove(0);
    let condition =
        crate::parser::parse_media_condition(&rule.condition.as_ref().unwrap().to_string())
            .expect("a condition writes itself back as text this parser reads");

    let restored = crate::parser::parse_style_rule(
        &selector.to_string(),
        Some(condition),
        Vec::new(),
        rule.declarations.clone(),
    )
    .expect("a canonical selector round-trips");

    assert_eq!(&restored, rule);
}
