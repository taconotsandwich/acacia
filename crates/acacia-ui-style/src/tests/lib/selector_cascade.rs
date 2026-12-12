// -----------------------------------------------------------------------
// Multi-node TestDom builder for selector matching tests
// -----------------------------------------------------------------------

impl TestDom {
    fn multi() -> TestDomBuilder {
        TestDomBuilder { nodes: Vec::new() }
    }
}

struct TestDomBuilder {
    nodes: Vec<TestDomNode>,
}

#[test]
fn resolving_an_element_does_not_match_unrelated_selectors() {
    let dom = TestDom::single("div")
        .with_class("wanted")
        .with_class("wanted");
    CanonicalSelector::take_match_attempts();
    resolve_style(&dom, 0, None, &[]);
    let ua_attempts = CanonicalSelector::take_match_attempts();

    let mut css = String::from(".wanted { width: 17px; }");
    for index in 0..256 {
        css.push_str(&format!(".unrelated-{index} {{ width: 99px; }}"));
    }
    let sheet = parse_stylesheet(&css).unwrap();
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(style.width, LengthPercentageAuto::Px(17.0));
    assert_eq!(
        CanonicalSelector::take_match_attempts() - ua_attempts,
        1,
        "only the selector for this element's class needs matching"
    );
}

#[test]
fn selector_candidates_keep_source_order_and_read_current_hover() {
    let mut builder = TestDom::multi();
    let parent = builder.add_node("div", None, &["parent"], None);
    let target = builder.add_node("button", Some("target"), &["first", "second"], Some(parent));
    let mut dom = builder.build();
    let sheets = [parse_stylesheet(
        r#"
        .parent > button { width: 10px; }
        #target { width: 30px; }
        .first { height: 21px; }
        .second { height: 22px; }
        #target { width: 40px; }
        .first { height: 23px; }
        :not(.blocked) { min-width: 5px; }
        .parent .other { min-width: 99px; }
        #target:hover { width: 41px; }
        "#,
    )
    .unwrap()];
    let style = resolve_style(&dom, target, None, &sheets);
    assert_eq!(style.width, LengthPercentageAuto::Px(40.0));
    assert_eq!(style.height, LengthPercentageAuto::Px(23.0));
    assert_eq!(style.min_width, LengthPercentageAuto::Px(5.0));

    dom.nodes[target as usize].pseudo_state = PseudoState::HOVER;
    assert_eq!(
        resolve_style(&dom, target, None, &sheets).width,
        LengthPercentageAuto::Px(41.0)
    );
    dom.nodes[target as usize].pseudo_state = PseudoState::empty();
    assert_eq!(
        resolve_style(&dom, target, None, &sheets).width,
        LengthPercentageAuto::Px(40.0)
    );
}

impl TestDomBuilder {
    fn add_node(
        &mut self,
        tag: &str,
        id: Option<&str>,
        classes: &[&str],
        parent: Option<u32>,
    ) -> u32 {
        let idx = self.nodes.len() as u32;
        self.nodes.push(TestDomNode {
            tag: tag.to_owned(),
            id: id.map(str::to_owned),
            classes: classes.iter().map(|c| (*c).to_owned()).collect(),
            attributes: Vec::new(),
            inline_style: Vec::new(),
            pseudo_state: PseudoState::empty(),
            checked: false,
            disabled: false,
            open: false,
            popover_open: false,
            modal: false,
            parent,
            children: Vec::new(),
        });
        if let Some(p) = parent {
            self.nodes[p as usize].children.push(idx);
        }
        idx
    }

    fn set_pseudo(&mut self, idx: u32, ps: PseudoState) {
        self.nodes[idx as usize].pseudo_state = ps;
    }

    fn set_control(&mut self, idx: u32, checked: bool, disabled: bool) {
        self.nodes[idx as usize].checked = checked;
        self.nodes[idx as usize].disabled = disabled;
    }

    fn build(self) -> TestDom {
        TestDom { nodes: self.nodes }
    }
}

#[test]
fn canonical_text_matcher_supports_all_attribute_operations() {
    let dom = TestDom::single("button")
        .with_attribute("data-role", "primary action")
        .with_attribute("lang", "en-US")
        .with_attribute("data-code", "prefix-middle-suffix");

    for selector in [
        "[data-role]",
        "[data-role='primary action']",
        "[data-role~='action']",
        "[lang|='en']",
        "[data-code^='prefix']",
        "[data-code*='middle']",
        "[data-code$='suffix']",
    ] {
        assert_eq!(
            match_selector_text(&dom, 0, selector),
            Ok(Some(SelectorMatch {
                specificity: [0, 1, 0],
            })),
            "selector {selector}"
        );
    }

    assert_eq!(
        match_selector_text(&dom, 0, "[data-role~='missing']"),
        Ok(None)
    );
    assert!(match_selector_text(&dom, 0, "button:unsupported").is_err());
}

// -----------------------------------------------------------------------
// Selector matching tests
// -----------------------------------------------------------------------

