// `content` is the property that says a derived box exists, and it is read on
// the box rather than on the element the box hangs off. These tests pin the
// three things that follow: which pseudo-element names the engine accepts at
// all, that an element's own style never carries content however a rule was
// written, and that an `attr()` is read once, against the document.

/// The style of `slot` on the single node of `dom`, under the sheet `css`.
fn resolve_slot(dom: &TestDom, slot: PseudoElement, css: &str) -> Option<ComputedStyle> {
    let sheet = parse_stylesheet(css).expect("test css must parse");
    let element = resolve_style(dom, 0, None, std::slice::from_ref(&sheet));
    StyleResolver::resolve_pseudo_element(
        dom,
        0,
        slot,
        PseudoState::empty(),
        &element,
        &[sheet],
        StyleContext::on(MediaEnvironment::default()),
    )
}

#[test]
fn content_parses_the_three_things_it_can_say() {
    let dom = TestDom::single("div").with_attribute("data-label", "authored");

    assert_eq!(
        resolve_slot(
            &dom,
            PseudoElement::Before,
            r#"div::before { content: "mark"; }"#
        )
        .expect("the rule derives a box")
        .content,
        GeneratedContent::Text(String::from("mark"))
    );
    assert_eq!(
        resolve_slot(
            &dom,
            PseudoElement::Before,
            "div::before { content: none; }"
        )
        .expect("the rule is matched even though it derives nothing")
        .content,
        GeneratedContent::None
    );
    // The attribute is read here, so nothing downstream ever sees an `attr()`.
    assert_eq!(
        resolve_slot(
            &dom,
            PseudoElement::Before,
            "div::before { content: attr(data-label); }"
        )
        .expect("the rule derives a box")
        .content,
        GeneratedContent::Text(String::from("authored"))
    );
    assert_eq!(
        resolve_slot(
            &dom,
            PseudoElement::Before,
            r#"div::before { content: "[" attr(data-label) "]"; }"#
        )
        .expect("the rule derives a box")
        .content,
        GeneratedContent::Text(String::from("[authored]"))
    );
    assert_eq!(
        resolve_slot(&dom, PseudoElement::Before, "div::before { content: normal; }")
            .expect("normal parses cleanly")
            .content,
        GeneratedContent::Normal
    );
}

#[test]
fn a_content_value_the_grammar_refuses_leaves_the_slot_with_the_initial_one() {
    let dom = TestDom::single("div");
    let style = resolve_slot(
        &dom,
        PseudoElement::Before,
        "div::before { content: url(mark.png); color: red; }",
    )
    .expect("the rule still matches");

    assert_eq!(
        style.content,
        GeneratedContent::Normal,
        "a value the grammar refuses derives no box"
    );
    assert!(
        (style.color.r - 1.0).abs() < 0.01,
        "and the declarations beside it are unaffected"
    );
}

#[test]
fn an_attr_that_names_nothing_the_document_gave_reads_as_empty() {
    let dom = TestDom::single("div");
    let style = resolve_slot(
        &dom,
        PseudoElement::Before,
        "div::before { content: attr(data-missing); }",
    )
    .expect("the rule derives a box");

    assert_eq!(
        style.content,
        GeneratedContent::Text(String::new()),
        "a box holding nothing is still a box, which is what CSS says"
    );
}

#[test]
fn an_element_carries_no_content_however_a_rule_declares_it() {
    let dom = TestDom::single("div").with_attribute("data-label", "authored");
    let sheet = parse_stylesheet(
        r#"div { content: "on the element"; }
           div::before { content: "on the box"; }"#,
    )
    .expect("test css must parse");

    let element = resolve_style(&dom, 0, None, std::slice::from_ref(&sheet));
    assert_eq!(
        element.content,
        GeneratedContent::Normal,
        "an element's own style always says there is no box"
    );

    let derived = StyleResolver::resolve_pseudo_element(
        &dom,
        0,
        PseudoElement::Before,
        PseudoState::empty(),
        &element,
        &[sheet],
        StyleContext::on(MediaEnvironment::default()),
    )
    .expect("the rule derives a box");
    assert_eq!(
        derived.content,
        GeneratedContent::Text(String::from("on the box")),
        "and the box reads only the rule written on the box"
    );
}

#[test]
fn only_the_supported_pseudo_elements_are_parsed() {
    for selector in [
        "div::before",
        "div::after",
        "div::selection",
        "div::placeholder",
        "div::backdrop",
    ] {
        let sheet = parse_stylesheet(&format!("{selector} {{ color: red; }}"))
            .expect("test css must parse");
        assert_eq!(sheet.rules.len(), 1, "{selector} is one the engine has");
    }

    for selector in [
        "div::first-line",
        "div::first-letter",
        "div::marker",
    ] {
        let (sheet, diagnostics) =
            parse_stylesheet_with_diagnostics(&format!("{selector} {{ color: red; }}"));
        assert!(
            sheet.rules.is_empty(),
            "{selector} names no fragment this engine has, so the rule never applies"
        );
        assert_eq!(
            diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.reason == CssDropReason::UnsupportedSelector)
                .count(),
            1,
            "and the author is told which selector was dropped: {selector}"
        );
    }
}

#[test]
fn a_derived_box_inherits_from_the_element_it_hangs_off() {
    let dom = TestDom::single("div");
    let style = resolve_slot(
        &dom,
        PseudoElement::Before,
        r#"div { color: rgb(0, 0, 255); font-size: 20px; }
           div::before { content: "mark"; }"#,
    )
    .expect("the rule derives a box");

    assert!((style.color.b - 1.0).abs() < 0.01, "colour inherits");
    assert_eq!(style.font_size, 20.0, "so does the font size it shapes at");
}
