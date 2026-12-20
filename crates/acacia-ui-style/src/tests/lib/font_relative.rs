use crate::units::FontUnitMetrics;

// -----------------------------------------------------------------------
// Font-relative units reaching computed values through the cascade
// -----------------------------------------------------------------------

/// The computed style of a lone element the stylesheet matches by class.
fn one_element(css: &str) -> ComputedStyle {
    let dom = TestDom::single("div").with_class("x");
    let sheet = crate::parser::parse_stylesheet(css).expect("test css must parse");
    resolve_style(&dom, 0, None, &[sheet])
}

/// The computed styles of a root element and a child under it, both matched by
/// class, with the root resolved as the document root.
fn root_and_child(css: &str) -> (ComputedStyle, ComputedStyle) {
    root_and_child_in(css, &())
}

/// [`root_and_child`], with `ch` and `ex` measured in `fonts`.
fn root_and_child_in(css: &str, fonts: &dyn crate::units::FontMetrics) -> (ComputedStyle, ComputedStyle) {
    let mut builder = TestDom::multi();
    let root = builder.add_node("div", None, &["root"], None);
    let child = builder.add_node("span", None, &["child"], Some(root));
    let dom = builder.build();
    let sheet = crate::parser::parse_stylesheet(css).expect("test css must parse");
    let scope = StyleContext {
        media: MediaEnvironment::default(),
        containers: &(),
        fonts,
    };

    let root_style = StyleResolver::resolve(&dom, root, None, std::slice::from_ref(&sheet), scope);
    let child_style = StyleResolver::resolve(&dom, child, Some(&root_style), &[sheet], scope);
    (root_style, child_style)
}

/// Fonts in which only the family `Wide` states its metrics: a `0` that is
/// `0.625em` wide and an x-height of `0.375em`.
struct WideFonts;

impl crate::units::FontMetrics for WideFonts {
    fn unit_metrics(&self, family: &str, _weight: u16, _style: FontStyle) -> crate::units::FontUnitMetrics {
        if family == "Wide" {
            crate::units::FontUnitMetrics {
                zero_advance: Some(0.625),
                x_height: Some(0.375),
                ..FontUnitMetrics::default()
            }
        } else {
            FontUnitMetrics::default()
        }
    }
}

/// Fonts in which only the family `Spaced` states its vertical metrics: an
/// ascent of `0.75em`, a descent of `0.25em` and a line gap of `0.375em`.
struct SpacedFonts;

impl crate::units::FontMetrics for SpacedFonts {
    fn unit_metrics(&self, family: &str, _weight: u16, _style: FontStyle) -> crate::units::FontUnitMetrics {
        if family == "Spaced" {
            crate::units::FontUnitMetrics {
                ascent: Some(0.75),
                descent: Some(0.25),
                line_gap: Some(0.375),
                ..FontUnitMetrics::default()
            }
        } else {
            FontUnitMetrics::default()
        }
    }
}

#[test]
fn a_normal_line_height_is_the_fonts_ascent_descent_and_line_gap() {
    let (_, spaced) = root_and_child_in(
        ".root { font-size: 16px; } .child { font-family: Spaced; width: 1lh; }",
        &SpacedFonts,
    );
    assert_eq!(spaced.width, LengthPercentageAuto::Px(22.0));
    assert_eq!(spaced.line_height, crate::property::LineHeight::Normal);

    let (root, _) = root_and_child_in(".root { font-family: Spaced; font-size: 20px; }", &SpacedFonts);
    assert_eq!(root.root_line_height, 27.5);
}

#[test]
fn a_normal_line_height_inherited_is_measured_in_the_childs_own_font() {
    let (_, child) = root_and_child_in(
        ".root { font-family: Spaced; font-size: 16px; } .child { font-family: Other; width: 1lh; }",
        &SpacedFonts,
    );
    assert_eq!(child.width, LengthPercentageAuto::Px(19.2));
}

