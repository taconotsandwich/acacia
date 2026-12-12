#[test]
fn replaced_elements_default_to_inline_display() {
    let mut builder = TestDom::multi();
    let body = builder.add_node("body", None, &[], None);
    let img = builder.add_node("img", None, &[], Some(body));
    let video = builder.add_node("video", None, &[], Some(body));
    let svg = builder.add_node("svg", None, &[], Some(body));
    let canvas = builder.add_node("canvas", None, &[], Some(body));
    let dom = builder.build();
    let body_style = resolve_style(&dom, body, None, &[]);

    for (tag, idx) in [("img", img), ("video", video), ("svg", svg), ("canvas", canvas)] {
        let style = resolve_style(&dom, idx, Some(&body_style), &[]);
        assert_eq!(style.display, Display::Inline, "{tag} defaults to display: inline");
    }
}

#[test]
fn text_decoration_does_not_propagate_into_inline_replaced_elements() {
    let mut builder = TestDom::multi();
    let u = builder.add_node("u", None, &[], None);
    let span = builder.add_node("span", None, &[], Some(u));
    let img = builder.add_node("img", None, &[], Some(u));
    let video = builder.add_node("video", None, &[], Some(u));
    let svg = builder.add_node("svg", None, &[], Some(u));
    let canvas = builder.add_node("canvas", None, &[], Some(u));
    let dom = builder.build();

    let u_style = resolve_style(&dom, u, None, &[]);
    assert!(u_style.text_decoration_line.underline);

    let span_style = resolve_style(&dom, span, Some(&u_style), &[]);
    assert!(
        span_style.text_decoration_line.underline,
        "non-replaced inline span inherits underline propagation"
    );

    for (tag, idx) in [("img", img), ("video", video), ("svg", svg), ("canvas", canvas)] {
        let style = resolve_style(&dom, idx, Some(&u_style), &[]);
        assert!(
            style.text_decoration_line.is_none(),
            "CSS Text Decoration 3 §3 stops propagation into inline replaced <{tag}>"
        );
    }
}

#[test]
fn css_display_3_blockification_covers_root_flex_grid_float_abspos_contents_and_pseudos() {
    struct StyledDom {
        dom: TestDom,
        displays: std::collections::HashMap<u32, Display>,
    }
    impl DomAccess for StyledDom {
        fn tag(&self, idx: u32) -> &str {
            self.dom.tag(idx)
        }
        fn id(&self, idx: u32) -> Option<&str> {
            self.dom.id(idx)
        }
        fn classes(&self, idx: u32) -> &[String] {
            self.dom.classes(idx)
        }
        fn pseudo_state(&self, idx: u32) -> PseudoState {
            self.dom.pseudo_state(idx)
        }
        fn parent_idx(&self, idx: u32) -> Option<u32> {
            self.dom.parent_idx(idx)
        }
        fn child_count(&self, idx: u32) -> usize {
            self.dom.child_count(idx)
        }
        fn child_at(&self, idx: u32, position: usize) -> Option<u32> {
            self.dom.child_at(idx, position)
        }
        fn inline_declarations(&self, idx: u32) -> &[crate::specified::Declaration] {
            self.dom.inline_declarations(idx)
        }
        fn computed_display(&self, idx: u32) -> Option<Display> {
            self.displays.get(&idx).copied()
        }
    }

    // Root element blockifies inline and display: contents.
    let root_span = TestDom::single("span");
    assert_eq!(resolve_style(&root_span, 0, None, &[]).display, Display::Block);
    let root_contents = TestDom::single("div").with_inline_style("display: contents;");
    assert_eq!(resolve_style(&root_contents, 0, None, &[]).display, Display::Block);

    let mut b = TestDom::multi();
    let body = b.add_node("body", None, &[], None);
    let block_span = b.add_node("span", None, &[], Some(body));
    let float_span = b.add_node("span", None, &["fl"], Some(body));
    let abs_span = b.add_node("span", None, &["abs"], Some(body));
    let fixed_iflex = b.add_node("div", None, &["fix-if"], Some(body));
    let flex = b.add_node("div", None, &["flex"], Some(body));
    let flex_span = b.add_node("span", None, &[], Some(flex));
    let flex_igrid = b.add_node("div", None, &["igrid"], Some(flex));
    let flex_none = b.add_node("span", None, &["none"], Some(flex));
    let flex_contents = b.add_node("div", None, &["contents"], Some(flex));
    let through_contents_span = b.add_node("span", None, &[], Some(flex_contents));
    let grid = b.add_node("div", None, &["igrid"], Some(body));
    let grid_span = b.add_node("span", None, &[], Some(grid));

    let sheet = parse_stylesheet(
        r#"
        .fl { float: left; }
        .abs { position: absolute; }
        .fix-if { position: fixed; display: inline-flex; }
        .flex { display: flex; }
        .igrid { display: inline-grid; }
        .none { display: none; }
        .contents { display: contents; }
        .flex::before { content: "x"; }
        body::before { content: "y"; }
        "#,
    )
    .unwrap();
    let sheets = [sheet];
    let mut sdom = StyledDom {
        dom: b.build(),
        displays: std::collections::HashMap::new(),
    };
    let body_s = resolve_style(&sdom, body, None, &sheets);
    sdom.displays.insert(body, body_s.display);
    let flex_s = resolve_style(&sdom, flex, Some(&body_s), &sheets);
    sdom.displays.insert(flex, flex_s.display);
    let flex_contents_s = resolve_style(&sdom, flex_contents, Some(&flex_s), &sheets);
    sdom.displays.insert(flex_contents, flex_contents_s.display);
    let grid_s = resolve_style(&sdom, grid, Some(&body_s), &sheets);
    sdom.displays.insert(grid, grid_s.display);

    assert_eq!(resolve_style(&sdom, block_span, Some(&body_s), &sheets).display, Display::Inline);
    assert_eq!(resolve_style(&sdom, float_span, Some(&body_s), &sheets).display, Display::Block);
    assert_eq!(resolve_style(&sdom, abs_span, Some(&body_s), &sheets).display, Display::Block);
    assert_eq!(resolve_style(&sdom, fixed_iflex, Some(&body_s), &sheets).display, Display::Flex);
    assert_eq!(resolve_style(&sdom, flex_span, Some(&flex_s), &sheets).display, Display::Block);
    assert_eq!(resolve_style(&sdom, flex_igrid, Some(&flex_s), &sheets).display, Display::Grid);
    assert_eq!(resolve_style(&sdom, flex_none, Some(&flex_s), &sheets).display, Display::None);
    assert_eq!(flex_contents_s.display, Display::Contents);
    assert_eq!(
        resolve_style(&sdom, through_contents_span, Some(&flex_contents_s), &sheets).display,
        Display::Block
    );
    assert_eq!(resolve_style(&sdom, grid_span, Some(&grid_s), &sheets).display, Display::Block);

    let scope = StyleContext::on(MediaEnvironment::default());
    let flex_before = StyleResolver::resolve_pseudo_element(
        &sdom,
        flex,
        PseudoElement::Before,
        PseudoState::empty(),
        &flex_s,
        &sheets,
        scope,
    )
    .unwrap();
    assert_eq!(flex_before.display, Display::Block);
    let body_before = StyleResolver::resolve_pseudo_element(
        &sdom,
        body,
        PseudoElement::Before,
        PseudoState::empty(),
        &body_s,
        &sheets,
        scope,
    )
    .unwrap();
    assert_eq!(body_before.display, Display::Inline);
}