#[test]
fn descendant_selector_matches_nested_element() {
    // DOM: html > body > div > span
    let mut b = TestDom::multi();
    let html = b.add_node("html", None, &[], None);
    let body = b.add_node("body", None, &[], Some(html));
    let div = b.add_node("div", None, &[], Some(body));
    let span = b.add_node("span", None, &[], Some(div));
    let dom = b.build();

    let css = "div span { color: red; }";
    let sheet = parse_stylesheet(css).unwrap();

    // span should match
    let span_style = resolve_style(&dom, span, None, std::slice::from_ref(&sheet));
    assert!(
        (span_style.color.r - 1.0).abs() < 0.01,
        "span should get color:red from descendant selector, got {:?}",
        span_style.color
    );

    // div should NOT match
    let div_style = resolve_style(&dom, div, None, &[sheet]);
    // div's color should be default (black from initial)
    assert!(
        div_style.color.r.abs() < 0.01,
        "div should NOT match 'div span', got {:?}",
        div_style.color
    );
}

#[test]
fn child_selector_only_matches_direct_child() {
    // DOM: html > body > div > span (direct child) > nested_span
    let mut b = TestDom::multi();
    let html = b.add_node("html", None, &[], None);
    let body = b.add_node("body", None, &[], Some(html));
    let div = b.add_node("div", None, &[], Some(body));
    let span_direct = b.add_node("span", None, &[], Some(div));
    let span_nested = b.add_node("span", None, &[], Some(span_direct));
    let dom = b.build();

    let css = "div > span { color: blue; }";
    let sheet = parse_stylesheet(css).unwrap();

    // Direct child span should match
    let direct_style = resolve_style(&dom, span_direct, None, std::slice::from_ref(&sheet));
    assert!(
        (direct_style.color.b - 1.0).abs() < 0.01,
        "direct child span should get color:blue, got {:?}",
        direct_style.color
    );

    // Nested span should NOT match (it's a grandchild of div)
    let nested_style = resolve_style(&dom, span_nested, None, &[sheet]);
    assert!(
        nested_style.color.b.abs() < 0.01,
        "nested span should NOT match 'div > span', got {:?}",
        nested_style.color
    );
}

#[test]
fn first_child_pseudo_class() {
    // DOM: div > span + span + span
    let mut b = TestDom::multi();
    let div = b.add_node("div", None, &[], None);
    let span1 = b.add_node("span", None, &[], Some(div));
    let span2 = b.add_node("span", None, &[], Some(div));
    let span3 = b.add_node("span", None, &[], Some(div));
    let dom = b.build();

    let css = "span:first-child { color: green; }";
    let sheet = parse_stylesheet(css).unwrap();

    let s1 = resolve_style(&dom, span1, None, std::slice::from_ref(&sheet));
    assert!(
        (s1.color.g - 0.502).abs() < 0.01,
        "first span should get color:green, got {:?}",
        s1.color
    );

    let s2 = resolve_style(&dom, span2, None, std::slice::from_ref(&sheet));
    assert!(
        s2.color.g.abs() < 0.01,
        "second span should NOT match :first-child, got {:?}",
        s2.color
    );

    let s3 = resolve_style(&dom, span3, None, &[sheet]);
    assert!(
        s3.color.g.abs() < 0.01,
        "third span should NOT match :first-child, got {:?}",
        s3.color
    );
}

#[test]
fn last_child_pseudo_class() {
    // DOM: div > span + span + span
    let mut b = TestDom::multi();
    let div = b.add_node("div", None, &[], None);
    let span1 = b.add_node("span", None, &[], Some(div));
    let span2 = b.add_node("span", None, &[], Some(div));
    let span3 = b.add_node("span", None, &[], Some(div));
    let dom = b.build();

    let css = "span:last-child { color: green; }";
    let sheet = parse_stylesheet(css).unwrap();

    let s1 = resolve_style(&dom, span1, None, std::slice::from_ref(&sheet));
    assert!(
        s1.color.g.abs() < 0.01,
        "first span should NOT match :last-child, got {:?}",
        s1.color
    );

    let s2 = resolve_style(&dom, span2, None, std::slice::from_ref(&sheet));
    assert!(
        s2.color.g.abs() < 0.01,
        "second span should NOT match :last-child, got {:?}",
        s2.color
    );

    let s3 = resolve_style(&dom, span3, None, &[sheet]);
    assert!(
        (s3.color.g - 0.502).abs() < 0.01,
        "last span should get color:green, got {:?}",
        s3.color
    );
}

#[test]
fn hover_pseudo_class() {
    let mut b = TestDom::multi();
    let btn = b.add_node("div", None, &["btn"], None);
    b.set_pseudo(btn, PseudoState::HOVER);
    let dom = b.build();

    let css = ".btn:hover { background-color: red; }";
    let sheet = parse_stylesheet(css).unwrap();

    let style = resolve_style(&dom, btn, None, &[sheet]);
    assert!(
        (style.background_color.r - 1.0).abs() < 0.01,
        "hovered .btn should get background-color:red, got {:?}",
        style.background_color
    );
}

