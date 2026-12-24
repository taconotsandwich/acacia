//! The collection surface of one mounted instance.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{UICollectionId, UICommandError};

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
    state.declarations.check_collection_changes(collection, changes)?;
    let mut records = records_of(state, collection)?.to_vec();
    for change in changes {
        apply_change(&mut records, change)?;
    }
    validate(world, state, collection, &records)?;
    Ok(commit(world, state, collection, records))
}

fn records_of(state: &MountedUIInstance, collection: UICollectionId) -> Result<&[UICollectionRecord], UICommandError> {
    state
        .collection_records(collection)
        .ok_or(UICommandError::UnknownCollection)
}

fn apply_change(records: &mut Vec<UICollectionRecord>, change: &UICollectionChange) -> Result<(), UICommandError> {
    match change {
        UICollectionChange::Insert { after, record } => {
            if position_of(records, &record.key).is_some() {
                return Err(UICommandError::DuplicateKey);
            }
            let at = place_after(records, after.as_ref(), record.parent.as_ref())?;
            records.insert(at, record.clone());
        }
        UICollectionChange::Update { key, fields } => {
            let at = require(records, key)?;
            for (field, value) in fields {
                match records[at].fields.iter_mut().find(|(known, _)| known == field) {
                    Some(slot) => slot.1 = value.clone(),
                    None => records[at].fields.push((*field, value.clone())),
                }
            }
        }
        UICollectionChange::Move { key, after } => {
            let from = require(records, key)?;
            let record = records.remove(from);
            let at = place_after(records, after.as_ref(), record.parent.as_ref())?;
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

/// The position behind the record `after` among the children of `parent`, or
/// the first position when `after` names none.
fn place_after(
    records: &[UICollectionRecord],
    after: Option<&UISelectionKey>,
    parent: Option<&UISelectionKey>,
) -> Result<usize, UICommandError> {
    let Some(after) = after else {
        return Ok(0);
    };
    let at = require(records, after)?;
    if records[at].parent.as_ref() != parent {
        return Err(UICommandError::MissingKey);
    }
    Ok(at + 1)
}

fn require(records: &[UICollectionRecord], key: &UISelectionKey) -> Result<usize, UICommandError> {
    position_of(records, key).ok_or(UICommandError::MissingKey)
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
    state.declarations.check_collection_records(collection, records)?;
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
            let key = crate::systems::controls::select::key(dom, option);
            if records.iter().any(|record| record.key == key) {
                return Err(UICommandError::DuplicateKey);
            }
        }
    }
    Ok(())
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
    if differs && let Some(mut collections) = world.get_component_mut::<UICanvasCollections>(state.canvas) {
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
