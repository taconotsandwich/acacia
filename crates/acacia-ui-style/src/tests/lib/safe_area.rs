// -----------------------------------------------------------------------
// Safe-area environment values reaching computed values through the cascade
// -----------------------------------------------------------------------

/// The computed style of a lone element the stylesheet matches by class, on a
/// surface whose insets are `top`, `right`, `bottom` and `left`.
fn under_insets(css: &str, top: f32, right: f32, bottom: f32, left: f32) -> ComputedStyle {
    on_safe_area(css, top, right, bottom, left).0
}

/// The same, with every value the cascade refused.
fn on_safe_area(
    css: &str,
    top: f32,
    right: f32,
    bottom: f32,
    left: f32,
) -> (ComputedStyle, Vec<StyleDiagnostic>) {
    let dom = TestDom::single("div").with_class("x");
    let sheet = crate::parser::parse_stylesheet(css).expect("test css must parse");
    let media = MediaEnvironment {
        safe_area: SafeArea {
            top,
            right,
            bottom,
            left,
        },
        ..Default::default()
    };
    StyleResolver::resolve_with_diagnostics(&dom, ent(0), None, &[sheet], StyleContext::on(media))
}

#[test]
fn an_env_length_is_the_inset_the_surface_reported() {
    let style = under_insets(
        ".x { padding-top: env(safe-area-inset-top); \
         padding-bottom: env(safe-area-inset-bottom); }",
        44.0,
        0.0,
        34.0,
        0.0,
    );

    assert_eq!(style.padding.top, LengthPercentage::Px(44.0));
    assert_eq!(style.padding.bottom, LengthPercentage::Px(34.0));
}

#[test]
fn an_env_length_stands_wherever_a_length_does() {
    let style = under_insets(
        ".x { padding-top: calc(env(safe-area-inset-top) + 8px); \
         margin-top: max(env(safe-area-inset-top), 12px); \
         width: env(safe-area-inset-left); }",
        44.0,
        0.0,
        0.0,
        16.0,
    );

    assert_eq!(style.padding.top, LengthPercentage::Px(52.0));
    assert_eq!(style.margin.top, LengthPercentageAuto::Px(44.0));
    assert_eq!(style.width, LengthPercentageAuto::Px(16.0));
}

#[test]
fn a_custom_property_may_stand_for_an_env() {
    let style = under_insets(
        ".x { --pad: env(safe-area-inset-top); padding-top: var(--pad); }",
        44.0,
        0.0,
        0.0,
        0.0,
    );

    assert_eq!(
        style.padding.top,
        LengthPercentage::Px(44.0),
        "the substituted stream is answered like any other"
    );
}

#[test]
fn a_computed_style_says_it_read_the_safe_area() {
    let read = under_insets(
        ".x { padding-top: env(safe-area-inset-top); }",
        44.0,
        0.0,
        0.0,
        0.0,
    );
    assert!(read.unit_dependencies.safe_area());
    assert!(read.unit_dependencies.any());

    let fell_back = under_insets(
        ".x { padding-top: env(titlebar-area-height, 8px); }",
        44.0,
        0.0,
        0.0,
        0.0,
    );
    assert!(
        !fell_back.unit_dependencies.safe_area(),
        "a value that only took a fallback cannot change when the surface does"
    );

    let neither = under_insets(".x { padding-top: 8px; }", 44.0, 0.0, 0.0, 0.0);
    assert!(!neither.unit_dependencies.any());
}

#[test]
fn a_value_that_asks_the_surface_is_not_read_where_it_is_written() {
    let sheet = crate::parser::parse_stylesheet(".x { padding-top: env(safe-area-inset-top); }")
        .expect("test css must parse");

    assert_eq!(
        sheet.rules[0].declarations[0].parsed(),
        None,
        "what it says is decided by the surface, which is not known here"
    );
}

#[test]
fn an_unreported_name_without_a_fallback_is_refused_and_reported() {
    let (style, refused) = on_safe_area(
        ".x { padding-top: env(titlebar-area-height); }",
        44.0,
        0.0,
        0.0,
        0.0,
    );

    assert_eq!(
        style.padding.top,
        LengthPercentage::Px(0.0),
        "a value the surface cannot answer is dropped, not guessed at"
    );
    assert_eq!(refused.len(), 1);
    assert_eq!(
        refused[0].refusal,
        StyleRefusal::UnknownEnvironmentValue("titlebar-area-height".to_owned())
    );
    assert_eq!(
        refused[0].to_string(),
        "unreported `env(titlebar-area-height)` for `padding-top`: \
         `env(titlebar-area-height)`, written at line 1, column 19"
    );
}

#[test]
fn a_rule_under_a_safe_area_condition_applies_only_while_it_holds() {
    const CSS: &str = r#"
        .x { padding-top: 0px; }
        @media (min-safe-area-inset-top: 20px) { .x { padding-top: 44px; } }
    "#;

    assert_eq!(
        under_insets(CSS, 44.0, 0.0, 0.0, 0.0).padding.top,
        LengthPercentage::Px(44.0)
    );
    assert_eq!(
        under_insets(CSS, 0.0, 0.0, 0.0, 0.0).padding.top,
        LengthPercentage::Px(0.0),
        "the rule outside the block is what is left when nothing covers the top"
    );
}

#[test]
fn only_the_elements_a_flipped_safe_area_rule_matches_are_read_again() {
    let mut builder = TestDom::multi();
    let root = builder.add_node("div", None, &["root"], None);
    builder.add_node("div", None, &["x"], Some(root));
    builder.add_node("span", None, &["y"], Some(root));
    let dom = builder.build();
    let sheets = [crate::parser::parse_stylesheet(
        "@media (min-safe-area-inset-top: 20px) { .x { padding-top: 44px; } }",
    )
    .expect("test css must parse")];

    let bare = MediaEnvironment::default();
    let notched = MediaEnvironment {
        safe_area: SafeArea {
            top: 44.0,
            ..SafeArea::ZERO
        },
        ..bare
    };

    assert_eq!(
        condition_flip_readers(&dom, (0..3).map(ent), &sheets, bare, notched),
        vec![ent(1)],
        "the element the flipped rule matches, and no other"
    );
    assert!(
        condition_flip_readers(&dom, (0..3).map(ent), &sheets, bare, bare).is_empty(),
        "a surface that reported the same insets asks nothing again"
    );
}
