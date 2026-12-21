//! The collection surface of one mounted instance.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{UICollectionFieldId, UICollectionId, UICommandError};
use acacia_ui_core::node_document::UIItemSource;

use crate::MountedUIInstance;
use crate::components::{UICanvasCollections, UIElement};
use crate::ecs_dom::UIWorldViews;
use crate::mounted::{UICollectionChange, UICollectionRecord, UISelectionKey};

pub fn presentation_collection(
    state: &MountedUIInstance,
    collection: UICollectionId,
) -> Result<Vec<UICollectionRecord>, UICommandError> {
    records_of(state, collection).map(<[UICollectionRecord]>::to_vec)
}

pub fn replace_presentation_collection(
    world: &mut World,
    state: &mut MountedUIInstance,
    collection: UICollectionId,
    records: Vec<UICollectionRecord>,
) -> Result<bool, UICommandError> {
    validate(world, state, collection, &records)?;
    Ok(commit(world, state, collection, records))
}

pub fn apply_presentation_collection_diff(
    world: &mut World,
    state: &mut MountedUIInstance,
    collection: UICollectionId,
    changes: &[UICollectionChange],
) -> Result<bool, UICommandError> {
    let mut records = records_of(state, collection)?.to_vec();
    for change in changes {
        apply_change(&mut records, change)?;
    }
    validate(world, state, collection, &records).map_err(|_| UICommandError::TransactionRejected)?;
    Ok(commit(world, state, collection, records))
}

fn records_of(state: &MountedUIInstance, collection: UICollectionId) -> Result<&[UICollectionRecord], UICommandError> {
    state
        .collection_records(collection)
        .ok_or(UICommandError::UnknownElement)
}

fn apply_change(records: &mut Vec<UICollectionRecord>, change: &UICollectionChange) -> Result<(), UICommandError> {
    match change {
        UICollectionChange::Insert { after, record } => {
            if position_of(records, &record.key).is_some() {
                return Err(UICommandError::TransactionRejected);
            }
            let at = place_after(records, after.as_ref())?;
            if after.is_some() && records[at - 1].parent != record.parent {
                return Err(UICommandError::TransactionRejected);
            }
            records.insert(at, record.clone());
        }
        UICollectionChange::Update { key, fields } => {
            let at = require(records, key)?;
            if duplicate_fields(fields) {
                return Err(UICommandError::TransactionRejected);
            }
            for (field, value) in fields {
                match records[at].fields.iter_mut().find(|(known, _)| known == field) {
                    Some(slot) => slot.1 = value.clone(),
                    None => records[at].fields.push((*field, value.clone())),
                }
            }
        }
        UICollectionChange::Move { key, after } => {
            if after.as_ref() == Some(key) {
                return Err(UICommandError::TransactionRejected);
            }
            let from = require(records, key)?;
            let record = records.remove(from);
            let at = place_after(records, after.as_ref())?;
            if after.is_some() && records[at - 1].parent != record.parent {
                return Err(UICommandError::TransactionRejected);
            }
            records.insert(at, record);
        }
        UICollectionChange::Remove { key } => {
            let at = require(records, key)?;
            records.remove(at);
        }
        UICollectionChange::Clear => records.clear(),
    }
    Ok(())
}

fn place_after(records: &[UICollectionRecord], after: Option<&UISelectionKey>) -> Result<usize, UICommandError> {
    match after {
        Some(key) => require(records, key).map(|at| at + 1),
        None => Ok(0),
    }
}

fn require(records: &[UICollectionRecord], key: &UISelectionKey) -> Result<usize, UICommandError> {
    position_of(records, key).ok_or(UICommandError::TransactionRejected)
}

fn position_of(records: &[UICollectionRecord], key: &UISelectionKey) -> Option<usize> {
    records.iter().position(|record| record.key == *key)
}