#[test]
fn hover_pseudo_class_no_match_when_not_hovered() {
    let mut b = TestDom::multi();
    let btn = b.add_node("div", None, &["btn"], None);
    // No hover state set
    let dom = b.build();

    let css = ".btn:hover { background-color: red; }";
    let sheet = parse_stylesheet(css).unwrap();

    let style = resolve_style(&dom, btn, None, &[sheet]);
    assert!(
        style.background_color.r.abs() < 0.01,
        "non-hovered .btn should NOT get hover styles, got {:?}",
        style.background_color
    );
}

#[test]
fn checked_pseudo_class_matches_checked_control() {
    let css = ".toggle:checked { background-color: red; }";
    let sheet = parse_stylesheet(css).unwrap();

    let checked = TestDom::single("input")
        .with_attribute("type", "checkbox")
        .with_class("toggle")
        .with_checked(true);
    let style = resolve_style(&checked, 0, None, std::slice::from_ref(&sheet));
    assert!(
        (style.background_color.r - 1.0).abs() < 0.01,
        "checked .toggle should get background-color:red, got {:?}",
        style.background_color
    );

    let unchecked = TestDom::single("input")
        .with_attribute("type", "checkbox")
        .with_class("toggle");
    let style = resolve_style(&unchecked, 0, None, &[sheet]);
    assert!(
        style.background_color.r.abs() < 0.01,
        "unchecked .toggle must NOT match :checked, got {:?}",
        style.background_color
    );
}

#[test]
fn disabled_pseudo_class_matches_disabled_control() {
    let css = "input:disabled { opacity: 0.4; }";
    let sheet = parse_stylesheet(css).unwrap();

    let disabled = TestDom::single("input").with_disabled(true);
    let style = resolve_style(&disabled, 0, None, std::slice::from_ref(&sheet));
    assert!(
        (style.opacity - 0.4).abs() < 0.01,
        "disabled input should get opacity:0.4, got {}",
        style.opacity
    );

    let enabled = TestDom::single("input");
    let style = resolve_style(&enabled, 0, None, &[sheet]);
    assert!(
        (style.opacity - 1.0).abs() < 0.01,
        "enabled input must NOT match :disabled, got {}",
        style.opacity
    );
}

#[test]
fn option_disabled_depends_on_its_attribute_or_parent_optgroup() {
    let mut builder = TestDom::multi();
    let select = builder.add_node("select", None, &[], None);
    let option = builder.add_node("option", None, &[], Some(select));
    let own_disabled = builder.add_node("option", None, &[], Some(select));
    let group = builder.add_node("optgroup", None, &[], Some(select));
    let grouped = builder.add_node("option", None, &[], Some(group));
    for node in [select, own_disabled, group] {
        builder.set_control(node, false, true);
    }
    let dom = builder.build();
    let matches = |node, selector| match_selector_text(&dom, node, selector).unwrap().is_some();
    assert!(matches(select, ":disabled"));
    assert!(matches(option, ":enabled"));
    assert!(!matches(option, ":disabled"));
    assert!(matches(own_disabled, ":disabled"));
    assert!(matches(grouped, ":disabled"));
}

#[test]
fn checked_and_disabled_compose_with_combinators() {
    // DOM: form > input(checked, disabled)
    let mut b = TestDom::multi();
    let form = b.add_node("form", None, &[], None);
    let toggle = b.add_node("input", None, &["t"], Some(form));
    b.set_control(toggle, true, true);
    let dom = b.build();

    let css = "form > .t:checked:disabled { background-color: red; }";
    let sheet = parse_stylesheet(css).unwrap();
    let style = resolve_style(&dom, toggle, None, &[sheet]);
    assert!(
        (style.background_color.r - 1.0).abs() < 0.01,
        "a checked+disabled child should match the compound selector, got {:?}",
        style.background_color
    );
}

// -----------------------------------------------------------------------
// visibility: parsing, defaults, and inheritance
// -----------------------------------------------------------------------

#[test]
fn visibility_defaults_to_visible() {
    let dom = TestDom::single("div");
    let style = resolve_style(&dom, 0, None, &[]);
    assert_eq!(style.visibility, Visibility::Visible);
}

#[test]
fn visibility_hidden_applies() {
    let css = ".x { visibility: hidden; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_class("x");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(style.visibility, Visibility::Hidden);
}

#[test]
fn visibility_inherits_and_visible_child_reveals() {
    // A hidden parent passes `hidden` down; a child that sets
    // `visibility: visible` overrides the inherited value.
    let hidden_parent = {
        let dom = TestDom::single("div").with_inline_style("visibility: hidden;");
        resolve_style(&dom, 0, None, &[])
    };
    assert_eq!(hidden_parent.visibility, Visibility::Hidden);

    // Child with no rules inherits `hidden`.
    let inheriting_child = TestDom::single("span");
    let child_style = resolve_style(&inheriting_child, 0, Some(&hidden_parent), &[]);
    assert_eq!(
        child_style.visibility,
        Visibility::Hidden,
        "visibility should inherit from a hidden parent"
    );

    // Child that explicitly sets `visible` reveals itself.
    let revealing_child = TestDom::single("span").with_inline_style("visibility: visible;");
    let revealed = resolve_style(&revealing_child, 0, Some(&hidden_parent), &[]);
    assert_eq!(
        revealed.visibility,
        Visibility::Visible,
        "an explicit `visibility: visible` child must reveal itself"
    );
}

