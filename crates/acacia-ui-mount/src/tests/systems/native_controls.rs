

#[test]
fn visibility_hidden_element_is_not_hit_testable() {
    let base = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#a { width: 100px; height: 100px; __VIS__ }
</style></head><body><div id="a"></div></body></html>"#;

    // Visible: a point over #a hits #a.
    let visible = base.replace("__VIS__", "");
    let (world, entity) = input_canvas(&visible, 200, 200);
    let a = node_index(&world, entity, "#a");
    assert_eq!(
        hit_test_canvas_at(&canvas(&world, entity), [10.0, 10.0]),
        Some(a),
        "a visible element should be hit"
    );

    // Hidden: the same point no longer hits #a; it falls through to an
    // ancestor, matching CSS `visibility: hidden` non-interactivity.
    let hidden = base.replace("__VIS__", "visibility: hidden;");
    let (world, entity) = input_canvas(&hidden, 200, 200);
    let a = node_index(&world, entity, "#a");
    assert_ne!(
        hit_test_canvas_at(&canvas(&world, entity), [10.0, 10.0]),
        Some(a),
        "a visibility:hidden element must not be hit"
    );
}

/// A `summary` its `details` owns draws a marker in the colour `::marker`
/// gives it, left of its content, pointing down while open and at the content
/// once closed; `list-style-type: none` hides it. The open body paints the
/// background `::details-content` gives it, below the summary.
#[test]
fn a_disclosure_marker_and_body_paint_from_their_parts() {
    use crate::geometry_cache::NodeGeometry;
    use crate::systems::controls::panels;

    let html = r#"<html><head><style>
html, body { margin: 0; }
#d { width: 120px; }
#d::details-content { background-color: #00ff00; }
#h::marker { color: #ff0000; font-size: 16px; }
#plain { list-style-type: none; }
</style></head><body>
<details id="d" open><summary id="h">Head</summary><div style="height: 20px"></div></details>
<details id="q"><summary id="plain">Plain</summary></details>
</body></html>"#;
    let (mut world, entity) = input_canvas(html, 200, 200);
    let details = node_index(&world, entity, "#d");
    let summary = node_index(&world, entity, "#h");
    let plain = node_index(&world, entity, "#plain");
    let content = acacia_core::Rect {
        x: 40.0,
        y: 10.0,
        width: 60.0,
        height: 20.0,
    };
    let marker = |world: &acacia_ecs::World, node: u32| {
        let state = canvas(world, entity);
        let mut geo = NodeGeometry::default();
        panels::append_marker(&mut geo, state.view(), node, &content, 1.0);
        geo.control_rects
    };
    let body = |world: &acacia_ecs::World| {
        let state = canvas(world, entity);
        let rect = state.layout_rect(details).unwrap();
        let mut geo = NodeGeometry::default();
        panels::append_details_content(state.view(), &state.layout_tree, details, rect, 1.0, &mut geo);
        geo.control_rects
    };
    let near = |color: [f32; 4], want: [f32; 4]| color.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-4);

    let open = marker(&world, summary);
    assert_eq!(open.len(), 8, "a 16px marker is eight rows tall");
    assert!(open.iter().all(|rect| near(rect.color, [1.0, 0.0, 0.0, 1.0])));
    assert!(open.iter().all(|rect| rect.position[0] >= 28.0 && rect.position[0] + rect.size[0] <= 36.0));
    assert!(open[0].size[0] > open[7].size[0], "an open marker points down");
    assert!(marker(&world, plain).is_empty(), "list-style-type: none hides the marker");

    let fill = body(&world);
    assert_eq!(fill.len(), 1);
    assert!(near(fill[0].color, [0.0, 1.0, 0.0, 1.0]));
    assert!((fill[0].size[0] - 120.0).abs() < 1e-3 && (fill[0].size[1] - 20.0).abs() < 1e-3);

    {
        let store = world.resource_mut::<crate::mounted::UiDocumentStore>();
        let state = store.get_mut(entity).unwrap();
        for node in [summary, details] {
            state.nodes[node as usize].dirty = acacia_ui_layout::DirtyFlags::empty();
        }
        assert!(state.set_value_at(details, "open", "false"));
        assert!(state.nodes[summary as usize].dirty.contains(acacia_ui_layout::DirtyFlags::PAINT_DIRTY));
        assert!(state.nodes[details as usize].dirty.contains(acacia_ui_layout::DirtyFlags::PAINT_DIRTY));
    }
    let closed = marker(&world, summary);
    assert!(closed[4].size[0] > closed[0].size[0], "a closed marker points at the content");
    assert_eq!(closed[0].position[0], 28.0);
    assert!(body(&world).is_empty(), "a closed body paints nothing");
}
