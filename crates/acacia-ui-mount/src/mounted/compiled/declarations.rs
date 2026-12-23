//! What a mounted document declares for scripts to write, and what a write is
//! refused for by those declarations alone.
//!
//! A mount never changes its declarations, so a refusal found here holds
//! whenever the write runs. Code that queues a write checks it against the
//! same table the write itself does.

use std::collections::HashMap;

use acacia_ui_api::{UIBindingId, UICollectionFieldId, UICollectionId, UICommandError};
use acacia_ui_core::node_document::{UIBindingKind, UIItemSource, UINodeDocument};

use super::collection::{UICollectionField, UICollectionView, UIItemTemplate};
use crate::mounted::collection::{UICollectionChange, UICollectionRecord};
use crate::presentation::UIBindingValue;

/// One named binding slot a mounted document declares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UIBindingSlot {
    /// The identity derived from the slot's name.
    pub id: UIBindingId,
    /// The authored binding name.
    pub name: String,
    /// The kind of value the slot carries.
    pub kind: UIBindingKind,
}

/// One collection a mounted document projects.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UIDeclaredCollection {
    /// The identity the collection's name derives.
    pub id: UICollectionId,
    /// The fields its templates read, which every record carries.
    pub fields: Vec<UICollectionFieldId>,
}

/// Everything a mounted document declares for scripts to write.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UIDeclarations {
    pub binding_slots: Vec<UIBindingSlot>,
    pub collections: Vec<UIDeclaredCollection>,
    /// Every record field the templates read, in the order first read.
    pub collection_fields: Vec<UICollectionField>,
}

impl UIDeclarations {
    pub(super) fn of(document: &UINodeDocument, views: &[UICollectionView], templates: &[UIItemTemplate]) -> Self {
        let mut collections: Vec<UIDeclaredCollection> = Vec::new();
        for view in views {
            let at = collections
                .iter()
                .position(|known| known.id == view.collection)
                .unwrap_or_else(|| {
                    collections.push(UIDeclaredCollection {
                        id: view.collection,
                        fields: Vec::new(),
                    });
                    collections.len() - 1
                });
            let fields = &mut collections[at].fields;
            let bindings = templates.get(view.template as usize).map(|template| &template.bindings);
            for binding in bindings.into_iter().flatten() {
                if let UIItemSource::Field(field) = binding.source
                    && !fields.contains(&field)
                {
                    fields.push(field);
                }
            }
        }
        Self {
            binding_slots: document
                .binding_slots
                .iter()
                .map(|slot| UIBindingSlot {
                    id: slot.id,
                    name: slot.name.clone(),
                    kind: slot.kind,
                })
                .collect(),
            collections,
            collection_fields: document
                .collection_fields
                .iter()
                .map(|field| UICollectionField {
                    id: field.id,
                    name: field.name.clone(),
                    kind: field.kind,
                })
                .collect(),
        }
    }

    /// The binding slot `id` names, and where it stands in the slot table.
    pub fn binding_slot(&self, id: UIBindingId) -> Option<(u32, &UIBindingSlot)> {
        let index = self.binding_slots.iter().position(|slot| slot.id == id)?;
        Some((index as u32, &self.binding_slots[index]))
    }

    /// The slot `id` names, or why `value` cannot be written to it.
    pub fn check_binding(&self, id: UIBindingId, value: &UIBindingValue) -> Result<u32, UICommandError> {
        let (slot, declared) = self.binding_slot(id).ok_or(UICommandError::UnknownBinding)?;
        value.check_as(declared.kind)?;
        Ok(slot)
    }

    /// Whether `records` can become everything `collection` holds.
    pub fn check_collection_records(
        &self,
        collection: UICollectionId,
        records: &[UICollectionRecord],
    ) -> Result<(), UICommandError> {
        let declared = self.collection(collection)?;
        let mut positions = HashMap::with_capacity(records.len());
        for (position, record) in records.iter().enumerate() {
            if positions.insert(&record.key, position).is_some() {
                return Err(UICommandError::DuplicateKey);
            }
        }
        for record in records {
            let mut parent = record.parent.as_ref();
            let mut depth = 0;
            while let Some(key) = parent {
                if *key == record.key || depth >= records.len() {
                    return Err(UICommandError::ParentCycle);
                }
                let ancestor = *positions.get(key).ok_or(UICommandError::MissingKey)?;
                parent = records[ancestor].parent.as_ref();
                depth += 1;
            }
            self.check_fields(&record.fields)?;
            if declared.fields.iter().any(|field| record.field(*field).is_none()) {
                return Err(UICommandError::WrongValueKind);
            }
        }
        Ok(())
    }

    /// Whether `changes` name `collection` and its fields as declared. Which
    /// keys they may name depends on the records the collection holds.
    pub fn check_collection_changes(
        &self,
        collection: UICollectionId,
        changes: &[UICollectionChange],
    ) -> Result<(), UICommandError> {
        self.collection(collection)?;
        for change in changes {
            match change {
                UICollectionChange::Insert { record, .. } => self.check_fields(&record.fields)?,
                UICollectionChange::Update { fields, .. } => self.check_fields(fields)?,
                UICollectionChange::Move { .. } | UICollectionChange::Remove { .. } | UICollectionChange::Clear => {}
            }
        }
        Ok(())
    }

    fn collection(&self, id: UICollectionId) -> Result<&UIDeclaredCollection, UICommandError> {
        self.collections
            .iter()
            .find(|declared| declared.id == id)
            .ok_or(UICommandError::UnknownCollection)
    }

    fn check_fields(&self, fields: &[(UICollectionFieldId, UIBindingValue)]) -> Result<(), UICommandError> {
        for (index, (field, value)) in fields.iter().enumerate() {
            let declared = self
                .collection_fields
                .iter()
                .find(|declared| declared.id == *field)
                .ok_or(UICommandError::UnknownField)?;
            if fields[..index].iter().any(|(known, _)| known == field) {
                return Err(UICommandError::DuplicateKey);
            }
            value.check_as(declared.kind)?;
        }
        Ok(())
    }
}