pub fn validate(
    world: &World,
    state: &MountedUIInstance,
    collection: UICollectionId,
    records: &[UICollectionRecord],
) -> Result<(), UICommandError> {
    if !state.declares_collection(collection) {
        return Err(UICommandError::UnknownElement);
    }
    let required = required_fields(state, collection);
    let mut other_select_keys = Vec::new();
    let views = UIWorldViews::new(world);
    let dom = views.tree(state);
    for (view_index, view) in state.collection_views.iter().enumerate() {
        if view.collection != collection {
            continue;
        }
        let Some(select) = crate::systems::controls::select::collection_owner(dom, view.element) else {
            continue;
        };
        let template_is_option = state
            .item_template(view.template)
            .and_then(|template| world.get::<UIElement>(template.root))
            .is_some_and(|node| node.tag == "option");
        if !template_is_option {
            continue;
        }
        for option in crate::systems::controls::select::options(dom, select) {
            if state.projected_item(option).map(|(owner_view, _)| owner_view) == Some(view_index) {
                continue;
            }
            other_select_keys.push(crate::systems::controls::select::key(dom, option));
        }
    }
    for (position, record) in records.iter().enumerate() {
        let mut parent = record.parent.as_ref();
        let mut depth = 0;
        while let Some(key) = parent {
            if key == &record.key || depth >= records.len() {
                return Err(UICommandError::TransactionRejected);
            }
            let ancestor = records
                .iter()
                .find(|record| &record.key == key)
                .ok_or(UICommandError::TransactionRejected)?;
            parent = ancestor.parent.as_ref();
            depth += 1;
        }
        if other_select_keys.contains(&record.key) {
            return Err(UICommandError::TransactionRejected);
        }
        if position_of(&records[position + 1..], &record.key).is_some() {
            return Err(UICommandError::TransactionRejected);
        }
        if duplicate_fields(&record.fields) {
            return Err(UICommandError::TransactionRejected);
        }
        for (field, value) in &record.fields {
            let declared = state.collection_field(*field).ok_or(UICommandError::WrongValueKind)?;
            if value.kind() != Some(declared.kind) {
                return Err(UICommandError::WrongValueKind);
            }
            if let Some(refusal) = value.unwritable() {
                return Err(refusal);
            }
        }
        if required.iter().any(|field| record.field(*field).is_none()) {
            return Err(UICommandError::WrongValueKind);
        }
    }
    Ok(())
}

fn duplicate_fields(fields: &[(UICollectionFieldId, super::UIBindingValue)]) -> bool {
    fields
        .iter()
        .enumerate()
        .any(|(index, (field, _))| fields[index + 1..].iter().any(|(other, _)| other == field))
}

fn required_fields(state: &MountedUIInstance, collection: UICollectionId) -> Vec<UICollectionFieldId> {
    let mut fields = Vec::new();
    for view in state.collection_views_of(collection) {
        let Some(template) = state.item_template(view.template) else {
            continue;
        };
        for binding in &template.bindings {
            if let UIItemSource::Field(field) = binding.source
                && !fields.contains(&field)
            {
                fields.push(field);
            }
        }
    }
    fields
}

fn commit(
    world: &mut World,
    state: &mut MountedUIInstance,
    collection: UICollectionId,
    records: Vec<UICollectionRecord>,
) -> bool {
    let differs = world
        .get::<UICanvasCollections>(state.canvas)
        .is_some_and(|collections| {
            collections
                .records(collection)
                .is_some_and(|current| current != records.as_slice())
        });
    if differs && let Some(collections) = world.get_component_mut::<UICanvasCollections>(state.canvas) {
        collections.set_records(collection, records.clone());
    }
    apply_validated_records(world, state, collection, records)
}

/// Apply validated collection records by reconciling item subtrees via
/// template cloning and updating dependent select options and selection state.
pub(crate) fn apply_validated_records(
    world: &mut World,
    state: &mut MountedUIInstance,
    collection: UICollectionId,
    records: Vec<UICollectionRecord>,
) -> bool {
    let previous = state.collection_records(collection).unwrap_or_default().to_vec();
    let mut selects: Vec<(Entity, bool)> = Vec::new();
    let mut non_select_views: Vec<Entity> = Vec::new();
    {
        let views = UIWorldViews::new(world);
        let dom = views.tree(state);
        for view in state.collection_views_of(collection) {
            if let Some(select) = crate::systems::controls::select::collection_owner(dom, view.element) {
                if !selects.iter().any(|&(known, _)| known == select) {
                    let had_enabled = crate::systems::controls::select::has_enabled_option(dom, select);
                    selects.push((select, had_enabled));
                }
            } else {
                non_select_views.push(view.element);
            }
        }
    }
    let selections: Vec<_> = non_select_views
        .into_iter()
        .map(|element| {
            let mut selection = state.selection_at(world, element);
            selection
                .keys
                .retain(|key| records.iter().any(|record| &record.key == key));
            if state.keyed_view(element).is_some() {
                selection.index = None;
                return (element, selection);
            }
            selection.index = selection
                .index
                .and_then(|index| previous.get(index as usize))
                .and_then(|selected| records.iter().position(|record| record.key == selected.key))
                .map(|index| index as i64);
            (element, selection)
        })
        .collect();
    state.remap_removed_focus(world, collection, &records);
    if !state.write_collection_records(collection, records) {
        return false;
    }
    state.project_collection(world, collection);
    for (select, had_enabled) in selects {
        crate::systems::controls::select::reconcile_options(world, state, select, had_enabled);
    }
    for (element, selection) in selections {
        state.set_selection_slot(world, element, selection);
    }
    true
}