#[test]
fn a_font_without_vertical_metrics_leaves_a_normal_line_height_at_1_2_em() {
    let (_, child) = root_and_child_in(
        ".root { font-size: 10px; } .child { font-family: Wide; width: 1lh; }",
        &WideFonts,
    );
    assert_eq!(child.width, LengthPercentageAuto::Px(12.0));
}

#[test]
fn a_line_height_that_is_not_normal_ignores_the_fonts_metrics() {
    let (_, child) = root_and_child_in(
        ".root { font-size: 10px; } .child { font-family: Spaced; line-height: 2; width: 1lh; height: 3em; }",
        &SpacedFonts,
    );
    assert_eq!(child.width, LengthPercentageAuto::Px(20.0));

    let (_, child) = root_and_child_in(
        ".root { font-size: 10px; } .child { font-family: Spaced; line-height: 30px; width: 1lh; }",
        &SpacedFonts,
    );
    assert_eq!(child.width, LengthPercentageAuto::Px(30.0));

    let (_, child) = root_and_child_in(
        ".root { font-size: 10px; } .child { font-family: Spaced; line-height: 150%; width: 1lh; }",
        &SpacedFonts,
    );
    assert_eq!(child.width, LengthPercentageAuto::Px(15.0));
}

#[test]
fn ch_and_ex_measure_the_elements_own_first_available_font() {
    let (_, wide) = root_and_child_in(
        ".root { font-size: 20px; } .child { width: 2ch; height: 2ex; font-family: Wide; }",
        &WideFonts,
    );
    assert_eq!(
        wide.width,
        LengthPercentageAuto::Px(25.0),
        "the font the element settles on is the one measured, wherever it is declared"
    );
    assert_eq!(wide.height, LengthPercentageAuto::Px(15.0));
    assert!(wide.unit_dependencies.font_metrics());

    let (_, silent) = root_and_child_in(
        ".root { font-size: 20px; font-family: Wide; } .child { font-family: Other; width: 2ch; height: 2ex; }",
        &WideFonts,
    );
    assert_eq!(
        (silent.width, silent.height),
        (LengthPercentageAuto::Px(20.0), LengthPercentageAuto::Px(20.0)),
        "a font that states neither is measured at half an em"
    );
}

#[test]
fn an_ex_on_font_size_measures_the_parents_font() {
    let (_, child) = root_and_child_in(
        ".root { font-size: 16px; font-family: Wide; } .child { font-family: Other; font-size: 2ex; }",
        &WideFonts,
    );
    assert_eq!(child.font_size, 12.0, "the declaration that decides the font cannot read it");

    let (_, child) = root_and_child_in(
        ".root { font-size: 16px; } .child { font-family: Wide; font-size: 2ex; width: 2ex; }",
        &WideFonts,
    );
    assert_eq!(child.font_size, 16.0);
    assert_eq!(child.width, LengthPercentageAuto::Px(12.0));
}

#[test]
fn an_lh_length_is_the_elements_own_computed_line_height() {
    let style = one_element(".x { width: 2lh; font-size: 10px; line-height: 3; }");
    assert_eq!(style.width, LengthPercentageAuto::Px(60.0));

    let normal = one_element(".x { font-size: 10px; width: 1lh; }");
    assert_eq!(
        normal.width,
        LengthPercentageAuto::Px(crate::property::LineHeight::Normal.resolve(10.0, FontUnitMetrics::default()))
    );
    assert!(normal.unit_dependencies.font());
}

#[test]
fn an_lh_on_font_size_or_line_height_is_the_parents_line_height() {
    let (_, child) = root_and_child(".root { line-height: 20px; } .child { line-height: 2lh; }");
    assert_eq!(child.line_height, crate::property::LineHeight::Px(40.0));

    let (_, child) = root_and_child(".root { line-height: 20px; } .child { font-size: 1lh; }");
    assert_eq!(child.font_size, 20.0);
}

