

#[test]
fn order_leaves_the_document_in_source_order() {
    let (world, entity) = input_canvas(ORDERED_ROW, 300, 100);
    let a = node_index(&world, entity, "#a");
    let state = canvas(&world, entity);

    let body = state.dom().nodes[a as usize].parent.expect("a parent");
    let source: Vec<u32> = state.dom().nodes[body as usize]
        .children
        .iter()
        .copied()
        .filter(|child| state.dom().nodes[*child as usize].is_element())
        .collect();
    assert_eq!(
        source[0], a,
        "the document keeps the order the items were authored in"
    );
    assert_eq!(
        state.dom().query_selector("div"),
        Some(a),
        "a document query answers in source order, not visual order"
    );
}

#[test]
fn a_changed_order_reorders_a_laid_out_canvas() {
    let (mut world, entity) = input_canvas(ORDERED_ROW, 300, 100);
    let a = node_index(&world, entity, "#a");
    let c = node_index(&world, entity, "#c");

    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).expect("canvas");
        let order = acacia_ui_style::longhand_id("order").expect("order is a longhand");
        state
            .live_node_mut(a)
            .unwrap()
            .write_style(order, &integer_value(-1), &[])
            .expect("order is a writable longhand");
    }
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);

    let state = canvas(&world, entity);
    assert_eq!(
        state.layout_rect(a).expect("laid out").x,
        0.0,
        "a rewritten order re-attaches the layout children"
    );
    assert_eq!(state.layout_rect(c).expect("laid out").x, 120.0);
}
