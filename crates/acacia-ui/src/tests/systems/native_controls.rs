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