#[test]
fn an_rlh_is_the_roots_line_height_and_the_initial_one_on_the_roots_own() {
    let initial = crate::property::LineHeight::Normal.resolve(INITIAL_FONT_SIZE, FontUnitMetrics::default());
    let (root, child) = root_and_child(".root { font-size: 10px; line-height: 2rlh; } .child { width: 1rlh; }");

    assert_eq!(root.line_height, crate::property::LineHeight::Px(initial * 2.0));
    assert_eq!(root.root_line_height, initial * 2.0);
    assert_eq!(child.root_line_height, initial * 2.0, "the root's line height inherits");
    assert_eq!(child.width, LengthPercentageAuto::Px(initial * 2.0));
    assert!(child.unit_dependencies.root_font());
}

#[test]
fn an_em_length_is_a_multiple_of_the_elements_own_font_size() {
    let style = one_element(".x { font-size: 20px; width: 3em; }");

    assert_eq!(style.width, LengthPercentageAuto::Px(60.0));
}

#[test]
fn a_font_size_decides_an_em_written_before_it() {
    let style = one_element(".x { width: 3em; font-size: 20px; }");

    assert_eq!(
        style.width,
        LengthPercentageAuto::Px(60.0),
        "the font size in force is what the element ends up with, not what it \
         had when the length was written"
    );
}

#[test]
fn an_em_on_font_size_is_a_multiple_of_the_inherited_font_size() {
    let (root, child) = root_and_child(".root { font-size: 20px; } .child { font-size: 1.5em; }");

    assert_eq!(root.font_size, 20.0);
    assert_eq!(child.font_size, 30.0);
}

#[test]
fn an_element_measures_em_against_the_font_size_it_set_itself() {
    let (_, child) = root_and_child(
        ".root { font-size: 20px; } .child { font-size: 2em; width: 1em; height: 1px; }",
    );

    assert_eq!(child.font_size, 40.0);
    assert_eq!(
        child.width,
        LengthPercentageAuto::Px(40.0),
        "`em` elsewhere is the font size the element settled on"
    );
}

#[test]
fn a_rem_length_is_a_multiple_of_the_root_font_size() {
    let (root, child) =
        root_and_child(".root { font-size: 32px; } .child { font-size: 8px; width: 2rem; }");

    assert_eq!(root.root_font_size, 32.0);
    assert_eq!(child.root_font_size, 32.0, "the root's font size inherits");
    assert_eq!(
        child.width,
        LengthPercentageAuto::Px(64.0),
        "`rem` is the root's font size and not the element's own"
    );
}

#[test]
fn a_rem_on_the_roots_own_font_size_is_the_initial_font_size() {
    let (root, _) = root_and_child(".root { font-size: 2rem; }");

    assert_eq!(
        root.font_size, 32.0,
        "the declaration that decides the root font size cannot read it"
    );
    assert_eq!(root.root_font_size, 32.0);
}

#[test]
fn font_relative_units_stand_wherever_a_length_does() {
    let style = one_element(
        ".x { font-size: 10px; width: calc(2em + 5px); padding: 1em 2px; \
         margin-top: min(3em, 100px); background-size: 4em; }",
    );

    assert_eq!(style.width, LengthPercentageAuto::Px(25.0));
    assert_eq!(style.padding.top, LengthPercentage::Px(10.0));
    assert_eq!(style.padding.right, LengthPercentage::Px(2.0));
    assert_eq!(style.margin.top, LengthPercentageAuto::Px(30.0));
    assert_eq!(
        style.background_size,
        vec![BackgroundSize::Explicit {
            width: BackgroundSizeValue::Length(LengthPercentage::Px(40.0)),
            height: BackgroundSizeValue::Auto,
        }],
        "every grammar that takes a length takes these units"
    );
}

#[test]
fn a_custom_property_holding_an_em_is_measured_on_the_element_that_reads_it() {
    let (_, child) = root_and_child(
        ".root { --pad: 2em; font-size: 10px; } .child { font-size: 30px; width: var(--pad); }",
    );

    assert_eq!(
        child.width,
        LengthPercentageAuto::Px(60.0),
        "a token stream is measured where it is read, not where it is written"
    );
    assert!(child.unit_dependencies.font());
}

