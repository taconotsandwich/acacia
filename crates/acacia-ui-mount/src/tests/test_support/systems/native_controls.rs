pub fn canvas(
    world: &World,
    entity: acacia_core::Entity,
) -> acacia_ecs::Borrow<'_, MountedUIInstance> {
    acacia_ecs::Borrow::map(world.get_resource::<UIDocumentStore>().unwrap(), |store| {
        store.get(entity).unwrap()
    })
}

pub const TOGGLE_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#t { width: 20px; height: 20px; }
</style></head><body><input id="t" type="checkbox"></body></html>"#;

pub fn node_layout(
    world: &World,
    entity: acacia_core::Entity,
    idx: acacia_core::Entity,
) -> acacia_core::Rect {
    let state = canvas(world, entity);
    let taffy_id = world
        .get::<crate::components::UILayoutState>(idx)
        .unwrap()
        .taffy_node
        .unwrap();
    state.layout_tree.layout(taffy_id)
}
