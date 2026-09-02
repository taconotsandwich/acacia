// -----------------------------------------------------------------------
// Custom properties reaching computed values through the cascade
// -----------------------------------------------------------------------

/// A parent and its child, with a stylesheet that matches both by class.
fn parent_and_child(css: &str) -> (TestDom, Stylesheet, u32, u32) {
    let mut builder = TestDom::multi();
    let parent = builder.add_node("div", None, &["parent"], None);
    let child = builder.add_node("span", None, &["child"], Some(parent));
    let sheet = crate::parser::parse_stylesheet(css).expect("test css must parse");
    (builder.build(), sheet, parent, child)
}

#[test]
fn a_var_takes_the_custom_property_declared_on_the_same_element() {
    let dom = TestDom::single("div").with_class("x");
    let sheet = crate::parser::parse_stylesheet(".x { --gap: 12px; width: var(--gap); }")
        .expect("test css must parse");

    let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);

    assert_eq!(style.width, LengthPercentageAuto::Px(12.0));
}

#[test]
fn a_custom_property_inherits_and_a_descendant_reads_it() {
    let (dom, sheet, parent, child) =
        parent_and_child(".parent { --gap: 7px; } .child { width: var(--gap); }");

    let parent_style = StyleResolver::resolve(&dom, parent, None, std::slice::from_ref(&sheet));
    let child_style = StyleResolver::resolve(&dom, child, Some(&parent_style), &[sheet]);

    assert_eq!(parent_style.custom_properties.get("--gap"), Some("7px"));
    assert_eq!(child_style.width, LengthPercentageAuto::Px(7.0));
    assert!(
        child_style.custom_dependencies.reads("--gap"),
        "the child's style depends on the custom property it read"
    );
    assert!(parent_style.custom_dependencies.declares("--gap"));
}

#[test]
fn an_element_that_declares_nothing_shares_the_environment_it_inherited() {
    let (dom, sheet, parent, child) = parent_and_child(".parent { --gap: 7px; }");

    let parent_style = StyleResolver::resolve(&dom, parent, None, std::slice::from_ref(&sheet));
    let child_style = StyleResolver::resolve(&dom, child, Some(&parent_style), &[sheet]);

    assert!(std::sync::Arc::ptr_eq(
        &parent_style.custom_properties,
        &child_style.custom_properties
    ));
}

#[test]
fn the_cascade_picks_one_winner_per_custom_property() {
    let dom = TestDom::single("div").with_class("x").with_id("y");
    let sheet = crate::parser::parse_stylesheet(
        "#y { --gap: 2px; } .x { --gap: 9px; } .x { width: var(--gap); }",
    )
    .expect("test css must parse");

    let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);

    assert_eq!(
        style.width,
        LengthPercentageAuto::Px(2.0),
        "specificity orders custom properties like every other declaration"
    );
}

#[test]
fn a_var_in_a_shorthand_writes_every_longhand_it_can_write() {
    let dom = TestDom::single("div").with_class("x");
    let sheet = crate::parser::parse_stylesheet(".x { --sides: 1px 2px; margin: var(--sides); }")
        .expect("test css must parse");

    let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);

    assert_eq!(style.margin.top, LengthPercentageAuto::Px(1.0));
    assert_eq!(style.margin.right, LengthPercentageAuto::Px(2.0));
    assert_eq!(style.margin.bottom, LengthPercentageAuto::Px(1.0));
    assert_eq!(style.margin.left, LengthPercentageAuto::Px(2.0));
}

#[test]
fn a_var_with_a_fallback_uses_it_when_nothing_declares_the_name() {
    let dom = TestDom::single("div").with_class("x");
    let sheet = crate::parser::parse_stylesheet(".x { width: var(--gap, 5px); }")
        .expect("test css must parse");

    let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);

    assert_eq!(style.width, LengthPercentageAuto::Px(5.0));
}

#[test]
fn a_declaration_whose_var_stands_for_nothing_leaves_its_longhand_alone() {
    let dom = TestDom::single("div").with_class("x");
    let sheet = crate::parser::parse_stylesheet(".x { width: 3px; height: var(--gap); }")
        .expect("test css must parse");

    let (style, refused) = StyleResolver::resolve_with_diagnostics(&dom, 0, None, &[sheet]);

    assert_eq!(style.width, LengthPercentageAuto::Px(3.0));
    assert_eq!(
        style.height,
        LengthPercentageAuto::Auto,
        "a value invalid once the environment is known is dropped, not guessed at"
    );
    assert_eq!(refused.len(), 1);
    assert_eq!(
        refused[0].refusal,
        StyleRefusal::UnresolvedReference("--gap".to_owned())
    );
    assert_eq!(
        refused[0].to_string(),
        "unresolved `var(--gap)` for `height`: `var(--gap)`, written at line 1, column 26"
    );
}

