// -----------------------------------------------------------------------
// Derived visual ordering: `order` moves a flex item in the one traversal
// layout, paint and hit testing share, and moves nothing in the document.
// -----------------------------------------------------------------------

const ORDERED_ROW: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
body { display: flex; }
div { width: 60px; height: 60px; }
#a { background-color: red; order: 2; }
#b { background-color: lime; }
#c { background-color: blue; }
</style></head><body><div id="a"></div><div id="b"></div><div id="c"></div></body></html>"#;

fn rect_colors(world: &World) -> Vec<[f32; 4]> {
    world
        .resource::<UiDrawList>()
        .rect_instances
        .iter()
        .map(|rect| rect.color)
        .collect()
}

#[test]
fn order_moves_a_flex_item_in_layout_paint_and_hit_testing() {
    let (mut world, entity) = input_canvas(ORDERED_ROW, 300, 100);
    let a = node_index(&world, entity, "#a");
    let b = node_index(&world, entity, "#b");
    let c = node_index(&world, entity, "#c");

    {
        let state = canvas(&world, entity);
        assert_eq!(
            state.layout_rect(b).expect("laid out").x,
            0.0,
            "the item with the lowest order is laid out first"
        );
        assert_eq!(state.layout_rect(c).expect("laid out").x, 60.0);
        assert_eq!(
            state.layout_rect(a).expect("laid out").x,
            120.0,
            "order: 2 moves the source-first item last"
        );
    }

    ui_paint_system(&mut world);
    let colors = rect_colors(&world);
    let painted: Vec<[f32; 4]> = colors.into_iter().filter(|color| color[3] > 0.0).collect();
    assert_eq!(
        painted,
        vec![
            [0.0, 1.0, 0.0, 1.0],
            [0.0, 0.0, 1.0, 1.0],
            [1.0, 0.0, 0.0, 1.0],
        ],
        "paint follows the same visual order layout used"
    );

    let state = canvas(&world, entity);
    assert_eq!(
        hit_test_canvas_at(&state, [150.0, 30.0]),
        Some(a),
        "the moved item is hit where the visual order put it"
    );
    assert_eq!(hit_test_canvas_at(&state, [30.0, 30.0]), Some(b));
}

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
            .write_style_at(a, order, &integer_value(-1), &[])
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