// -----------------------------------------------------------------------
// Shorthand expansion tests
// -----------------------------------------------------------------------

#[test]
fn margin_shorthand_one_value() {
    let css = ".x { margin: 10px; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_class("x");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(style.margin.top, LengthPercentageAuto::Px(10.0));
    assert_eq!(style.margin.right, LengthPercentageAuto::Px(10.0));
    assert_eq!(style.margin.bottom, LengthPercentageAuto::Px(10.0));
    assert_eq!(style.margin.left, LengthPercentageAuto::Px(10.0));
}

#[test]
fn margin_shorthand_two_values() {
    let css = ".x { margin: 10px 20px; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_class("x");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(style.margin.top, LengthPercentageAuto::Px(10.0));
    assert_eq!(style.margin.right, LengthPercentageAuto::Px(20.0));
    assert_eq!(style.margin.bottom, LengthPercentageAuto::Px(10.0));
    assert_eq!(style.margin.left, LengthPercentageAuto::Px(20.0));
}

#[test]
fn margin_shorthand_three_values() {
    let css = ".x { margin: 10px 20px 30px; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_class("x");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(style.margin.top, LengthPercentageAuto::Px(10.0));
    assert_eq!(style.margin.right, LengthPercentageAuto::Px(20.0));
    assert_eq!(style.margin.bottom, LengthPercentageAuto::Px(30.0));
    assert_eq!(style.margin.left, LengthPercentageAuto::Px(20.0));
}

#[test]
fn margin_shorthand_four_values() {
    let css = ".x { margin: 10px 20px 30px 40px; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_class("x");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(style.margin.top, LengthPercentageAuto::Px(10.0));
    assert_eq!(style.margin.right, LengthPercentageAuto::Px(20.0));
    assert_eq!(style.margin.bottom, LengthPercentageAuto::Px(30.0));
    assert_eq!(style.margin.left, LengthPercentageAuto::Px(40.0));
}

#[test]
fn padding_shorthand_one_value() {
    let css = ".x { padding: 5px; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_class("x");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(style.padding.top, LengthPercentage::Px(5.0));
    assert_eq!(style.padding.right, LengthPercentage::Px(5.0));
    assert_eq!(style.padding.bottom, LengthPercentage::Px(5.0));
    assert_eq!(style.padding.left, LengthPercentage::Px(5.0));
}

#[test]
fn padding_shorthand_two_values() {
    let css = ".x { padding: 10px 20px; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_class("x");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(style.padding.top, LengthPercentage::Px(10.0));
    assert_eq!(style.padding.right, LengthPercentage::Px(20.0));
    assert_eq!(style.padding.bottom, LengthPercentage::Px(10.0));
    assert_eq!(style.padding.left, LengthPercentage::Px(20.0));
}

#[test]
fn padding_shorthand_three_values() {
    let css = ".x { padding: 10px 20px 30px; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_class("x");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(style.padding.top, LengthPercentage::Px(10.0));
    assert_eq!(style.padding.right, LengthPercentage::Px(20.0));
    assert_eq!(style.padding.bottom, LengthPercentage::Px(30.0));
    assert_eq!(style.padding.left, LengthPercentage::Px(20.0));
}

#[test]
fn padding_shorthand_four_values() {
    let css = ".x { padding: 10px 20px 30px 40px; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_class("x");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(style.padding.top, LengthPercentage::Px(10.0));
    assert_eq!(style.padding.right, LengthPercentage::Px(20.0));
    assert_eq!(style.padding.bottom, LengthPercentage::Px(30.0));
    assert_eq!(style.padding.left, LengthPercentage::Px(40.0));
}

#[test]
fn absolute_position_and_insets_resolve() {
    let css = ".x { position: absolute; left: 10px; top: 20%; right: auto; bottom: 0; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_class("x");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(style.position, Position::Absolute);
    assert_eq!(style.inset.left, LengthPercentageAuto::Px(10.0));
    assert_eq!(style.inset.top, LengthPercentageAuto::Percent(20.0));
    assert_eq!(style.inset.right, LengthPercentageAuto::Auto);
    assert_eq!(style.inset.bottom, LengthPercentageAuto::Px(0.0));
}

// -----------------------------------------------------------------------
// Invalid CSS fallback tests (additional cases)
// -----------------------------------------------------------------------

#[test]
fn invalid_property_does_not_block_valid_ones() {
    let css = "div { width: banana; color: red; }";
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div");
    let style = resolve_style(&dom, 0, None, &[sheet]);
    // width should fall back to initial (Auto)
    assert_eq!(
        style.width,
        LengthPercentageAuto::Auto,
        "Invalid width value should fall back to Auto"
    );
    // color: red should still apply
    assert!(
        (style.color.r - 1.0).abs() < 0.01,
        "Valid color: red should still apply despite invalid width, got {:?}",
        style.color
    );
}

