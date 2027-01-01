// -----------------------------------------------------------------------
// Authored media conditions deciding which rules reach the cascade
// -----------------------------------------------------------------------

/// The computed style of a lone `div.x` on `media`, under `css`.
fn on_surface(css: &str, media: MediaEnvironment) -> ComputedStyle {
    let dom = TestDom::single("div").with_class("x");
    let sheet = crate::parser::parse_stylesheet(css).expect("test css must parse");
    StyleResolver::resolve(&dom, ent(0), None, &[sheet], StyleContext::on(media))
}

/// A surface `width` layout pixels wide, 600 tall.
fn wide(width: f32) -> MediaEnvironment {
    MediaEnvironment {
        viewport: Viewport {
            width,
            height: 600.0,
        },
        ..Default::default()
    }
}

const RESPONSIVE: &str = r#"
    .x { width: 100px; }
    @media (min-width: 600px) { .x { width: 200px; } }
"#;

#[test]
fn a_rule_under_a_condition_applies_only_while_it_holds() {
    assert_eq!(
        on_surface(RESPONSIVE, wide(800.0)).width,
        LengthPercentageAuto::Px(200.0)
    );
    assert_eq!(
        on_surface(RESPONSIVE, wide(400.0)).width,
        LengthPercentageAuto::Px(100.0),
        "the rule outside the block is what is left when the condition fails"
    );
}

#[test]
fn a_rule_that_does_not_apply_loses_to_nothing() {
    // A conditional rule the surface does not answer is not a weaker rule: it
    // is not there at all, so a later unconditional one does not have to
    // outrank it.
    let css = r#"
        @media (max-width: 500px) { #a { width: 10px; } }
        .x { width: 30px; }
    "#;
    let dom = TestDom::single("div").with_class("x").with_id("a");
    let sheet = crate::parser::parse_stylesheet(css).expect("test css must parse");

    assert_eq!(
        StyleResolver::resolve(
            &dom,
            ent(0),
            None,
            std::slice::from_ref(&sheet),
            StyleContext::on(wide(400.0)),
        )
        .width,
        LengthPercentageAuto::Px(10.0),
        "an id selector still outranks a class selector while it applies"
    );
    assert_eq!(
        StyleResolver::resolve(&dom, ent(0), None, &[sheet], StyleContext::on(wide(800.0))).width,
        LengthPercentageAuto::Px(30.0)
    );
}

#[test]
fn a_condition_reads_the_surface_and_not_the_element() {
    // Both halves of the surface are asked about the whole document, so an
    // element inherits nothing and decides nothing about which rules apply.
    let css = "@media (orientation: portrait) { .x { color: red; } }";
    let portrait = MediaEnvironment {
        viewport: Viewport {
            width: 400.0,
            height: 800.0,
        },
        ..Default::default()
    };

    assert!((on_surface(css, portrait).color.r() - 1.0).abs() < 0.01);
    assert!(on_surface(css, wide(800.0)).color.r() < 0.01);
}

#[test]
fn prefers_color_scheme_range_queries_and_forgiving_media_lists_work_in_cascade() {
    let css = r#"
        .x { width: 10px; }
        @media (400px <= width <= 800px) and (prefers-color-scheme: dark) {
            .x { width: 200px; }
        }
        @media (unsupported-query: 1), (width > 900px) {
            .x { width: 300px; }
        }
    "#;
    let light_mid = MediaEnvironment {
        viewport: Viewport {
            width: 600.0,
            height: 600.0,
        },
        ..Default::default()
    };
    let dark_mid = MediaEnvironment {
        color_scheme: crate::ColorScheme::Dark,
        ..light_mid
    };
    assert_eq!(on_surface(css, light_mid).width, LengthPercentageAuto::Px(10.0));
    assert_eq!(on_surface(css, dark_mid).width, LengthPercentageAuto::Px(200.0));
    assert_eq!(on_surface(css, wide(1000.0)).width, LengthPercentageAuto::Px(300.0));
}
