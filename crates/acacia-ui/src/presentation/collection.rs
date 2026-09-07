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

use acacia_ui_api::{UiCollectionFieldId, UiCollectionId, UiCommandError};
use acacia_ui_core::CompiledItemSource;

use crate::mounted::{UiCollectionChange, UiCollectionRecord, UiSelectionKey};
use crate::MountedUiInstance;

/// What one collection currently holds, in projected order.
pub fn presentation_collection(
    state: &MountedUiInstance,
    collection: UiCollectionId,
) -> Result<Vec<UiCollectionRecord>, UiCommandError> {
    records_of(state, collection).map(<[UiCollectionRecord]>::to_vec)
}

/// Replace everything one collection holds, reporting whether anything changed.
pub fn replace_presentation_collection(
    state: &mut MountedUiInstance,
    collection: UiCollectionId,
    records: Vec<UiCollectionRecord>,
) -> Result<bool, UiCommandError> {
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
    state: &mut MountedUiInstance,
    collection: UiCollectionId,
    changes: &[UiCollectionChange],
) -> Result<bool, UiCommandError> {
    let mut records = records_of(state, collection)?.to_vec();
    for change in changes {
        apply_change(&mut records, change)?;
    }
    validate(state, collection, &records).map_err(|_| UiCommandError::TransactionRejected)?;
    Ok(commit(state, collection, records))
}

/// What the collection `collection` holds, or why it holds nothing.
fn records_of(
    state: &MountedUiInstance,
    collection: UiCollectionId,
) -> Result<&[UiCollectionRecord], UiCommandError> {
    state
        .collection_records(collection)
        .ok_or(UiCommandError::UnknownElement)
}

/// Fold one change into `records`, refusing one that names a record the fold
/// does not hold.
fn apply_change(
    records: &mut Vec<UiCollectionRecord>,
    change: &UiCollectionChange,
) -> Result<(), UiCommandError> {
    match change {
        UiCollectionChange::Insert { after, record } => {
            if position_of(records, &record.key).is_some() {
                return Err(UiCommandError::TransactionRejected);
            }
            let at = place_after(records, after.as_ref())?;
            if after.is_some() && records[at - 1].parent != record.parent {
                return Err(UiCommandError::TransactionRejected);
            }
            records.insert(at, record.clone());
        }
        UiCollectionChange::Update { key, fields } => {
            let at = require(records, key)?;
            if duplicate_fields(fields) {
                return Err(UiCommandError::TransactionRejected);
            }
            for (field, value) in fields {
                match records[at]
                    .fields
                    .iter_mut()
                    .find(|(known, _)| known == field)
                {
                    Some(slot) => slot.1 = value.clone(),
                    None => records[at].fields.push((*field, value.clone())),
                }
            }
        }
        UiCollectionChange::Move { key, after } => {
            if after.as_ref() == Some(key) {
                return Err(UiCommandError::TransactionRejected);
            }
            let from = require(records, key)?;
            let record = records.remove(from);
            let at = place_after(records, after.as_ref())?;
            if after.is_some() && records[at - 1].parent != record.parent {
                return Err(UiCommandError::TransactionRejected);
            }
            records.insert(at, record);
        }
        UiCollectionChange::Remove { key } => {
            let at = require(records, key)?;
            records.remove(at);
        }
        UiCollectionChange::Clear => records.clear(),
    }
    Ok(())
}

/// Where a record placed after `after` goes, refusing an `after` that names no
/// record.
fn place_after(
    records: &[UiCollectionRecord],
    after: Option<&UiSelectionKey>,
) -> Result<usize, UiCommandError> {
    match after {
        Some(key) => require(records, key).map(|at| at + 1),
        None => Ok(0),
    }
}

/// Where `key` stands, refusing a key that names no record.
fn require(records: &[UiCollectionRecord], key: &UiSelectionKey) -> Result<usize, UiCommandError> {
    position_of(records, key).ok_or(UiCommandError::TransactionRejected)
}

/// Where `key` stands among `records`.
fn position_of(records: &[UiCollectionRecord], key: &UiSelectionKey) -> Option<usize> {
    records.iter().position(|record| record.key == *key)
}

