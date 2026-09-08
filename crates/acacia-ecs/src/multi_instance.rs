use acacia_core::__private::collections::HashMap;
use acacia_core::__private::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use alloc::vec::Vec;

use acacia_core::{ComponentTypeId, Entity};

use crate::column::{ByteColumn, ColumnRegistration, ComponentColumn, OwnedColumn, TypedColumn};
use crate::owned_value::OwnedValue;

/// Side-table storage for extra instances of multi-instance engine components.
///
/// The first instance of a component is always stored in the archetype table
/// (via normal `add_component`), so existing `Query<&T>` and `get_component`
/// work unchanged. Extra instances (2nd, 3rd, ...) are stored here in
/// separate contiguous columns, avoiding archetype fragmentation.
#[derive(Default)]
pub struct MultiInstanceMap {
    /// (entity, base ComponentTypeId) -> column of extra instances.
    storage: HashMap<(Entity, ComponentTypeId), OwnedColumn>,
    /// Per-entity index: entity -> set of base ComponentTypeIds with extras.
    /// Avoids O(N) key scan on despawn.
    entity_index: HashMap<Entity, Vec<ComponentTypeId>>,
    /// Base component id -> safe constructor and optional clone operation.
    registered: HashMap<ComponentTypeId, ColumnRegistration>,
}

impl MultiInstanceMap {
    pub fn new() -> Self {
        Self {
            storage: HashMap::new(),
            entity_index: HashMap::new(),
            registered: HashMap::new(),
        }
    }

    /// Register a component type for multi-instance use. Must be called before
    /// inserting extras for that type. Safe to call multiple times (idempotent).
    pub(crate) fn register(&mut self, base_id: ComponentTypeId, registration: ColumnRegistration) {
        if let Some(existing) = self.registered.get(&base_id) {
            assert!(
                existing.matches(&registration),
                "multi-instance component changed column kind"
            );
            return;
        }
        self.registered.insert(base_id, registration);
    }

