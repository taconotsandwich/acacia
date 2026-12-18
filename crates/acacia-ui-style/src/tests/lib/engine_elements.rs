#[test]
fn the_engine_elements_take_their_boxes_from_the_engine_element_sheet() {
    let resolve = |dom: &TestDom, sheets: &[crate::Stylesheet]| {
        StyleResolver::resolve(dom, 0, None, sheets, StyleContext::on(MediaEnvironment::default()))
    };
    for tag in ["acacia-tabs", "acacia-tab", "acacia-tab-panel", "acacia-list-view", "acacia-tree-view"] {
        let style = resolve(&TestDom::single(tag), &[]);
        assert_eq!(style.display, crate::Display::Block, "{tag}");
    }
    let list = resolve(&TestDom::single("acacia-list-view"), &[]);
    assert_eq!(list.position, crate::Position::Relative);
    assert_eq!(list.overflow_y, crate::Overflow::Auto);

    let split = resolve(&TestDom::single("acacia-split-view"), &[]);
    assert_eq!(split.display, crate::Display::Flex);
    assert_eq!(split.column_gap, LengthPercentage::Px(6.0));

    let table = TestDom::single("table").with_attribute("acacia-items", "rows");
    assert_eq!(resolve(&table, &[]).display, crate::Display::Block);
    let plain = resolve(&TestDom::single("table"), &[]);
    assert_eq!(plain.display, crate::Display::Table, "an ordinary table is HTML's");

    let sortable = TestDom::single("th").with_attribute("acacia-sortable", "");
    assert_eq!(resolve(&sortable, &[]).cursor, crate::Cursor::Pointer);

    assert!(
        crate::cascade::attribute_affects_style(&[], "acacia-input-action"),
        "the sheet's `kbd[acacia-input-action]` rule reads the attribute"
    );
}

#[test]
fn an_author_rule_overrides_the_engine_element_sheet() {
    let sheet =
        parse_stylesheet("acacia-tab-panel { display: flex; } acacia-list-view { overflow-y: hidden; }").unwrap();
    let resolve = |tag: &str| {
        StyleResolver::resolve(
            &TestDom::single(tag),
            0,
            None,
            std::slice::from_ref(&sheet),
            StyleContext::on(MediaEnvironment::default()),
        )
    };
    assert_eq!(resolve("acacia-tab-panel").display, crate::Display::Flex);
    assert_eq!(resolve("acacia-list-view").overflow_y, crate::Overflow::Hidden);
}
