/// Selectors 4 counts the child-indexed pseudo-classes among an element's
/// inclusive siblings, so an element without a parent is its own only child.
#[test]
fn selectors_4_child_indexed_pseudo_classes_match_a_parentless_element() {
    let dom = TestDom::single("html");
    for selector in [
        ":root:first-child",
        ":last-child",
        ":only-child",
        ":nth-child(1)",
        ":nth-last-of-type(1)",
        ":only-of-type",
    ] {
        assert!(match_selector_text(&dom, 0, selector).unwrap().is_some(), "{selector}");
    }
    assert!(match_selector_text(&dom, 0, ":nth-child(2)").unwrap().is_none());
}

#[test]
fn specificity_counts_above_1023_win_and_compare_lexicographically() {
    let dom = TestDom::single("div").with_class("item");
    let more_classes = ".item".repeat(1025);
    let fewer_classes = ".item".repeat(1024);
    let css = format!(":is({more_classes}) {{ width: 25px; }} div{fewer_classes} {{ width: 24px; }}");
    let sheet = parse_stylesheet(&css).unwrap();
    assert_eq!(sheet.rules[0].selectors[0].specificity(), [0, 1025, 0]);
    assert_eq!(
        resolve_style(&dom, 0, None, &[sheet]).width,
        LengthPercentageAuto::Px(25.0)
    );
}

#[test]
fn enabled_and_inherited_disabled_follow_html_fieldset_and_optgroup_rules() {
    let mut b = TestDom::multi();
    let fieldset = b.add_node("fieldset", None, &[], None);
    b.nodes[fieldset as usize].disabled = true;
    let first_legend = b.add_node("legend", None, &[], Some(fieldset));
    let legend_btn = b.add_node("button", None, &["in-legend"], Some(first_legend));
    let second_legend = b.add_node("legend", None, &[], Some(fieldset));
    let second_legend_btn = b.add_node("button", None, &["second-legend"], Some(second_legend));
    let body_div = b.add_node("div", None, &["plain"], Some(fieldset));
    let body_btn = b.add_node("button", None, &["in-body"], Some(body_div));
    let free_btn = b.add_node("button", None, &["free"], None);
    let select = b.add_node("select", None, &[], None);
    let optgroup = b.add_node("optgroup", None, &[], Some(select));
    b.nodes[optgroup as usize].disabled = true;
    let opt = b.add_node("option", None, &["opt"], Some(optgroup));
    let dom = b.build();

    let css = r#"
        :enabled { opacity: 0.9; }
        :disabled { opacity: 0.3; }
    "#;
    let sheet = parse_stylesheet(css).unwrap();

    assert!((resolve_style(&dom, legend_btn, None, std::slice::from_ref(&sheet)).opacity - 0.9).abs() < 0.01);
    assert!((resolve_style(&dom, free_btn, None, std::slice::from_ref(&sheet)).opacity - 0.9).abs() < 0.01);
    assert!((resolve_style(&dom, second_legend_btn, None, std::slice::from_ref(&sheet)).opacity - 0.3).abs() < 0.01);
    assert!((resolve_style(&dom, body_btn, None, std::slice::from_ref(&sheet)).opacity - 0.3).abs() < 0.01);
    assert!((resolve_style(&dom, opt, None, std::slice::from_ref(&sheet)).opacity - 0.3).abs() < 0.01);
    assert!((resolve_style(&dom, body_div, None, std::slice::from_ref(&sheet)).opacity - 1.0).abs() < 0.01);
}

