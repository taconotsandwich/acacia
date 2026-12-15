//! The collection surface of one mounted instance.
//!
//! A collection is a named list of keyed records the document projects through
//! an item template. Writing one is one transaction: the whole list the write
//! would leave behind is checked first -- every key unique, every field one the
//! document declares, every value the kind that field carries, and every field
//! the templates read answered -- and only then is any of it stored. A refused
//! write leaves the collection, the tree and every node's damage exactly as
//! they were.
//!
//! Storing and projecting happen in the same call, so a collection never holds
//! records the canvas is not showing.

use acacia_ui_api::{UICollectionFieldId, UICollectionId, UICommandError};
use acacia_ui_core::CompiledItemSource;

use crate::MountedUIInstance;
use crate::mounted::{UICollectionChange, UICollectionRecord, UISelectionKey};

/// What one collection currently holds, in projected order.
pub fn presentation_collection(
    state: &MountedUIInstance,
    collection: UICollectionId,
) -> Result<Vec<UICollectionRecord>, UICommandError> {
    records_of(state, collection).map(<[UICollectionRecord]>::to_vec)
}

/// Replace everything one collection holds, reporting whether anything changed.
pub fn replace_presentation_collection(
    state: &mut MountedUIInstance,
    collection: UICollectionId,
    records: Vec<UICollectionRecord>,
) -> Result<bool, UICommandError> {
    validate(state, collection, &records)?;
    Ok(commit(state, collection, records))
}

/// Apply `changes` to one collection as one transaction, reporting whether
/// anything changed.
///
/// The changes are folded in order onto what the collection holds, and a
/// change that names a record the fold does not have -- because it was never
/// there, or because an earlier change in the same batch removed it -- rejects
/// the batch rather than being skipped.
pub fn apply_presentation_collection_diff(
    state: &mut MountedUIInstance,
    collection: UICollectionId,
    changes: &[UICollectionChange],
) -> Result<bool, UICommandError> {
    let mut records = records_of(state, collection)?.to_vec();
    for change in changes {
        apply_change(&mut records, change)?;
    }
    validate(state, collection, &records).map_err(|_| UICommandError::TransactionRejected)?;
    Ok(commit(state, collection, records))
}

/// What the collection `collection` holds, or why it holds nothing.
fn records_of(state: &MountedUIInstance, collection: UICollectionId) -> Result<&[UICollectionRecord], UICommandError> {
    state
        .collection_records(collection)
        .ok_or(UICommandError::UnknownElement)
}

/// Fold one change into `records`, refusing one that names a record the fold
/// does not hold.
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

/// Where a record placed after `after` goes, refusing an `after` that names no
/// record.
fn place_after(records: &[UICollectionRecord], after: Option<&UISelectionKey>) -> Result<usize, UICommandError> {
    match after {
        Some(key) => require(records, key).map(|at| at + 1),
        None => Ok(0),
    }
}

/// Where `key` stands, refusing a key that names no record.
fn require(records: &[UICollectionRecord], key: &UISelectionKey) -> Result<usize, UICommandError> {
    position_of(records, key).ok_or(UICommandError::TransactionRejected)
}

/// Where `key` stands among `records`.
fn position_of(records: &[UICollectionRecord], key: &UISelectionKey) -> Option<usize> {
    records.iter().position(|record| record.key == *key)
}

/// Check that `records` may become what `collection` holds.
///
/// Every field is checked against what the document declared for it, and every
/// record against what the templates projecting this collection read, so a
/// record that would leave an element showing the record before it is refused
/// rather than projected.
pub fn validate(
    state: &MountedUIInstance,
    collection: UICollectionId,
    records: &[UICollectionRecord],
) -> Result<(), UICommandError> {
    if !state.declares_collection(collection) {
        return Err(UICommandError::UnknownElement);
    }
    let required = required_fields(state, collection);
    let mut other_select_keys = Vec::new();
    for (view_index, view) in state.collection_views.iter().enumerate() {
        if view.collection != collection {
            continue;
        }
        let Some(select) = crate::systems::controls::select::collection_owner(state.view(), view.element) else {
            continue;
        };
        let template_is_option = state
            .item_template(view.template)
            .and_then(|template| template.dom.nodes.get(template.dom.root as usize))
            .is_some_and(|node| node.tag == "option");
        if !template_is_option {
            continue;
        }
        let dom = state.view();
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

/// Every field the templates projecting `collection` read.
fn required_fields(state: &MountedUIInstance, collection: UICollectionId) -> Vec<UICollectionFieldId> {
    let mut fields = Vec::new();
    for view in state.collection_views_of(collection) {
        let Some(template) = state.item_template(view.template) else {
            continue;
        };
        for binding in &template.bindings {
            if let CompiledItemSource::Field(field) = binding.source
                && !fields.contains(&field)
            {
                fields.push(field);
            }
        }
    }
    fields
}

/// Store `records` and project them, reporting whether anything changed.
fn commit(state: &mut MountedUIInstance, collection: UICollectionId, records: Vec<UICollectionRecord>) -> bool {
    let previous = state.collection_records(collection).unwrap_or_default().to_vec();
    let mut selects: Vec<(u32, bool)> = Vec::new();
    let mut non_select_views: Vec<u32> = Vec::new();
    for view in state.collection_views_of(collection) {
        if let Some(select) = crate::systems::controls::select::collection_owner(state.view(), view.element) {
            if !selects.iter().any(|&(known, _)| known == select) {
                let had_enabled = crate::systems::controls::select::has_enabled_option(state.view(), select);
                selects.push((select, had_enabled));
            }
        } else {
            non_select_views.push(view.element);
        }
    }
    let selections: Vec<_> = non_select_views
        .into_iter()
        .map(|element| {
            let mut selection = state.selection_at(element).clone();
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
    state.remap_removed_focus(collection, &records);
    if !state.write_collection_records(collection, records) {
        return false;
    }
    state.project_collection(collection);
    for (select, had_enabled) in selects {
        crate::systems::controls::select::reconcile_options(state, select, had_enabled);
    }
    for (element, selection) in selections {
        if let Some(mut live) = state.live_node_mut(element) {
            live.set_selection(selection);
        }
    }
    true
}
