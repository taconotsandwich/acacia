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
    let mut builder = TestDom::multi();
    let root = builder.add_node("div", None, &["root"], None);
    let child = builder.add_node("span", None, &["child"], Some(root));
    let dom = builder.build();
    let sheet = crate::parser::parse_stylesheet(css).expect("test css must parse");

    let root_style = resolve_style(&dom, root, None, std::slice::from_ref(&sheet));
    let child_style = resolve_style(&dom, child, Some(&root_style), &[sheet]);
    (root_style, child_style)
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
    assert!(diagnostics[0].to_string().contains("calc(2em + 10)"));
}