#[test]
fn resolve_idempotent() {
    let css = r#"
            .box {
                display: flex;
                width: 200px;
                color: #336699;
                font-size: 14px;
                opacity: 0.8;
            }
        "#;
    let sheet = parse_stylesheet(css).unwrap();
    let dom = TestDom::single("div").with_class("box");

    let style1 = resolve_style(&dom, 0, None, std::slice::from_ref(&sheet));
    let style2 = resolve_style(&dom, 0, None, std::slice::from_ref(&sheet));

    assert_eq!(
        style1, style2,
        "Resolving twice should produce identical results"
    );
}

#[test]
fn css_wide_keywords_and_all_shorthand_cascade_properly() {
    let mut b = TestDom::multi();
    let parent = b.add_node("div", None, &["parent"], None);
    let child = b.add_node("div", None, &["child"], Some(parent));
    let dom = b.build();

    let sheet = parse_stylesheet(
        r#"
        .parent {
            color: red;
            margin-left: 14px;
            font-size: 24px;
            direction: rtl;
            --accent: 8px;
        }
        .child {
            color: initial;
            margin-left: inherit;
            padding: 6px;
            padding-top: unset;
            font-size: initial;
            width: 2em;
            --accent: initial;
            height: var(--accent, 11px);
        }
        "#,
    )
    .unwrap();

    let parent_style = resolve_style(&dom, parent, None, std::slice::from_ref(&sheet));
    let child_style = resolve_style(&dom, child, Some(&parent_style), std::slice::from_ref(&sheet));

    assert_eq!(
        child_style.color,
        acacia_core::Color::BLACK,
        "`color: initial` resets inherited color"
    );
    assert_eq!(
        child_style.margin.left,
        LengthPercentageAuto::Px(14.0),
        "`margin-left: inherit` inherits non-inherited property"
    );
    assert_eq!(
        child_style.padding.top,
        LengthPercentage::Px(0.0),
        "`padding-top: unset` resets non-inherited property"
    );
    assert_eq!(
        child_style.padding.right,
        LengthPercentage::Px(6.0),
        "sibling padding side remains intact"
    );
    assert_eq!(child_style.font_size, 16.0, "`font-size: initial` resets to 16px");
    assert_eq!(
        child_style.width,
        LengthPercentageAuto::Px(32.0),
        "`2em` reads the reset font-size"
    );
    assert_eq!(
        child_style.height,
        LengthPercentageAuto::Px(11.0),
        "`--accent: initial` resets to guaranteed-invalid so var() uses fallback"
    );

    // `all: unset` resets non-inherited, inherits inherited, excludes `direction` and `--*`.
    let sheet_all = parse_stylesheet(
        r#"
        .parent {
            color: blue;
            direction: rtl;
            --keep: 12px;
        }
        .child {
            color: green;
            direction: ltr;
            background-color: yellow;
            all: unset;
            width: var(--keep);
        }
        "#,
    )
    .unwrap();
    let p_all = resolve_style(&dom, parent, None, std::slice::from_ref(&sheet_all));
    let c_all = resolve_style(&dom, child, Some(&p_all), &[sheet_all]);
    assert_eq!(c_all.color, acacia_core::Color::BLUE, "`all: unset` inherits `color`");
    assert_eq!(
        c_all.background_color,
        acacia_core::Color::CLEAR,
        "`all: unset` resets `background-color`"
    );
    assert_eq!(c_all.direction, Direction::Ltr, "`all` excludes `direction`");
    assert_eq!(c_all.width, LengthPercentageAuto::Px(12.0), "`all` leaves `--*` alone");

    // `body { margin: 0; } body.reverted { margin: revert; }` reverts back to UA 8px.
    let body_dom = TestDom::single("body").with_class("reverted");
    let body_sheet = parse_stylesheet("body { margin: 0; } body.reverted { margin: revert; }").unwrap();
    let body_style = resolve_style(&body_dom, 0, None, &[body_sheet]);
    assert_eq!(body_style.margin.top, LengthPercentageAuto::Px(8.0));
}

#[test]
fn tags_attributes_and_keywords_match_ascii_case_insensitively() {
    let mut dom = TestDom::single("BUTTON").with_attribute("data-role", "primary");
    dom.nodes[0].pseudo_state = PseudoState::HOVER;
    let sheet = parse_stylesheet(
        r#"
        button[DATA-ROLE="primary"]:HOVER {
            DISPLAY: FLEX;
            OVERFLOW: HIDDEN;
            FONT-WEIGHT: BOLD;
            TEXT-ALIGN: CENTER;
        }
        "#,
    )
    .unwrap();
    let style = resolve_style(&dom, 0, None, &[sheet]);
    assert_eq!(style.display, Display::Flex);
    assert_eq!(style.overflow_x, Overflow::Hidden);
    assert_eq!(style.overflow_y, Overflow::Hidden);
    assert_eq!(style.font_weight, 700);
    assert_eq!(style.text_align, TextAlign::Center);
}