#[test]
fn read_only_read_write_in_range_out_of_range_and_default_selectors_match() {
    let sheet = parse_stylesheet(
        r#"
        :read-write { opacity: 0.8; }
        :read-only { opacity: 0.2; }
        :in-range { border-top-width: 4px; }
        :out-of-range { border-top-width: 6px; }
        :default { z-index: 7; }
    "#,
    )
    .unwrap();

    let editable = TestDom::single("input").with_attribute("type", "text");
    assert!((resolve_style(&editable, 0, None, std::slice::from_ref(&sheet)).opacity - 0.8).abs() < 0.01);
    assert_eq!(
        resolve_style(&editable, 0, None, std::slice::from_ref(&sheet))
            .border_width
            .top,
        LengthPercentage::Px(2.0)
    );

    let readonly_field = TestDom::single("input")
        .with_attribute("type", "text")
        .with_attribute("readonly", "");
    assert!((resolve_style(&readonly_field, 0, None, std::slice::from_ref(&sheet)).opacity - 0.2).abs() < 0.01);

    let plain_div = TestDom::single("div");
    assert!((resolve_style(&plain_div, 0, None, std::slice::from_ref(&sheet)).opacity - 0.2).abs() < 0.01);

    let in_bounds = TestDom::single("input")
        .with_attribute("type", "number")
        .with_attribute("min", "0")
        .with_attribute("max", "10")
        .with_attribute("value", "5");
    assert_eq!(
        resolve_style(&in_bounds, 0, None, std::slice::from_ref(&sheet))
            .border_width
            .top,
        LengthPercentage::Px(4.0)
    );

    let out_of_bounds = TestDom::single("input")
        .with_attribute("type", "number")
        .with_attribute("min", "0")
        .with_attribute("max", "10")
        .with_attribute("value", "25");
    assert_eq!(
        resolve_style(&out_of_bounds, 0, None, std::slice::from_ref(&sheet))
            .border_width
            .top,
        LengthPercentage::Px(6.0)
    );

    let default_box = TestDom::single("input")
        .with_attribute("type", "checkbox")
        .with_attribute("checked", "");
    assert_eq!(
        resolve_style(&default_box, 0, None, std::slice::from_ref(&sheet)).z_index,
        property::ZIndex::Integer(7)
    );

    let default_option = TestDom::single("option").with_attribute("selected", "selected");
    assert_eq!(
        resolve_style(&default_option, 0, None, std::slice::from_ref(&sheet)).z_index,
        property::ZIndex::Integer(7)
    );
}

#[test]
fn open_popover_open_and_modal_match_their_elements() {
    let css = r#"
        :open { opacity: 0.8; }
        :popover-open { z-index: 4; }
        :modal { z-index: 9; }
    "#;
    let sheet = parse_stylesheet(css).expect("stylesheet should parse");

    let details_open = TestDom::single("details").with_attribute("open", "");
    assert_eq!(resolve_style(&details_open, 0, None, std::slice::from_ref(&sheet)).opacity, 0.8);
    let details_closed = TestDom::single("details");
    assert_eq!(resolve_style(&details_closed, 0, None, std::slice::from_ref(&sheet)).opacity, 1.0);
    let details_false = TestDom::single("details").with_attribute("open", "false");
    assert_eq!(
        resolve_style(&details_false, 0, None, std::slice::from_ref(&sheet)).opacity,
        0.8,
        "the attribute's presence opens it, whatever it says"
    );

    let modal_dialog = TestDom::single("dialog")
        .with_attribute("open", "true")
        .with_modal(true);
    let modal_style = resolve_style(&modal_dialog, 0, None, std::slice::from_ref(&sheet));
    assert_eq!(modal_style.opacity, 0.8);
    assert_eq!(modal_style.z_index, property::ZIndex::Integer(9));

    let pop_open = TestDom::single("div")
        .with_attribute("popover", "auto")
        .with_popover_open(true);
    let pop_style = resolve_style(&pop_open, 0, None, std::slice::from_ref(&sheet));
    assert_eq!(pop_style.opacity, 1.0);
    assert_eq!(pop_style.z_index, property::ZIndex::Integer(4));

    let select_open = TestDom::single("select").with_open(true);
    assert_eq!(resolve_style(&select_open, 0, None, std::slice::from_ref(&sheet)).opacity, 0.8);
}

