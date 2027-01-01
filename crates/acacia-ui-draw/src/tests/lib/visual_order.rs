// -----------------------------------------------------------------------
// Derived visual ordering: `order` moves a flex item in the one traversal
// layout, paint and hit testing share, and moves nothing in the document.
// -----------------------------------------------------------------------

fn rect_colors(world: &World) -> Vec<[f32; 4]> {
    world
        .resource::<UIDrawList>()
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
            state.layout_rect(&world, b).expect("laid out").x(),
            0.0,
            "the item with the lowest order is laid out first"
        );
        assert_eq!(state.layout_rect(&world, c).expect("laid out").x(), 60.0);
        assert_eq!(
            state.layout_rect(&world, a).expect("laid out").x(),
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
        hit_test_canvas_at(&world, &state, [150.0, 30.0]),
        Some(a),
        "the moved item is hit where the visual order put it"
    );
    assert_eq!(hit_test_canvas_at(&world, &state, [30.0, 30.0]), Some(b));
}