#[test]
fn aim1_new_properties_and_enums_cascade_and_inherit() {
    let parent_dom = TestDom::single("div").with_inline_style(
        "display: inline-block; position: sticky; float: left; clear: both; \
         vertical-align: -2px; box-decoration-break: clone; isolation: isolate; \
         accent-color: #ff0000; text-indent: 10%; text-underline-offset: 4px; \
         text-decoration-skip-ink: none; list-style-type: decimal; list-style-position: inside; \
         scrollbar-width: thin; scrollbar-color: #112233 #445566; scrollbar-gutter: stable both-edges; \
         scroll-behavior: smooth; scroll-snap-type: y mandatory; scroll-snap-align: center start; \
         overflow-anchor: none;",
    );
    let parent_style = resolve_style(&parent_dom, 0, None, &[]);
    assert_eq!(parent_style.display, Display::Block);
    assert_eq!(parent_style.position, Position::Sticky);
    assert_eq!(parent_style.float, Float::Left);
    assert_eq!(parent_style.clear, Clear::Both);
    assert_eq!(
        parent_style.vertical_align,
        VerticalAlign::Length(LengthPercentage::Px(-2.0))
    );
    assert_eq!(parent_style.box_decoration_break, BoxDecorationBreak::Clone);
    assert_eq!(parent_style.isolation, Isolation::Isolate);
    assert!(matches!(parent_style.accent_color, AutoColor::Color(_)));
    assert_eq!(parent_style.text_indent, LengthPercentage::Percent(10.0));
    assert_eq!(parent_style.text_underline_offset, LengthPercentageAuto::Px(4.0));
    assert_eq!(parent_style.text_decoration_skip_ink, TextDecorationSkipInk::None);
    assert_eq!(parent_style.list_style_type, ListStyleType::Decimal);
    assert_eq!(parent_style.list_style_position, ListStylePosition::Inside);
    assert_eq!(parent_style.scrollbar_width, ScrollbarWidth::Thin);
    assert!(matches!(parent_style.scrollbar_color, ScrollbarColors::Custom { .. }));
    assert_eq!(parent_style.scrollbar_gutter, ScrollbarGutter::StableBothEdges);
    assert_eq!(parent_style.scroll_behavior, ScrollBehavior::Smooth);
    assert_eq!(
        parent_style.scroll_snap_type,
        ScrollSnapType::Typed {
            axis: ScrollSnapAxis::Y,
            strictness: ScrollSnapStrictness::Mandatory,
        }
    );
    assert_eq!(
        parent_style.scroll_snap_align,
        ScrollSnapAlign {
            block: ScrollSnapAlignValue::Center,
            inline: ScrollSnapAlignValue::Start,
        }
    );
    assert_eq!(parent_style.overflow_anchor, OverflowAnchor::None);

    let child_dom = TestDom::single("span");
    let child_style = resolve_style(&child_dom, 0, Some(&parent_style), &[]);
    // Inherited properties flow down; non-inherited stay initial.
    assert_eq!(child_style.accent_color, parent_style.accent_color);
    assert_eq!(child_style.text_indent, parent_style.text_indent);
    assert_eq!(child_style.text_decoration_skip_ink, TextDecorationSkipInk::None);
    assert_eq!(child_style.list_style_type, ListStyleType::Decimal);
    assert_eq!(child_style.list_style_position, ListStylePosition::Inside);
    assert_eq!(child_style.scrollbar_width, ScrollbarWidth::Auto);
    assert_eq!(child_style.scrollbar_color, parent_style.scrollbar_color);
    assert_eq!(child_style.text_underline_offset, LengthPercentageAuto::Px(4.0));
    assert_eq!(child_style.scrollbar_gutter, ScrollbarGutter::Auto);
    assert_eq!(child_style.float, Float::None);

    let ui_parent_dom = TestDom::single("div").with_inline_style("image-rendering: pixelated; user-select: none;");
    let ui_parent = resolve_style(&ui_parent_dom, 0, None, &[]);
    let ui_child = resolve_style(&child_dom, 0, Some(&ui_parent), &[]);
    assert_eq!(ui_child.image_rendering, acacia_ui_api::UiImageSampler::Pixelated);
    assert_eq!(ui_child.user_select, UserSelect::Auto);
}

