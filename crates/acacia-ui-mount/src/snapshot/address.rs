use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_core::compiled::CompiledNodeId;

use super::{UISnapshotError, invalid, model::Address};
use crate::MountedUIInstance;
use crate::components::{UIElement, UIText};
use crate::mounted::keyed_focus::CollectionFocus;

pub(super) fn compiled_id_of(world: &World, entity: Entity) -> Option<CompiledNodeId> {
    world
        .get::<UIElement>(entity)
        .and_then(|el| el.compiled_node)
        .or_else(|| world.get::<UIText>(entity).and_then(|text| text.compiled_node))
}

pub fn capture(world: &World, state: &MountedUIInstance, node: Entity) -> Option<Address> {
    if state.authored_nodes.contains(&node) {
        return compiled_id_of(world, node).map(Address::Authored);
    }
    let (view, item) = state.projected_item(node)?;
    let definition = &state.collection_views[view];
    let projection = state.collections.projection(view)?;
    let template = &state.item_templates[definition.template as usize];
    let (key, projected) = projection.mounted.get(item)?;
    let offset = projected.offset_of(node)? as usize;
    Some(Address::Item {
        view: compiled_id_of(world, definition.element)?,
        key: key.clone(),
        node: *template.compiled_nodes.get(offset)?,
    })
}

pub(super) fn require(world: &World, state: &MountedUIInstance, node: Entity) -> Result<Address, UISnapshotError> {
    capture(world, state, node).ok_or_else(|| invalid("snapshot references an unmounted node"))
}

pub fn authored(world: &World, state: &MountedUIInstance, id: CompiledNodeId) -> Result<Entity, UISnapshotError> {
    state
        .authored_nodes
        .iter()
        .copied()
        .find(|&entity| compiled_id_of(world, entity) == Some(id))
        .ok_or_else(|| invalid("snapshot names no authored node"))
}

pub fn resolve(world: &World, state: &MountedUIInstance, address: &Address) -> Result<Entity, UISnapshotError> {
    match address {
        Address::Authored(id) => authored(world, state, *id),
        Address::Item { view, key, node } => {
            let element = authored(world, state, *view)?;
            let index = state
                .collection_views
                .iter()
                .position(|view| view.element == element)
                .ok_or_else(|| invalid("snapshot names no collection view"))?;
            let projection = state.collections.projection(index).expect("compiled projection");
            let item = projection
                .item_of(key)
                .ok_or_else(|| invalid("snapshot record is not projected"))?;
            let template = &state.item_templates[state.collection_views[index].template as usize];
            let local = template
                .compiled_nodes
                .iter()
                .position(|id| id == node)
                .ok_or_else(|| invalid("snapshot node is outside its item template"))?;
            projection.mounted[item]
                .1
                .nodes
                .get(local)
                .copied()
                .ok_or_else(|| invalid("snapshot node is outside its projected item"))
        }
    }
}

pub(super) fn capture_logical_focus(
    world: &World,
    state: &MountedUIInstance,
    focus: &CollectionFocus,
) -> Result<Address, UISnapshotError> {
    let view = state
        .collection_views
        .get(focus.view)
        .ok_or_else(|| invalid("logical focus names no collection view"))?;
    let node = state.item_templates[view.template as usize]
        .compiled_nodes
        .get(focus.local as usize)
        .ok_or_else(|| invalid("logical focus names no template node"))?;
    let view_compiled =
        compiled_id_of(world, view.element).ok_or_else(|| invalid("logical focus names uncompiled collection view"))?;
    Ok(Address::Item {
        view: view_compiled,
        key: focus.key.clone(),
        node: *node,
    })
}

pub(super) fn restore_logical_focus(
    world: &World,
    state: &MountedUIInstance,
    focus: &Address,
) -> Result<CollectionFocus, UISnapshotError> {
    let Address::Item { view, key, node } = focus else {
        return Err(invalid("logical focus must name a keyed template node"));
    };
    let element = authored(world, state, *view)?;
    let index = state
        .collection_views
        .iter()
        .position(|view| view.element == element)
        .ok_or_else(|| invalid("logical focus names no collection view"))?;
    let view = &state.collection_views[index];
    if view.overscan.is_none()
        || !state
            .collection_records(view.collection)
            .unwrap_or_default()
            .iter()
            .any(|record| &record.key == key)
    {
        return Err(invalid("logical focus names no virtual collection record"));
    }
    let local = state.item_templates[view.template as usize]
        .compiled_nodes
        .iter()
        .position(|id| id == node)
        .ok_or_else(|| invalid("logical focus names no template node"))?;
    Ok(CollectionFocus {
        view: index,
        key: key.clone(),
        local: local as u32,
    })
}
