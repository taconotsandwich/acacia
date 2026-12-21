use super::{ui_layout_system, ui_style_resolution_system};
use crate::{MountedUIInstance, UICollectionRecord, UISelectionKey};
use acacia_ui_api::UICollectionId;

pub fn markup(mode: &str) -> String {
    format!(
        r#"<!DOCTYPE html><html><head><style>
html, body {{ margin: 0; padding: 0; }}
acacia-list-view, acacia-tree-view {{ width: 200px; height: 100px; }}
button {{ width: 40px; height: 20px; }}
</style><template name="row"><div id="row" acacia-item-key="$key" style="height: 20px"><button id="button">Edit</button></div></template></head><body>
<acacia-list-view id="list" aria-multiselectable="{mode}" acacia-items="rows" acacia-item-template="row" acacia-overscan="1"></acacia-list-view>
<button id="outside">Outside</button></body></html>"#
    )
}
pub fn key(value: i64) -> UISelectionKey {
    UISelectionKey::Integer(value)
}
pub fn collection() -> UICollectionId {
    UICollectionId::from_name("rows")
}
pub fn fill(world: &mut acacia_ecs::World, state: &mut MountedUIInstance, count: i64) {
    crate::replace_presentation_collection(
        world,
        state,
        collection(),
        (0..count)
            .map(|index| UICollectionRecord::new(key(index), vec![]))
            .collect(),
    )
    .unwrap();
}
pub fn layout(world: &mut acacia_ecs::World) {
    ui_style_resolution_system(world);
    ui_layout_system(world);
}
pub fn scroll(world: &mut acacia_ecs::World, state: &mut MountedUIInstance, offset: f32) {
    let list = state
        .resolve(world, state.element_handle(world, "list").unwrap())
        .unwrap();
    crate::systems::scroll::scroll_to(world, state, list, [0.0, offset]).unwrap();
}
pub fn focus_key(
    world: &mut acacia_ecs::World,
    state: &mut MountedUIInstance,
    canvas: acacia_core::Entity,
    value: i64,
    local: &str,
) -> acacia_ui_api::UIElementId {
    let list_handle = state.element_handle(world, "list").unwrap();
    crate::try_presentation_collection_focus(world, state, None, canvas, list_handle, &key(value), local).unwrap()
}
pub fn focused_key(world: &acacia_ecs::World, state: &MountedUIInstance) -> Option<UISelectionKey> {
    state
        .focused_node
        .and_then(|node| state.collection_focus_at(world, node))
        .map(|focus| focus.key)
}