    pub fn push_extra_typed<T: Send + Sync + 'static>(
        &mut self,
        entity: Entity,
        base_id: ComponentTypeId,
        value: T,
    ) -> usize {
        let registration = self
            .registered
            .get(&base_id)
            .expect("multi-instance type not registered");
        assert!(
            registration.matches(&ColumnRegistration::typed::<T>()),
            "multi-instance component registration does not match value type"
        );

        let column = self
            .storage
            .entry((entity, base_id))
            .or_insert_with(|| registration.create(base_id));
        column.push_typed(value);
        let bases = self.entity_index.entry(entity).or_default();
        if !bases.contains(&base_id) {
            bases.push(base_id);
        }
        column.len() - 1
    }

    /// Push an owned erased extra for `entity`/`base_id`. Returns the extra
    /// index (0-based among extras, i.e. the 2nd overall instance is extra 0).
    pub(crate) fn push_extra_erased(
        &mut self,
        entity: Entity,
        base_id: ComponentTypeId,
        value: OwnedValue,
    ) -> usize {
        let registration = self
            .registered
            .get(&base_id)
            .expect("multi-instance type not registered");
        let column = self
            .storage
            .entry((entity, base_id))
            .or_insert_with(|| registration.create(base_id));
        match value {
            OwnedValue::Typed(value) => column.get_mut().push_boxed(value),
            OwnedValue::Bytes(mut staged) => staged.move_to(0, column.get_mut()),
        }
        let bases = self.entity_index.entry(entity).or_default();
        if !bases.contains(&base_id) {
            bases.push(base_id);
        }
        column.len() - 1
    }

    /// Return the number of extra instances for `entity`/`base_id`.
    pub fn extra_count(&self, entity: Entity, base_id: ComponentTypeId) -> usize {
        self.storage
            .get(&(entity, base_id))
            .map(|column| column.len())
            .unwrap_or(0)
    }

    /// Return the bytes of an extra instance at `extra_index`. Returns `None` if
    /// the index is out of range or no extras exist.
    pub fn get_extra(
        &self,
        entity: Entity,
        base_id: ComponentTypeId,
        extra_index: usize,
    ) -> Option<&[u8]> {
        let column = self.storage.get(&(entity, base_id))?;
        column
            .get()
            .as_any()
            .downcast_ref::<ByteColumn>()
            .and_then(|column| (extra_index < column.len()).then(|| column.row(extra_index)))
    }

    pub(crate) fn get_typed_extras<T: 'static>(
        &self,
        entity: Entity,
        base_id: ComponentTypeId,
    ) -> Option<&[T]> {
        let column = self.storage.get(&(entity, base_id))?;
        Some(
            column
                .get()
                .as_any()
                .downcast_ref::<TypedColumn<T>>()
                .expect("typed multi-instance access resolved to a raw component column")
                .as_slice(),
        )
    }

    /// Remove extra instance at `extra_index` (swap-remove). Returns true if
    /// removed. The component column handles dropping the value.
    pub fn remove_extra(
        &mut self,
        entity: Entity,
        base_id: ComponentTypeId,
        extra_index: usize,
    ) -> bool {
        let (drop_result, became_empty) = {
            let column = match self.storage.get_mut(&(entity, base_id)) {
                Some(column) => column,
                None => return false,
            };
            if extra_index >= column.len() {
                return false;
            }
            let drop_result = catch_unwind(AssertUnwindSafe(|| {
                column.swap_remove(extra_index);
            }));
            (drop_result, column.is_empty())
        };
        if became_empty {
            self.storage.remove(&(entity, base_id));
            if let Some(bases) = self.entity_index.get_mut(&entity) {
                bases.retain(|id| *id != base_id);
                if bases.is_empty() {
                    self.entity_index.remove(&entity);
                }
            }
        }
        if let Err(payload) = drop_result {
            resume_unwind(payload);
        }
        true
    }

    pub(crate) fn take_extras(
        &mut self,
        entity: Entity,
        base_id: ComponentTypeId,
    ) -> Option<OwnedColumn> {
        let extras = self.storage.remove(&(entity, base_id))?;
        if let Some(bases) = self.entity_index.get_mut(&entity) {
            bases.retain(|id| *id != base_id);
            if bases.is_empty() {
                self.entity_index.remove(&entity);
            }
        }
        Some(extras)
    }

    /// Remove all extra instances for an entity (called on despawn). Column
    /// drop handles each stored value.
    pub fn remove_entity(&mut self, entity: Entity) {
        let Some(base_count) = self.entity_index.get(&entity).map(Vec::len) else {
            return;
        };
        let mut detached = Vec::with_capacity(base_count);
        let bases = self
            .entity_index
            .remove(&entity)
            .expect("entity index entry was just observed");
        for base_id in bases {
            if let Some(column) = self.storage.remove(&(entity, base_id)) {
                detached.push(column);
            }
        }

        let mut first_panic = None;
        for column in detached {
            let result = catch_unwind(AssertUnwindSafe(|| drop(column)));
            if first_panic.is_none() {
                first_panic = result.err();
            }
        }
        if let Some(payload) = first_panic {
            resume_unwind(payload);
        }
    }

    /// Return all base types that have extras on `entity`.
    pub fn entity_base_types(&self, entity: Entity) -> &[ComponentTypeId] {
        self.entity_index
            .get(&entity)
            .map(|v| v.as_slice())
            .unwrap_or(&[])
    }

    pub(crate) fn iter_typed_extras_for_type<T: 'static>(
        &self,
        base_id: ComponentTypeId,
    ) -> impl Iterator<Item = (Entity, &[T])> {
        self.storage
            .iter()
            .filter(move |((_, stored_id), _)| *stored_id == base_id)
            .map(|((entity, _), column)| {
                let typed = column
                    .get()
                    .as_any()
                    .downcast_ref::<TypedColumn<T>>()
                    .expect("typed multi-instance iteration resolved to a raw component column");
                (*entity, typed.as_slice())
            })
    }

    /// Deep-clone all extra instance data. Used by `World::snapshot()`.
    ///
    /// # Panics
    ///
    /// Panics if any column was not registered as clonable.
    pub fn clone_deep(&self) -> Self {
        let mut cloned = Self {
            storage: HashMap::new(),
            entity_index: self.entity_index.clone(),
            registered: HashMap::new(),
        };
        cloned.registered.clone_from(&self.registered);
        for (&key, column) in &self.storage {
            let registration = self
                .registered
                .get(&key.1)
                .expect("stored multi-instance column has no registration");
            cloned
                .storage
                .insert(key, registration.clone_column(column));
        }
        cloned
    }
}

#[cfg(test)]
#[path = "tests/multi_instance/mod.rs"]
mod tests;