#[test]
fn marker_and_details_content_resolve_as_parts_of_their_owner() {
    let sheet = parse_stylesheet(
        r#"
        summary::marker { color: #ff0000; }
        details::details-content { background-color: #00ff00; }
        "#,
    )
    .expect("stylesheet should parse");
    let resolve = |dom: &TestDom, slot: PseudoElement| {
        StyleResolver::resolve_pseudo_element(
            dom,
            0,
            slot,
            PseudoState::empty(),
            &ComputedStyle::default(),
            std::slice::from_ref(&sheet),
            StyleContext::on(MediaEnvironment::default()),
        )
    };

    let summary = TestDom::single("summary");
    let marker = resolve(&summary, PseudoElement::Marker).expect("::marker must resolve");
    assert!((marker.color.r - 1.0).abs() < 1e-5);
    assert!(resolve(&summary, PseudoElement::DetailsContent).is_none());

    let details = TestDom::single("details");
    let body = resolve(&details, PseudoElement::DetailsContent).expect("::details-content must resolve");
    assert!((body.background_color.g - 1.0).abs() < 1e-5);
    assert!(resolve(&details, PseudoElement::Marker).is_none());

    assert_eq!(PseudoElement::Marker.css_name(), "::marker");
    assert_eq!(PseudoElement::DetailsContent.css_name(), "::details-content");
}

#[test]
fn appearance_is_none_initially_and_auto_on_the_controls_the_ua_sheet_names() {
    for tag in [
        "input",
        "button",
        "select",
        "textarea",
        "progress",
        "meter",
        "acacia-split-view",
    ] {
        let style = resolve_style(&TestDom::single(tag), 0, None, &[]);
        assert_eq!(style.appearance, crate::Appearance::Auto, "<{tag}>");
    }
    for tag in ["div", "summary", "details", "option", "th", "acacia-tab"] {
        let style = resolve_style(&TestDom::single(tag), 0, None, &[]);
        assert_eq!(style.appearance, crate::Appearance::None, "<{tag}>");
    }
    assert_eq!(ComputedStyle::default().appearance, crate::Appearance::None);

    // An author's `auto` on any element and `none` on a control both win.
    let sheet = parse_stylesheet("div { appearance: auto; } button { appearance: none; }").unwrap();
    let sheets = std::slice::from_ref(&sheet);
    let div = resolve_style(&TestDom::single("div"), 0, None, sheets);
    assert_eq!(div.appearance, crate::Appearance::Auto);
    let button = resolve_style(&TestDom::single("button"), 0, None, sheets);
    assert_eq!(button.appearance, crate::Appearance::None);
    assert_eq!(button.border_width, Sides::all(LengthPercentage::Px(0.0)));
}

#[test]
fn picker_rules_style_the_picker_its_select_matches() {
    let sheet = parse_stylesheet(
        r#"
        menu { z-index: 1; }
        select.fancy::picker(select) { z-index: 5; }
        select::picker(select):is(:hover, :focus) { opacity: 0.5; }
        select:open::picker(select) { min-width: 45px; }
        select::picker(select):not(:popover-open) { max-width: 160px; }
        select::picker(select):popover-open { max-width: 240px; }
        select::picker(select):first-child { z-index: 9; }
        "#,
    )
    .expect("stylesheet should parse");
    let sheets = std::slice::from_ref(&sheet);
    let mut builder = TestDom::multi();
    let fancy = builder.add_node("select", None, &["fancy"], None);
    let picker = builder.add_node("menu", None, &[], Some(fancy));
    let plain = builder.add_node("select", None, &[], None);
    let plain_picker = builder.add_node("menu", None, &[], Some(plain));
    let loose = builder.add_node("menu", None, &["fancy"], None);
    builder.set_pseudo(plain_picker, PseudoState::HOVER);
    builder.nodes[plain as usize].open = true;
    builder.nodes[plain_picker as usize].popover_open = true;
    builder.nodes[plain_picker as usize]
        .attributes
        .push(("popover".into(), "auto".into()));
    let dom = builder.build();

    let styled = resolve_style(&dom, picker, None, sheets);
    assert_eq!(
        styled.z_index,
        property::ZIndex::Integer(5),
        "a tree-structural pseudo-class never matches an element-backed pseudo-element"
    );
    assert_eq!(styled.opacity, 1.0);
    assert_eq!(styled.max_width, LengthPercentageAuto::Px(160.0));
    let hovered = resolve_style(&dom, plain_picker, None, sheets);
    assert_eq!(hovered.z_index, property::ZIndex::Integer(1));
    assert_eq!(hovered.opacity, 0.5, "the picker's own state follows the pseudo-element");
    assert_eq!(hovered.min_width, LengthPercentageAuto::Px(45.0));
    assert_eq!(hovered.max_width, LengthPercentageAuto::Px(240.0));
    assert_eq!(resolve_style(&dom, loose, None, sheets).z_index, property::ZIndex::Integer(1));
    assert_eq!(resolve_style(&dom, fancy, None, sheets).z_index, property::ZIndex::Auto);

    assert!(parse_stylesheet("select::picker(option) { z-index: 2; }").unwrap().rules.is_empty());
    assert_eq!(PseudoElement::Picker.css_name(), "::picker(select)");
}

/// Selectors 4 §3.6.3 and CSS Pseudo-Elements 4 §5.
#[test]
fn pseudo_classes_follow_pseudo_elements_as_selectors_4_allows() {
    let parses = |selector: &str| crate::parse_selector_list(selector).is_ok();
    // User action pseudo-classes, and logical combinations of them, follow
    // any pseudo-element.
    for selector in [
        "div:hover::before",
        "div::before:hover",
        "p::selection:focus",
        "input::placeholder:is(:hover, :active)",
        "div::after:not(:focus-within)",
        "dialog::backdrop:where(:hover)",
    ] {
        assert!(parses(selector), "{selector}");
    }
    // No other pseudo-class, simple selector or pseudo-element does.
    for selector in [
        "div::before:checked",
        "dialog::backdrop:open",
        "div::before:not(:checked)",
        "div::before.a",
        "div::before[title]",
        "div::before::after",
    ] {
        assert!(!parses(selector), "{selector}");
    }
    // Every pseudo-class follows an element-backed pseudo-element, and
    // nothing else does.
    for selector in [
        "select:open::picker(select)",
        "select::picker(select):open",
        "select::picker(select):popover-open",
        "select::picker(select):state(busy)",
        "select::picker(select):first-child",
        "details::details-content:first-child",
    ] {
        assert!(parses(selector), "{selector}");
    }
    assert!(!parses("select::picker(select)[open]"));
    assert!(!parses("select::picker(select).a"));
}

#[test]
fn conditions_after_a_pseudo_element_count_as_selector_inputs() {
    let sheet = parse_stylesheet("select::picker(select):is(:disabled, :state(loading)) { z-index: 1; }").unwrap();
    assert!(sheet.rules.reads_attribute("disabled"));
    assert_eq!(
        sheet.rules[0].custom_states(),
        [crate::custom_state::intern_custom_state("loading")]
    );
}

#[test]
fn picker_icon_and_checkmark_resolve_as_parts() {
    let sheet = parse_stylesheet(
        r#"
        select::picker-icon { color: #ff0000; }
        option::checkmark { color: #00ff00; }
        "#,
    )
    .expect("stylesheet should parse");
    let resolve = |tag: &str, slot: PseudoElement| {
        StyleResolver::resolve_pseudo_element(
            &TestDom::single(tag),
            0,
            slot,
            PseudoState::empty(),
            &ComputedStyle::default(),
            std::slice::from_ref(&sheet),
            StyleContext::on(MediaEnvironment::default()),
        )
    };
    let icon = resolve("select", PseudoElement::PickerIcon).expect("::picker-icon must resolve");
    assert!((icon.color.r - 1.0).abs() < 1e-5);
    let check = resolve("option", PseudoElement::Checkmark).expect("::checkmark must resolve");
    assert!((check.color.g - 1.0).abs() < 1e-5);
    assert!(resolve("option", PseudoElement::PickerIcon).is_none());
}

#[test]
fn base_select_is_an_appearance_and_keeps_the_ua_control_defaults() {
    let sheet = parse_stylesheet("select { appearance: base-select; }").unwrap();
    let style = resolve_style(&TestDom::single("select"), 0, None, std::slice::from_ref(&sheet));
    assert_eq!(style.appearance, crate::Appearance::BaseSelect);
    assert_eq!(style.border_width, Sides::all(LengthPercentage::Px(1.0)));
}

#[test]
fn base_is_an_appearance_and_formats_as_base() {
    let sheet = parse_stylesheet("input { appearance: base; }").unwrap();
    let style = resolve_style(&TestDom::single("input"), 0, None, std::slice::from_ref(&sheet));
    assert_eq!(style.appearance, crate::Appearance::Base);
    assert_eq!(
        crate::CssProperty::Appearance(crate::Appearance::Base).format_css(),
        "base"
    );
}

#[test]
fn slider_parts_resolve_on_range_inputs_and_progress_bars() {
    let sheet = parse_stylesheet(
        r#"
        input::slider-track { background-color: #ff0000; }
        input::slider-thumb { width: 9px; }
        progress::slider-fill { background-color: #00ff00; }
        "#,
    )
    .expect("stylesheet should parse");
    let resolve = |tag: &str, slot: PseudoElement| {
        StyleResolver::resolve_pseudo_element(
            &TestDom::single(tag),
            0,
            slot,
            PseudoState::empty(),
            &ComputedStyle::default(),
            std::slice::from_ref(&sheet),
            StyleContext::on(MediaEnvironment::default()),
        )
    };
    let track = resolve("input", PseudoElement::SliderTrack).expect("::slider-track must resolve");
    assert!((track.background_color.r - 1.0).abs() < 1e-5);
    let thumb = resolve("input", PseudoElement::SliderThumb).expect("::slider-thumb must resolve");
    assert_eq!(thumb.width, LengthPercentageAuto::Px(9.0));
    let fill = resolve("progress", PseudoElement::SliderFill).expect("::slider-fill must resolve");
    assert!((fill.background_color.g - 1.0).abs() < 1e-5);
    assert!(resolve("progress", PseudoElement::SliderThumb).is_none());
    for slot in [
        PseudoElement::SliderTrack,
        PseudoElement::SliderFill,
        PseudoElement::SliderThumb,
    ] {
        assert!(PseudoElement::PARTS.contains(&slot));
        assert_eq!(slot.box_index(), None);
    }
}

/// Every attribute a selector reads, directly or through a pseudo-class that
/// answers from one, is an input the stylesheet records.
#[test]
fn stylesheets_record_the_attributes_their_selectors_read() {
    let check = |selector: &str, reads: &[&str]| {
        let sheet = parse_stylesheet(&format!("{selector} {{ opacity: 0.5; }}")).unwrap();
        assert_eq!(sheet.rules.len(), 1, "{selector}");
        for name in [
            "data-a",
            "data-b",
            "data-c",
            "checked",
            "value",
            "max",
            "min",
            "disabled",
            "type",
            "readonly",
            "open",
            "popover",
            "placeholder",
        ] {
            assert_eq!(sheet.rules.reads_attribute(name), reads.contains(&name), "{selector} reads {name}");
        }
    };
    check("[data-a]", &["data-a"]);
    check(
        ":is([data-a]) :has(> [data-b]) ~ :nth-child(odd of [data-c])",
        &["data-a", "data-b", "data-c"],
    );
    check(":checked", &["checked", "value"]);
    check(":indeterminate", &["checked", "value", "max"]);
    check(":disabled", &["disabled"]);
    check(":enabled", &["disabled"]);
    check(":read-only", &["type", "readonly", "disabled"]);
    check(":read-write", &["type", "readonly", "disabled"]);
    check(":in-range", &["type", "value", "min", "max"]);
    check(":out-of-range", &["type", "value", "min", "max"]);
    check(":default", &["type"]);
    check(":open", &["open"]);
    check(":popover-open", &["popover"]);
    check(":placeholder-shown", &["placeholder", "type", "value"]);
    check(":hover:focus:active", &[]);
}