#[test]
fn is_where_has_nth_child_of_and_new_pseudo_elements_match_and_score_specificity() {
    let mut builder = TestDom::multi();
    let root = builder.add_node("div", None, &["wrapper"], None);
    let first = builder.add_node("li", None, &["item", "hot"], Some(root));
    let _mid = builder.add_node("li", None, &["divider"], Some(root));
    let second = builder.add_node("li", Some("second"), &["item"], Some(root));
    let badge = builder.add_node("span", None, &["badge"], Some(second));
    let third = builder.add_node("li", None, &["item", "hot"], Some(root));
    let _after = builder.add_node("p", None, &["tail"], Some(root));
    let mut dom = builder.build();
    dom.nodes[badge as usize].pseudo_state = PseudoState::HOVER;

    let sheet = parse_stylesheet(
        r#"
        :is(#second, .missing, :unknown) { width: 100px; }
        .item { width: 50px; }
        :where(#second, .item) { width: 200px; color: red; }
        li:has(> .badge:hover) { height: 77px; }
        li:has(+ .tail) { min-width: 33px; }
        li:has(~ .tail) { max-width: 99px; }
        li:nth-child(2 of .item) { opacity: 0.4; }
        li:nth-last-child(1 of .hot) { z-index: 9; }
        div:has(.badge) { padding-top: 12px; }
        "#,
    )
    .unwrap();

    // `:is(#second, ...)` has ID specificity (1,0,0), beating `:where(#second, .item)` (0,0,0) and `.item` (0,1,0).
    let s2 = resolve_style(&dom, second, None, std::slice::from_ref(&sheet));
    assert_eq!(s2.width, LengthPercentageAuto::Px(100.0));
    assert_eq!(s2.color, acacia_core::Color::RED);
    assert_eq!(s2.height, LengthPercentageAuto::Px(77.0), ":has(> .badge:hover) matched");
    assert_eq!(s2.max_width, LengthPercentageAuto::Px(99.0), ":has(~ .tail) matched");
    assert_eq!(s2.opacity, 0.4, "second `.item` matched `:nth-child(2 of .item)`");

    // `first` is matched by `:where(#second, .item)` with specificity 0, beaten by `.item`.
    let s1 = resolve_style(&dom, first, None, std::slice::from_ref(&sheet));
    assert_eq!(s1.width, LengthPercentageAuto::Px(50.0));
    assert_eq!(s1.z_index, crate::property::ZIndex::Auto);

    // `third` is the last `.hot` sibling and immediately precedes `.tail`.
    let s3 = resolve_style(&dom, third, None, std::slice::from_ref(&sheet));
    assert_eq!(s3.min_width, LengthPercentageAuto::Px(33.0), ":has(+ .tail) matched");
    assert_eq!(
        s3.z_index,
        crate::property::ZIndex::Integer(9),
        ":nth-last-child(1 of .hot) matched"
    );

    // `root` matches `div:has(.badge)` via descendant combinator; `badge` itself does not.
    let sr = resolve_style(&dom, root, None, std::slice::from_ref(&sheet));
    assert_eq!(sr.padding.top, crate::property::LengthPercentage::Px(12.0));

    // `placeholder-color` property is retired; `::placeholder` and `::backdrop` parse and resolve cleanly.
    assert!(longhand_id("placeholder-color").is_none());
    let (_, diags) = parse_stylesheet_with_diagnostics(".x { placeholder-color: #9a9a9a; }");
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].reason, crate::parser::CssDropReason::UnknownProperty);

    let pseudo_sheet = parse_stylesheet(
        r#"
        input::placeholder { color: #00ff00; opacity: 0.75; }
        dialog::backdrop { background-color: rgb(0 0 0 / 0.5); }
        "#,
    )
    .unwrap();
    let input_dom = TestDom::single("input");
    let ph = StyleResolver::resolve_pseudo_element(
        &input_dom,
        0,
        PseudoElement::Placeholder,
        PseudoState::empty(),
        &ComputedStyle::default(),
        std::slice::from_ref(&pseudo_sheet),
        StyleContext::on(MediaEnvironment::default()),
    )
    .expect("::placeholder must resolve");
    assert!((ph.color.g - 1.0).abs() < 1e-5 && (ph.opacity - 0.75).abs() < 1e-5);

    let dialog_dom = TestDom::single("dialog");
    let bd = StyleResolver::resolve_pseudo_element(
        &dialog_dom,
        0,
        PseudoElement::Backdrop,
        PseudoState::empty(),
        &ComputedStyle::default(),
        &[pseudo_sheet],
        StyleContext::on(MediaEnvironment::default()),
    )
    .expect("::backdrop must resolve");
    assert!((bd.background_color.a - 0.5).abs() < 1e-4);
}

#[test]
fn display_initial_is_inline_and_ua_sets_browser_defaults() {
    let mut builder = TestDom::multi();
    let html = builder.add_node("html", None, &[], None);
    let body = builder.add_node("body", None, &[], Some(html));
    let span = builder.add_node("span", None, &[], Some(body));
    let label = builder.add_node("label", None, &[], Some(body));
    let heading = builder.add_node("h1", None, &[], Some(body));
    let para = builder.add_node("p", None, &[], Some(body));
    let list = builder.add_node("ul", None, &[], Some(body));
    let item = builder.add_node("li", None, &[], Some(list));
    let strong = builder.add_node("strong", None, &[], Some(para));
    let em = builder.add_node("em", None, &[], Some(para));
    let pre = builder.add_node("pre", None, &[], Some(body));
    let dom = builder.build();

    let html_style = resolve_style(&dom, html, None, &[]);
    let body_style = resolve_style(&dom, body, Some(&html_style), &[]);
    assert_eq!(html_style.display, Display::Block);
    assert_eq!(body_style.display, Display::Block);
    assert_eq!(body_style.margin, Sides::all(LengthPercentageAuto::Px(8.0)));
    assert_eq!(resolve_style(&dom, span, Some(&body_style), &[]).display, Display::Inline);
    assert_eq!(resolve_style(&dom, label, Some(&body_style), &[]).display, Display::Inline);
    assert_eq!(ComputedStyle::default().display, Display::Inline);

    let h1_style = resolve_style(&dom, heading, Some(&body_style), &[]);
    assert_eq!(h1_style.display, Display::Block);
    assert!((h1_style.font_size - 32.0).abs() < 0.01);
    assert_eq!(h1_style.font_weight, 700);

    let p_style = resolve_style(&dom, para, Some(&body_style), &[]);
    assert_eq!(p_style.display, Display::Block);
    assert_eq!(p_style.margin.top, LengthPercentageAuto::Px(16.0));
    assert_eq!(resolve_style(&dom, item, Some(&body_style), &[]).display, Display::ListItem);
    assert_eq!(resolve_style(&dom, strong, Some(&p_style), &[]).font_weight, 700);
    assert_eq!(resolve_style(&dom, em, Some(&p_style), &[]).font_style, FontStyle::Italic);
    assert_eq!(
        resolve_style(&dom, pre, Some(&body_style), &[]).white_space,
        WhiteSpace::Pre
    );

    let mut link_builder = TestDom::multi();
    let link_body = link_builder.add_node("body", None, &[], None);
    let link_node = link_builder.add_node("a", None, &[], Some(link_body));
    let mut link_dom = link_builder.build();
    link_dom.nodes[link_node as usize]
        .attributes
        .push(("href".into(), "https://example.com".into()));
    let link_body_style = resolve_style(&link_dom, link_body, None, &[]);
    let link_style = resolve_style(&link_dom, link_node, Some(&link_body_style), &[]);
    assert_eq!(link_style.display, Display::Inline);
    assert_eq!(link_style.cursor, Cursor::Pointer);
    assert!(link_style.text_decoration_line.underline);
    assert!((link_style.color.b - 238.0 / 255.0).abs() < 0.01);
}

#[test]
fn appearance_none_strips_replaceable_ua_control_defaults() {
    let mut builder = TestDom::multi();
    let body = builder.add_node("body", None, &[], None);
    let default_btn = builder.add_node("button", None, &[], Some(body));
    let flat_btn = builder.add_node("button", None, &["flat"], Some(body));
    let default_input = builder.add_node("input", None, &[], Some(body));
    let flat_input = builder.add_node("input", None, &["flat"], Some(body));
    let dom = builder.build();

    let sheet = parse_stylesheet(
        r#"
        body { color: #eeeeee; }
        .flat { appearance: none; }
        "#,
    )
    .unwrap();
    let sheets = [sheet];
    let body_style = resolve_style(&dom, body, None, &sheets);

    let btn = resolve_style(&dom, default_btn, Some(&body_style), &sheets);
    assert_eq!(btn.display, Display::InlineBlock);
    assert_eq!(btn.border_width, Sides::all(LengthPercentage::Px(1.0)));
    assert!(btn.background_color.a > 0.0);
    assert_eq!(btn.color, acacia_core::Color::BLACK);

    let stripped_btn = resolve_style(&dom, flat_btn, Some(&body_style), &sheets);
    assert_eq!(stripped_btn.display, Display::InlineBlock);
    assert_eq!(stripped_btn.border_width, Sides::all(LengthPercentage::Px(0.0)));
    assert_eq!(stripped_btn.padding, Sides::all(LengthPercentage::Px(0.0)));
    assert_eq!(stripped_btn.background_color.a, 0.0);
    assert_eq!(stripped_btn.color, body_style.color);

    let inp = resolve_style(&dom, default_input, Some(&body_style), &sheets);
    assert_eq!(inp.border_width, Sides::all(LengthPercentage::Px(1.0)));
    assert_eq!(inp.color, acacia_core::Color::BLACK);

    let stripped_inp = resolve_style(&dom, flat_input, Some(&body_style), &sheets);
    assert_eq!(stripped_inp.display, Display::InlineBlock);
    assert_eq!(stripped_inp.border_width, Sides::all(LengthPercentage::Px(0.0)));
    assert_eq!(stripped_inp.background_color.a, 0.0);
    assert_eq!(stripped_inp.color, body_style.color);
}

#[test]
fn dir_attribute_maps_to_direction_and_plaintext() {
    let ltr = TestDom::single("div").with_attribute("dir", "ltr");
    let ltr_style = resolve_style(&ltr, 0, None, &[]);
    assert_eq!(ltr_style.direction, Direction::Ltr);
    assert_eq!(ltr_style.unicode_bidi, UnicodeBidi::Normal);

    let rtl = TestDom::single("div").with_attribute("dir", "RTL");
    let rtl_style = resolve_style(&rtl, 0, None, &[]);
    assert_eq!(rtl_style.direction, Direction::Rtl);
    assert_eq!(rtl_style.unicode_bidi, UnicodeBidi::Normal);

    let auto = TestDom::single("div").with_attribute("dir", "auto");
    let auto_style = resolve_style(&auto, 0, None, &[]);
    assert_eq!(auto_style.direction, Direction::Ltr);
    assert_eq!(auto_style.unicode_bidi, UnicodeBidi::Plaintext);

    let sheet = parse_stylesheet("div { direction: ltr; }").unwrap();
    let overridden = resolve_style(&rtl, 0, None, &[sheet]);
    assert_eq!(overridden.direction, Direction::Ltr);
}
