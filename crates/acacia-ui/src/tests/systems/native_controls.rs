pub(super) fn canvas(
    world: &World,
    entity: acacia_core::Entity,
) -> acacia_ecs::Borrow<'_, MountedUiInstance> {
    acacia_ecs::Borrow::map(world.get_resource::<UiDocumentStore>().unwrap(), |store| {
        store.get(entity).unwrap()
    })
}

pub(super) const TOGGLE_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#t { width: 20px; height: 20px; }
</style></head><body><toggle id="t"></toggle></body></html>"#;

pub(super) fn node_layout(
    world: &World,
    entity: acacia_core::Entity,
    idx: u32,
) -> acacia_ui_layout::LayoutResult {
    let state = canvas(world, entity);
    let taffy_id = state.nodes[idx as usize].taffy_node.unwrap();
    state.layout_tree.layout(taffy_id)
}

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
