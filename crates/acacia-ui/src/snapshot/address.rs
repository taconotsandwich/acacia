use crate::mounted::keyed_focus::CollectionFocus;
use crate::MountedUiInstance;
use acacia_ui_core::compiled::CompiledNodeId;

use super::{invalid, model::Address, UiSnapshotError};

pub(super) fn capture(state: &MountedUiInstance, node: u32) -> Option<Address> {
    if let Some(compiled) = state.compiled_nodes.get(node as usize) {
        return Some(Address::Authored(*compiled));
    }
    let (view, item) = state.projected_item(node)?;
    let definition = &state.collection_views[view];
    let projection = state.collections.projection(view)?;
    let template = &state.item_templates[definition.template as usize];
    let (key, _) = projection.mounted.iter().find(|(_, slot)| *slot == item)?;
    Some(Address::Item {
        view: state.compiled_nodes[definition.element as usize],
        key: key.clone(),
        node: *template
            .compiled_nodes
            .get((node - projection.items[item].root) as usize)?,
    })
}

pub(super) fn require(state: &MountedUiInstance, node: u32) -> Result<Address, UiSnapshotError> {
    capture(state, node).ok_or_else(|| invalid("snapshot references an unmounted node"))
}

pub(super) fn authored(
    state: &MountedUiInstance,
    id: CompiledNodeId,
) -> Result<u32, UiSnapshotError> {
    state
        .compiled_nodes
        .iter()
        .position(|compiled| *compiled == id)
        .map(|node| node as u32)
        .ok_or_else(|| invalid("snapshot names no authored node"))
}

pub(super) fn resolve(
    state: &MountedUiInstance,
    address: &Address,
) -> Result<u32, UiSnapshotError> {
    match address {
        Address::Authored(id) => authored(state, *id),
        Address::Item { view, key, node } => {
            let element = authored(state, *view)?;
            let index = state
                .collection_views
                .iter()
                .position(|view| view.element == element)
                .ok_or_else(|| invalid("snapshot names no collection view"))?;
            let projection = state
                .collections
                .projection(index)
                .expect("compiled projection");
            let item = projection
                .item_of(key)
                .ok_or_else(|| invalid("snapshot record is not projected"))?;
            let template = &state.item_templates[state.collection_views[index].template as usize];
            let local = template
                .compiled_nodes
                .iter()
                .position(|id| id == node)
                .ok_or_else(|| invalid("snapshot node is outside its item template"))?;
            Ok(projection.items[item].root + local as u32)
        }
    }
}

pub(super) fn capture_logical_focus(
    state: &MountedUiInstance,
    focus: &CollectionFocus,
) -> Result<Address, UiSnapshotError> {
    let view = state
        .collection_views
        .get(focus.view)
        .ok_or_else(|| invalid("logical focus names no collection view"))?;
    let node = state.item_templates[view.template as usize]
        .compiled_nodes
        .get(focus.local as usize)
        .ok_or_else(|| invalid("logical focus names no template node"))?;
    Ok(Address::Item {
        view: state.compiled_nodes[view.element as usize],
        key: focus.key.clone(),
        node: *node,
    })
}

pub(super) fn restore_logical_focus(
    state: &MountedUiInstance,
    focus: &Address,
) -> Result<CollectionFocus, UiSnapshotError> {
    let Address::Item { view, key, node } = focus else {
        return Err(invalid("logical focus must name a keyed template node"));
    };
    let element = authored(state, *view)?;
    let index = state
        .collection_views
        .iter()
        .position(|view| view.element == element)
        .ok_or_else(|| invalid("logical focus names no collection view"))?;
    let view = &state.collection_views[index];
    if view.layout.is_none()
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