/// Check that `records` may become what `collection` holds.
///
/// Every field is checked against what the document declared for it, and every
/// record against what the templates projecting this collection read, so a
/// record that would leave an element showing the record before it is refused
/// rather than projected.
fn validate(
    state: &MountedUiInstance,
    collection: UiCollectionId,
    records: &[UiCollectionRecord],
) -> Result<(), UiCommandError> {
    if !state.document.declares_collection(collection) {
        return Err(UiCommandError::UnknownElement);
    }
    let required = required_fields(state, collection);
    let static_keys: Vec<_> = state
        .document
        .collection_views_of(collection)
        .filter(|view| {
            crate::systems::controls::select::popup_owner(state.view(), view.element).is_some()
        })
        .flat_map(|view| &state.document.dom.nodes[view.element as usize].children)
        .filter(|&&option| state.view().node(option).tag == "option")
        .map(|&option| crate::systems::controls::select::key(state.view(), option))
        .collect();
    for (position, record) in records.iter().enumerate() {
        let mut parent = record.parent.as_ref();
        let mut depth = 0;
        while let Some(key) = parent {
            if key == &record.key || depth >= records.len() {
                return Err(UiCommandError::TransactionRejected);
            }
            let ancestor = records
                .iter()
                .find(|record| &record.key == key)
                .ok_or(UiCommandError::TransactionRejected)?;
            parent = ancestor.parent.as_ref();
            depth += 1;
        }
        if static_keys.contains(&record.key) {
            return Err(UiCommandError::TransactionRejected);
        }
        if position_of(&records[position + 1..], &record.key).is_some() {
            return Err(UiCommandError::TransactionRejected);
        }
        if duplicate_fields(&record.fields) {
            return Err(UiCommandError::TransactionRejected);
        }
        for (field, value) in &record.fields {
            let declared = state
                .document
                .collection_field(*field)
                .ok_or(UiCommandError::WrongValueKind)?;
            if value.kind() != declared.kind {
                return Err(UiCommandError::WrongValueKind);
            }
            if let Some(refusal) = value.unwritable() {
                return Err(refusal);
            }
        }
        if required.iter().any(|field| record.field(*field).is_none()) {
            return Err(UiCommandError::WrongValueKind);
        }
    }
    Ok(())
}

fn duplicate_fields(fields: &[(UiCollectionFieldId, super::UiBindingValue)]) -> bool {
    fields
        .iter()
        .enumerate()
        .any(|(index, (field, _))| fields[index + 1..].iter().any(|(other, _)| other == field))
}

/// Every field the templates projecting `collection` read.
fn required_fields(
    state: &MountedUiInstance,
    collection: UiCollectionId,
) -> Vec<UiCollectionFieldId> {
    let mut fields = Vec::new();
    for view in state.document.collection_views_of(collection) {
        let Some(template) = state.document.item_template(view.template) else {
            continue;
        };
        for binding in &template.bindings {
            if let CompiledItemSource::Field(field) = binding.source {
                if !fields.contains(&field) {
                    fields.push(field);
                }
            }
        }
    }
    fields
}

/// Store `records` and project them, reporting whether anything changed.
fn commit(
    state: &mut MountedUiInstance,
    collection: UiCollectionId,
    records: Vec<UiCollectionRecord>,
) -> bool {
    let previous = state
        .collection_records(collection)
        .unwrap_or_default()
        .to_vec();
    let views: Vec<_> = state
        .document
        .collection_views_of(collection)
        .map(|view| {
            crate::systems::controls::select::popup_owner(state.view(), view.element)
                .unwrap_or(view.element)
        })
        .collect();
    let selections: Vec<_> = views
        .into_iter()
        .map(|element| {
            let mut selection = state.selection_at(element).clone();
            if let Some(popup) = crate::systems::controls::select::popup(state.view(), element) {
                let static_keys: Vec<_> = state.document.dom.nodes[popup as usize]
                    .children
                    .iter()
                    .copied()
                    .filter(|&option| state.view().node(option).tag == "option")
                    .map(|option| crate::systems::controls::select::key(state.view(), option))
                    .collect();
                selection.keys.retain(|key| {
                    static_keys.contains(key) || records.iter().any(|record| &record.key == key)
                });
                selection.index = None;
                return (element, selection);
            }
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
    for (element, selection) in selections {
        state.set_selection_at(element, selection);
        if crate::systems::controls::select::is_select(state.view(), element) {
            state.mark_dirty(element, acacia_ui_layout::DirtyFlags::LAYOUT_DIRTY);
        }
    }
    true
}
