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
        fn tag(&self, idx: Entity) -> &str {
            self.dom.tag(idx)
        }
        fn id(&self, idx: Entity) -> Option<&str> {
            self.dom.id(idx)
        }
        fn classes(&self, idx: Entity) -> &[String] {
            self.dom.classes(idx)
        }
        fn pseudo_state(&self, idx: Entity) -> PseudoState {
            self.dom.pseudo_state(idx)
        }
        fn parent_idx(&self, idx: Entity) -> Option<Entity> {
            self.dom.parent_idx(idx)
        }
        fn child_count(&self, idx: Entity) -> usize {
            self.dom.child_count(idx)
        }
        fn child_at(&self, idx: Entity, position: usize) -> Option<Entity> {
            self.dom.child_at(idx, position)
        }
        fn inline_declarations(&self, idx: Entity) -> &[crate::specified::Declaration] {
            self.dom.inline_declarations(idx)
        }
        fn computed_display(&self, idx: Entity) -> Option<Display> {
            self.displays.get(&idx.index()).copied()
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
        ent(flex),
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
        ent(body),
        PseudoElement::Before,
        PseudoState::empty(),
        &body_s,
        &sheets,
        scope,
    )
    .unwrap();
    assert_eq!(body_before.display, Display::Inline);
}

#[test]
fn scroll_snap_stop_padding_and_margin_parse_cascade_and_validate() {
    let mut builder = TestDom::multi();
    let root = builder.add_node("html", None, &[], None);
    let container = builder.add_node("div", Some("c"), &[], Some(root));
    let item = builder.add_node("div", Some("i"), &[], Some(container));
    let child = builder.add_node("div", Some("ch"), &[], Some(item));
    let dom = builder.build();

    let css = r#"
        #c {
            scroll-padding: 12px 10% 8px;
            scroll-padding-left: auto;
        }
        #i {
            scroll-snap-stop: always;
            scroll-margin: 10px -6px 4px 2em;
            font-size: 10px;
        }
        #ch {
            scroll-padding-top: -5px;
            scroll-margin-top: 20%;
        }
    "#;
    let sheet = parse_stylesheet(css).unwrap();
    let sheets = [sheet];
    let root_s = resolve_style(&dom, root, None, &sheets);
    let c_s = resolve_style(&dom, container, Some(&root_s), &sheets);
    let i_s = resolve_style(&dom, item, Some(&c_s), &sheets);
    let ch_s = resolve_style(&dom, child, Some(&i_s), &sheets);

    assert_eq!(c_s.scroll_padding.top, LengthPercentageAuto::Px(12.0));
    assert_eq!(c_s.scroll_padding.right, LengthPercentageAuto::Percent(10.0));
    assert_eq!(c_s.scroll_padding.bottom, LengthPercentageAuto::Px(8.0));
    assert_eq!(c_s.scroll_padding.left, LengthPercentageAuto::Auto);
    assert_eq!(c_s.scroll_snap_stop, ScrollSnapStop::Normal);

    assert_eq!(i_s.scroll_snap_stop, ScrollSnapStop::Always);
    assert_eq!(i_s.scroll_margin.top, 10.0);
    assert_eq!(i_s.scroll_margin.right, -6.0);
    assert_eq!(i_s.scroll_margin.bottom, 4.0);
    assert_eq!(i_s.scroll_margin.left, 20.0);

    // Non-inherited + invalid negative scroll-padding and percentage scroll-margin refused.
    assert_eq!(ch_s.scroll_snap_stop, ScrollSnapStop::Normal);
    assert_eq!(ch_s.scroll_padding.top, LengthPercentageAuto::Auto);
    assert_eq!(ch_s.scroll_margin.top, 0.0);
}

#[test]
fn table_properties_parse_inherit_and_refuse_invalid_values_css21_17() {
    let mut builder = TestDom::multi();
    let table = builder.add_node("table", Some("t"), &[], None);
    let caption = builder.add_node("caption", Some("cap"), &[], Some(table));
    let colgroup = builder.add_node("colgroup", None, &[], Some(table));
    let col = builder.add_node("col", Some("col"), &[], Some(colgroup));
    let tbody = builder.add_node("tbody", None, &[], Some(table));
    let tr = builder.add_node("tr", Some("r"), &[], Some(tbody));
    let td = builder.add_node("td", Some("c"), &[], Some(tr));
    let dom = builder.build();

    let css = r#"
        #t {
            table-layout: fixed;
            border-collapse: collapse;
            border-spacing: 4px 6px;
            caption-side: bottom;
            empty-cells: hide;
        }
        #r { visibility: collapse; vertical-align: top; }
        #c { border-spacing: -2px; table-layout: bogus; }
        #col { border-spacing: 3px; }
    "#;
    let sheets = [parse_stylesheet(css).unwrap()];
    let table_s = resolve_style(&dom, table, None, &sheets);
    let caption_s = resolve_style(&dom, caption, Some(&table_s), &sheets);
    let colgroup_s = resolve_style(&dom, colgroup, Some(&table_s), &sheets);
    let col_s = resolve_style(&dom, col, Some(&colgroup_s), &sheets);
    let tbody_s = resolve_style(&dom, tbody, Some(&table_s), &sheets);
    let tr_s = resolve_style(&dom, tr, Some(&tbody_s), &sheets);
    let td_s = resolve_style(&dom, td, Some(&tr_s), &sheets);

    assert_eq!(table_s.table_layout, TableLayout::Fixed);
    assert_eq!(table_s.border_collapse, BorderCollapse::Collapse);
    assert_eq!(table_s.border_spacing, [4.0, 6.0]);
    assert_eq!(table_s.caption_side, CaptionSide::Bottom);
    assert_eq!(table_s.empty_cells, EmptyCells::Hide);

    // border-collapse, border-spacing, caption-side and empty-cells inherit;
    // table-layout does not, and invalid values leave the inherited ones.
    assert_eq!(td_s.table_layout, TableLayout::Auto);
    assert_eq!(td_s.border_collapse, BorderCollapse::Collapse);
    assert_eq!(td_s.border_spacing, [4.0, 6.0]);
    assert_eq!(td_s.caption_side, CaptionSide::Bottom);
    assert_eq!(td_s.empty_cells, EmptyCells::Hide);
    // One length stands for both axes.
    assert_eq!(col_s.border_spacing, [3.0, 3.0]);

    assert_eq!(caption_s.display, Display::TableCaption);
    assert_eq!(colgroup_s.display, Display::TableColumnGroup);
    assert_eq!(col_s.display, Display::TableColumn);
    assert_eq!(tr_s.visibility, Visibility::Collapse);
    // The HTML UA sheet centres row groups and lets rows and cells inherit.
    assert_eq!(tbody_s.vertical_align, VerticalAlign::Middle);
    assert_eq!(tr_s.vertical_align, VerticalAlign::Top);
    assert_eq!(td_s.vertical_align, VerticalAlign::Top);
}

#[test]
fn table_internal_displays_blockify_like_other_internal_boxes() {
    for display in [Display::TableCaption, Display::TableColumn, Display::TableColumnGroup] {
        assert_eq!(blockify_display(display), Display::Block, "{display:?}");
    }
}
