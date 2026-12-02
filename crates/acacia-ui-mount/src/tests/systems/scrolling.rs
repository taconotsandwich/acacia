#[test]
fn nested_scroll_offsets_accumulate_independently_on_both_axes() {
    let document = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#outer { position: absolute; left: 10px; top: 20px; width: 160px; height: 140px; }
#inner { position: absolute; left: 30px; top: 40px; width: 100px; height: 80px; }
#target { position: absolute; left: 13px; top: 17px; width: 10px; height: 10px; }
</style></head><body><div id="outer"><div id="inner"><div id="target"></div></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(document, 240, 220);
    let outer = node_index(&world, entity, "#outer");
    let inner = node_index(&world, entity, "#inner");
    let target = node_index(&world, entity, "#target");

    let rect = {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).expect("canvas");
        state.nodes[outer as usize].scroll_offset = [3.0, 5.0];
        state.nodes[inner as usize].scroll_offset = [7.0, 11.0];
        super::controls::absolute_layout_rect(state, target).expect("target layout")
    };

    assert_eq!([rect.x, rect.y], [43.0, 61.0]);
}

#[test]
fn relayout_refreshes_the_scroll_extent() {
    let (mut world, entity) = scroll_canvas(
        "",
        "<div id='target' style='width:100px;height:80px'></div>",
    );
    assert_eq!(viewport_scroll_area(&world, entity).limit(), [0.0, 30.0]);
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        let target = state.element_handle("target").unwrap();
        crate::presentation::set_presentation_style(
            state,
            target,
            acacia_ui_style::longhand_id("height").unwrap(),
            &crate::test_support::px_value(180.0),
            &[],
        )
        .unwrap();
    }
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    assert_eq!(viewport_scroll_area(&world, entity).limit(), [0.0, 130.0]);
}

#[test]
fn changing_descendant_clipping_refreshes_the_scroll_extent() {
    let document = r#"<html><head><style>
html, body { margin:0; padding:0; width:100%; height:100%; }
#viewport { width:100px; height:50px; overflow:scroll; }
#clip { width:100px; height:20px; overflow:clip; }
#clip.open { overflow:visible; }
#leaf { width:100px; height:200px; }
</style></head><body><div id="viewport"><div id="clip"><div id="leaf"></div></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(document, 200, 200);
    assert_eq!(viewport_scroll_area(&world, entity).limit(), [0.0, 0.0]);
    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        let clip = state.element_handle("clip").unwrap();
        crate::presentation::set_presentation_class(state, clip, "open", true).unwrap();
    }
    ui_style_resolution_system(&mut world);
    assert_eq!(
        viewport_scroll_area(&world, entity).limit(),
        [0.0, 150.0],
        "clipping changes are visible even before the following layout pass"
    );
}

#[test]
fn tall_document_scrolls_root_viewport_without_height_100_or_overflow_auto() {
    let document = r#"<html><head><style>
body { margin: 0; }
#tall { width: 100px; height: 420px; }
</style></head><body><div id="tall"></div></body></html>"#;
    let (world, entity) = input_canvas(document, 200, 100);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).expect("canvas");
    let root = state.root();
    assert_eq!(state.dom().node(root).tag, "html");
    let area = crate::systems::scroll::area(state.scroll_view(), root).expect("root scroll area");
    assert_eq!(area.viewport, [200.0, 100.0]);
    assert_eq!(area.limit(), [0.0, 320.0]);
    assert_eq!(state.view().style(root).overflow_y, acacia_ui_style::Overflow::Auto);
}

#[test]
fn viewport_overflow_propagates_from_body_when_html_is_visible() {
    let propagated_hidden = r#"<html><head><style>
body { margin: 0; overflow: hidden; }
#tall { width: 100px; height: 420px; }
</style></head><body><div id="tall"></div></body></html>"#;
    let (world, entity) = input_canvas(propagated_hidden, 200, 100);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).expect("canvas");
    let root = state.root();
    let body = node_index(&world, entity, "body");
    assert_eq!(state.view().style(root).overflow_y, acacia_ui_style::Overflow::Hidden);
    assert_eq!(state.view().style(body).overflow_y, acacia_ui_style::Overflow::Visible);
    assert_eq!(
        crate::systems::scroll::area(state.scroll_view(), root).unwrap().limit(),
        [0.0, 0.0]
    );
    assert_eq!(
        crate::systems::scroll::area(state.scroll_view(), body).unwrap().limit(),
        [0.0, 0.0]
    );

    let html_blocks_propagation = r#"<html><head><style>
html { overflow: hidden; }
body { margin: 0; height: 80px; overflow: auto; }
#tall { width: 100px; height: 280px; }
</style></head><body><div id="tall"></div></body></html>"#;
    let (world, entity) = input_canvas(html_blocks_propagation, 200, 100);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).expect("canvas");
    let root = state.root();
    let body = node_index(&world, entity, "body");
    assert_eq!(state.view().style(root).overflow_y, acacia_ui_style::Overflow::Hidden);
    assert_eq!(state.view().style(body).overflow_y, acacia_ui_style::Overflow::Auto);
    assert_eq!(
        crate::systems::scroll::area(state.scroll_view(), root).unwrap().limit(),
        [0.0, 0.0]
    );
    assert_eq!(
        crate::systems::scroll::area(state.scroll_view(), body).unwrap().limit(),
        [0.0, 200.0]
    );
}
