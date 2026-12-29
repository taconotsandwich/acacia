//! What a reload of the scripts does to their references: which schema may
//! follow another, and how the tables move from one to the next.

use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::IncludeInactive;
use acacia_ecs::world::World;

use crate::field_map::SerializedTypeOwnerKind;

use super::schema_types::{ReferenceBindingKey, ReferenceSchema};
use super::table_tail::ReferenceTableError;
use super::table_types::ScriptReferenceTable;

impl ReferenceSchema {
    /// Whether all that this schema and `next` share is the same in both. A
    /// schema lists a reference type only while a script has a field for it, so
    /// what one of them lacks came or went with a script.
    pub(crate) fn agrees_with(&self, next: &Self) -> bool {
        self.build_error.is_none()
            && next.build_error.is_none()
            && self.reference_layouts.iter().all(|(type_id, layout)| {
                next.reference_layouts
                    .get(type_id)
                    .is_none_or(|reloaded| reloaded == layout)
            })
            && self.contracts.iter().all(|contract| {
                next.contracts
                    .iter()
                    .find(|reloaded| reloaded.declared_type == contract.declared_type)
                    .is_none_or(|reloaded| reloaded == contract)
            })
            && self.binds_as(next)
            && next.binds_as(self)
    }

    /// Whether `other` binds each field here to the same contract, for the
    /// owners that both know. A script whose layout changed gets new storage
    /// on attach, so its bindings do not count.
    fn binds_as(&self, other: &Self) -> bool {
        self.bindings.iter().all(|(key, contract)| {
            let Some(other_layout) = other.owner_layouts.get(&(key.owner_kind, key.owner_type_id)) else {
                return true;
            };
            if key.owner_kind == SerializedTypeOwnerKind::Script
                && self
                    .owner_layouts
                    .get(&(key.owner_kind, key.owner_type_id))
                    .is_some_and(|layout| layout.layout_fingerprint != other_layout.layout_fingerprint)
            {
                return true;
            }
            other
                .bindings
                .get(key)
                .is_some_and(|bound| self.contracts.get(*contract) == other.contracts.get(*bound))
        })
    }

    /// This schema with the reference types only `previous` has.
    fn keeping_types_of(&self, previous: &Self) -> Self {
        let mut kept = self.clone();
        for (type_id, layout) in &previous.reference_layouts {
            if !self.reference_layouts.contains_key(type_id) {
                kept.reference_layouts.insert(*type_id, layout.clone());
                kept.owner_layouts.insert(
                    (SerializedTypeOwnerKind::Reference, *type_id),
                    layout.field_blob.clone(),
                );
            }
        }
        let went = |key: &ReferenceBindingKey| {
            key.owner_kind == SerializedTypeOwnerKind::Reference
                && !self.reference_layouts.contains_key(&key.owner_type_id)
        };
        for (previous_id, contract) in previous.contracts.iter().enumerate() {
            let bound = previous
                .bindings
                .iter()
                .filter(|(key, id)| **id == previous_id && went(key))
                .map(|(key, _)| key.clone())
                .collect::<Vec<_>>();
            if bound.is_empty() {
                continue;
            }
            let known = kept
                .contracts
                .iter()
                .position(|known| known.declared_type == contract.declared_type);
            let id = known.unwrap_or_else(|| {
                kept.contracts.push(contract.clone());
                kept.contracts.len() - 1
            });
            kept.bindings.extend(bound.into_iter().map(|key| (key, id)));
        }
        kept
    }

    /// The schema for a table that has `previous` when a reload brings
    /// `schema`: a script that waits for its type keeps its rows, and their
    /// types may have gone with it.
    fn after_reload(previous: &Arc<Self>, schema: &Arc<Self>) -> Arc<Self> {
        let next = if previous
            .reference_layouts
            .keys()
            .all(|type_id| schema.reference_layouts.contains_key(type_id))
        {
            Arc::clone(schema)
        } else {
            Arc::new(schema.keeping_types_of(previous))
        };
        if next == *previous { Arc::clone(previous) } else { next }
    }
}

impl ScriptReferenceTable {
    fn under_schema(&self, schema: Arc<ReferenceSchema>) -> Result<Self, ReferenceTableError> {
        let mut table = self.snapshot();
        for entry in table.entries.values_mut() {
            let layout = schema
                .reference_layout_id(entry.concrete_type_id)
                .ok_or(ReferenceTableError::UnknownConcreteType(entry.concrete_type_id))?;
            if layout != entry.layout_id {
                let full_name = schema
                    .reference_type_name(entry.concrete_type_id)
                    .unwrap_or("")
                    .to_owned();
                return Err(ReferenceTableError::ReferenceLayoutChanged {
                    concrete_type_id: entry.concrete_type_id,
                    full_name,
                    previous: entry.layout_id,
                    next: layout,
                });
            }
            entry.links = schema.validate_owner_payload(
                SerializedTypeOwnerKind::Reference,
                entry.concrete_type_id,
                &entry.payload,
            )?;
        }
        table.schema = schema;
        table.validate_graph()?;
        Ok(table)
    }

    /// The tables of `world` that change when a reload brings `schema`, as they
    /// are under it. A row whose type has another layout there is refused: its
    /// bytes would be read as something else.
    pub fn after_reload(
        world: &World,
        schema: &Arc<ReferenceSchema>,
    ) -> Result<Vec<(Entity, Self)>, ReferenceTableError> {
        let mut schemas = Vec::<(Arc<ReferenceSchema>, Arc<ReferenceSchema>)>::new();
        let mut tables = Ok(Vec::new());
        world.for_each_component::<Self>(IncludeInactive, |entity, table| {
            let Ok(changed) = &mut tables else {
                return;
            };
            let known = schemas
                .iter()
                .find(|(previous, _)| Arc::ptr_eq(previous, &table.schema))
                .map(|(_, next)| Arc::clone(next));
            let next = known.unwrap_or_else(|| {
                let next = ReferenceSchema::after_reload(&table.schema, schema);
                schemas.push((Arc::clone(&table.schema), Arc::clone(&next)));
                next
            });
            if Arc::ptr_eq(&next, &table.schema) {
                return;
            }
            match table.under_schema(next) {
                Ok(table) => changed.push((entity, table)),
                Err(error) => tables = Err(error),
            }
        });
        tables
    }
}