#[test]
fn a_declaration_whose_var_reads_a_value_the_grammar_refuses_is_reported() {
    let dom = TestDom::single("div").with_class("x");
    let sheet = crate::parser::parse_stylesheet(".x { --gap: banana; width: var(--gap); }")
        .expect("test css must parse");

    let (style, refused) = StyleResolver::resolve_with_diagnostics(&dom, 0, None, &[sheet]);

    assert_eq!(style.width, LengthPercentageAuto::Auto);
    assert_eq!(refused.len(), 1);
    assert_eq!(refused[0].refusal, StyleRefusal::UnsupportedValue);
}

#[test]
fn a_custom_property_in_a_cycle_reaches_no_declaration_that_reads_it() {
    let dom = TestDom::single("div").with_class("x");
    let sheet = crate::parser::parse_stylesheet(
        ".x { --a: var(--b); --b: var(--a); width: var(--a, 6px); }",
    )
    .expect("test css must parse");

    let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);

    assert_eq!(
        style.width,
        LengthPercentageAuto::Px(6.0),
        "a cycle makes the name stand for nothing, so the fallback is used"
    );
}

#[test]
fn a_runtime_override_may_read_a_custom_property() {
    let dom = TestDom::single("div")
        .with_class("x")
        .with_inline_style_property("width", "var(--gap)");
    let sheet =
        crate::parser::parse_stylesheet(".x { --gap: 4px; }").expect("test css must parse");

    let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);

    assert_eq!(style.width, LengthPercentageAuto::Px(4.0));
}

#[test]
fn a_custom_property_declaration_is_never_read_as_a_longhand() {
    let dom = TestDom::single("div").with_class("x");
    let sheet = crate::parser::parse_stylesheet(".x { --width: 40px; }")
        .expect("test css must parse");

    let (style, refused) = StyleResolver::resolve_with_diagnostics(&dom, 0, None, &[sheet]);

    assert_eq!(style.width, LengthPercentageAuto::Auto);
    assert!(refused.is_empty());
    assert_eq!(style.custom_properties.get("--width"), Some("40px"));
}

#[test]
fn a_math_function_may_read_a_custom_property() {
    let dom = TestDom::single("div").with_class("x");
    let sheet = crate::parser::parse_stylesheet(".x { --gap: 4px; width: calc(var(--gap) * 2); }")
        .expect("test css must parse");

    let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);

    assert_eq!(style.width, LengthPercentageAuto::Px(8.0));
}

#[test]
fn a_custom_property_may_hold_a_whole_math_function() {
    let dom = TestDom::single("div").with_class("x");
    let sheet = crate::parser::parse_stylesheet(".x { --half: calc(50% / 2); width: var(--half); }")
        .expect("test css must parse");

    let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);

    assert_eq!(style.width, LengthPercentageAuto::Percent(25.0));
}

#[test]
fn a_math_function_may_be_a_var_fallback() {
    let dom = TestDom::single("div").with_class("x");
    let sheet = crate::parser::parse_stylesheet(".x { width: var(--gap, calc(2px * 3)); }")
        .expect("test css must parse");

    let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);

    assert_eq!(style.width, LengthPercentageAuto::Px(6.0));
}

/// A math function is read once the environment is known, like every other
/// value: an unresolved reference inside one is refused with the reference it
/// could not resolve, not with an arithmetic complaint.
#[test]
fn a_math_function_whose_var_stands_for_nothing_has_no_value() {
    let dom = TestDom::single("div").with_class("x");
    let sheet = crate::parser::parse_stylesheet(".x { width: calc(var(--gap) * 2); }")
        .expect("test css must parse");

    let (style, refused) = StyleResolver::resolve_with_diagnostics(&dom, 0, None, &[sheet]);

    assert_eq!(style.width, LengthPercentageAuto::Auto);
    assert_eq!(refused.len(), 1);
    assert_eq!(
        refused[0].refusal,
        StyleRefusal::UnresolvedReference("--gap".to_owned())
    );
}

/// A custom property is substituted as it was written, so a math function that
/// reads one is read whole, once, after the substitution: nothing evaluates a
/// half of it and writes the result back out for a second pass.
#[test]
fn a_math_function_reading_a_custom_property_is_read_after_substitution() {
    let dom = TestDom::single("div").with_class("x");
    let sheet = crate::parser::parse_stylesheet(
        ".x { --outer: 10px; --inner: calc(var(--outer) / 2); width: calc(var(--inner) + 1px); }",
    )
    .expect("test css must parse");

    let style = StyleResolver::resolve(&dom, 0, None, &[sheet]);

    assert_eq!(style.width, LengthPercentageAuto::Px(6.0));
}
