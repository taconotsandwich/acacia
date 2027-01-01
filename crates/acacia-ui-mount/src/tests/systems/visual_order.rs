#[test]
fn order_leaves_the_document_in_source_order() {
    let (world, entity) = input_canvas(ORDERED_ROW, 300, 100);
    let a = node_index(&world, entity, "#a");
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let tree = views.tree(&state);

    let body = tree.parent(a).expect("a parent");
    let source: Vec<Entity> = tree.element_children(body).collect();
    assert_eq!(
        source[0], a,
        "the document keeps the order the items were authored in"
    );
    assert_eq!(
        state.query_selector(&world, "div"),
        Some(a),
        "a document query answers in source order, not visual order"
    );
}

#[test]
fn a_changed_order_reorders_a_laid_out_canvas() {
    let (mut world, entity) = input_canvas(ORDERED_ROW, 300, 100);
    let a = node_index(&world, entity, "#a");
    let c = node_index(&world, entity, "#c");

    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        assert!(state.write_class_slot(world, a, "first", true));
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);

    let state = canvas(&world, entity);
    assert_eq!(
        state.layout_rect(&world, a).expect("laid out").x(),
        0.0,
        "a rewritten order re-attaches the layout children"
    );
    assert_eq!(state.layout_rect(&world, c).expect("laid out").x(), 120.0);
}

#[test]
fn inline_flex_and_inline_grid_honour_order_in_layout_and_hit_testing() {
    let html = r#"
        <style>
            html, body { margin: 0; padding: 0; }
            #iflex { display: inline-flex; width: 150px; height: 40px; }
            #igrid { display: inline-grid; grid-template-columns: 50px 50px 50px; height: 40px; }
            .item { width: 50px; height: 40px; }
            .o1 { order: 3; }
            .o2 { order: 1; }
            .o3 { order: 2; }
        </style>
        <body>
            <div id="iflex">
                <div id="f1" class="item o1"></div>
                <div id="f2" class="item o2"></div>
                <div id="f3" class="item o3"></div>
            </div>
            <div id="igrid">
                <div id="g1" class="item o1"></div>
                <div id="g2" class="item o2"></div>
                <div id="g3" class="item o3"></div>
            </div>
        </body>
    "#;
    let (world, entity) = input_canvas(html, 400, 200);
    let state = canvas(&world, entity);

    let f1 = node_index(&world, entity, "#f1");
    let f2 = node_index(&world, entity, "#f2");
    let f3 = node_index(&world, entity, "#f3");
    let rf1 = state.layout_rect(&world, f1).unwrap();
    let rf2 = state.layout_rect(&world, f2).unwrap();
    let rf3 = state.layout_rect(&world, f3).unwrap();
    assert!(
        rf2.x() < rf3.x() && rf3.x() < rf1.x(),
        "inline-flex order 1 < 2 < 3: f2={rf2:?} f3={rf3:?} f1={rf1:?}"
    );
    assert_eq!(
        crate::systems::hit_test::hit_test_canvas_at(&world, &state, [rf2.x() + 10.0, rf2.y() + 10.0]),
        Some(f2)
    );
    assert_eq!(
        crate::systems::hit_test::hit_test_canvas_at(&world, &state, [rf1.x() + 10.0, rf1.y() + 10.0]),
        Some(f1)
    );

    let g1 = node_index(&world, entity, "#g1");
    let g2 = node_index(&world, entity, "#g2");
    let g3 = node_index(&world, entity, "#g3");
    let rg1 = state.layout_rect(&world, g1).unwrap();
    let rg2 = state.layout_rect(&world, g2).unwrap();
    let rg3 = state.layout_rect(&world, g3).unwrap();
    assert!(
        rg2.x() < rg3.x() && rg3.x() < rg1.x(),
        "inline-grid order 1 < 2 < 3: g2={rg2:?} g3={rg3:?} g1={rg1:?}"
    );
    assert_eq!(
        crate::systems::hit_test::hit_test_canvas_at(&world, &state, [rg2.x() + 10.0, rg2.y() + 10.0]),
        Some(g2)
    );
    assert_eq!(
        crate::systems::hit_test::hit_test_canvas_at(&world, &state, [rg1.x() + 10.0, rg1.y() + 10.0]),
        Some(g1)
    );
}