#[test]
fn a_computed_style_says_which_element_dependent_units_it_used() {
    let both = one_element(".x { width: 2em; height: 1rem; }");
    assert!(both.unit_dependencies.font());
    assert!(both.unit_dependencies.root_font());

    let neither = one_element(".x { width: 2px; }");
    assert!(!neither.unit_dependencies.any());
}

#[test]
fn a_value_with_an_element_dependent_unit_is_not_read_where_it_is_written() {
    let sheet = crate::parser::parse_stylesheet(".x { width: 2em; height: 2px; }")
        .expect("test css must parse");
    let declarations = &sheet.rules[0].declarations;

    assert_eq!(
        declarations[0].parsed(),
        None,
        "what `2em` is worth is not known where it is written"
    );
    assert!(
        declarations[1].parsed().is_some(),
        "a length that says the same thing everywhere still is"
    );
}

#[test]
fn a_font_relative_value_the_grammar_refuses_is_reported() {
    let dom = TestDom::single("div").with_class("x");
    let mixed = crate::parser::parse_stylesheet(".x { width: calc(2em + 10%); }")
        .expect("test css must parse");
    let (mixed_style, mixed_diags) = resolve_style_with_diagnostics(&dom, 0, None, &[mixed]);
    assert!(mixed_diags.is_empty());
    let LengthPercentageAuto::Calc(calc_id) = mixed_style.width else {
        panic!("expected mixed CalcId, got {:?}", mixed_style.width);
    };
    assert!((calc_id.evaluate(200.0) - 52.0).abs() < 1e-4);

    let bad = crate::parser::parse_stylesheet(".x { width: calc(2em + 10); }")
        .expect("test css must parse");
    let (style, diagnostics) = resolve_style_with_diagnostics(&dom, 0, None, &[bad]);

    assert_eq!(style.width, LengthPercentageAuto::Auto);
    assert_eq!(diagnostics.len(), 1);
    assert_eq!(diagnostics[0].written_as, "width");
    assert_eq!(diagnostics[0].value, "calc(2em + 10)");
    assert_eq!(diagnostics[0].refusal, crate::StyleRefusal::UnsupportedValue);
}

#[test]
fn normal_line_height_snaps_each_vertical_metric_to_device_pixels() {
    let metrics = FontUnitMetrics {
        ascent: Some(0.92),
        descent: Some(0.28),
        line_gap: Some(0.05),
        ..FontUnitMetrics::default()
    };
    let lh = crate::property::LineHeight::Normal;
    // At 12px: ascent=11.04, descent=3.36, gap=0.60 -> 1x: 11 + 3 + 1 = 15.0; 2x: 11.0 + 3.5 + 0.5 = 15.0
    assert_eq!(lh.resolve_on_device_pixels(12.0, metrics, 1.0), 15.0);
    // At 15px: ascent=13.8, descent=4.2, gap=0.75 -> 1x: 14 + 4 + 1 = 19.0; 2x: 14.0 + 4.0 + 1.0 = 19.0
    // At 20px with 0.75 / 0.25 / 0.375 -> 15.0 / 5.0 / 7.5: 1x -> 28.0, 2x -> 27.5
    let spaced = FontUnitMetrics {
        ascent: Some(0.75),
        descent: Some(0.25),
        line_gap: Some(0.375),
        ..FontUnitMetrics::default()
    };
    assert_eq!(lh.resolve_on_device_pixels(20.0, spaced, 1.0), 28.0);
    assert_eq!(lh.resolve_on_device_pixels(20.0, spaced, 2.0), 27.5);
    assert_eq!(
        crate::property::LineHeight::Number(1.3).resolve_on_device_pixels(10.0, spaced, 1.0),
        13.0
    );
}
