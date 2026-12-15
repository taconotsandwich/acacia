use super::*;
use crate::column::{ByteColumn, ByteSource, ComponentSource, OwnedSource, TypedColumn};
use crate::component::Component;
use crate::query::ActivityPolicyKind;

/// Error returned by dynamic component insertion and removal on [`World`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DynamicComponentError {
    EntityDead,
    NotRegistered,
    TypeMismatch,
    NotByteAccessible,
    SizeMismatch { expected: usize, actual: usize },
    EmptyBatch,
    DuplicateComponent,
    RemovalPrevented { dependent: &'static str },
}

impl core::fmt::Display for DynamicComponentError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::EntityDead => f.write_str("entity is dead"),
            Self::NotRegistered => f.write_str("component type not registered"),
            Self::TypeMismatch => f.write_str("component value type does not match registration"),
            Self::NotByteAccessible => f.write_str("component is not byte accessible"),
            Self::SizeMismatch { expected, actual } => {
                write!(f, "data size mismatch: expected {expected} bytes, got {actual}")
            }
            Self::EmptyBatch => f.write_str("component batch is empty"),
            Self::DuplicateComponent => f.write_str("component type appears more than once"),
            Self::RemovalPrevented { dependent } => {
                write!(f, "cannot remove: required by dependent component '{dependent}'")
            }
        }
    }
}

impl core::error::Error for DynamicComponentError {}

pub(super) fn entity_location_in(
    entities: &[EntityMeta],
    next_index: &AtomicU32,
    entity: Entity,
) -> Option<(ArchetypeId, usize)> {
    let index = entity.index() as usize;
    if index >= entities.len() {
        if entity.generation() == 1 && entity.index() < next_index.load(Ordering::Relaxed) {
            return Some((ArchetypeId::EMPTY, u32::MAX as usize));
        }
        return None;
    }
    let meta = entities[index];
    if !meta.alive || meta.generation != entity.generation() {
        return None;
    }
    Some((meta.archetype_id, meta.row as usize))
}

impl World {
    // ------------------------------------------------------------------
    // Accessors
    // ------------------------------------------------------------------

    pub fn archetypes(&self) -> &Archetypes {
        &self.archetypes
    }

    pub(crate) fn entity_location(&self, entity: Entity) -> Option<(ArchetypeId, usize)> {
        entity_location_in(&self.entities, &self.next_index, entity)
    }

    /// Return the raw `EntityMeta` for an entity (archetype id + row).
    ///
    /// # Panics
    ///
    /// Panics if the entity index is out of range (i.e. the entity was never
    /// allocated). Call `is_alive` first if the entity may be dead.
    #[inline]
    #[cfg(test)]
    pub(crate) fn entity_meta(&self, entity: Entity) -> acacia_core::EntityMeta {
        self.entities[entity.index() as usize]
    }

    /// Check whether an entity has a component of the given type by dynamic id.
    /// Returns false if the entity is not alive or the component is not present.
    pub fn has_component_by_id(&self, entity: Entity, type_id: ComponentTypeId) -> bool {
        let Some((archetype_id, _)) = self.entity_location(entity) else {
            return false;
        };
        self.archetypes.get(archetype_id).has_component(type_id)
    }

    /// Shared borrow of `entity`'s `type_id` component row, holding the
    /// column's read guard for as long as the value lives.
    ///
    /// Returns `None` if the entity is dead or does not carry the component.
    pub fn component_row_by_id(&self, entity: Entity, type_id: ComponentTypeId) -> Option<crate::ComponentRow<'_>> {
        let (archetype_id, row) = self.entity_location(entity)?;
        let table = self.archetypes.get(archetype_id);
        Some(crate::ComponentRow::new(table.get_owned_column(type_id)?, row))
    }

    /// Borrow the raw bytes of a byte-registered component. Returns `None` if the
    /// entity is dead, the component is absent, the type is unregistered, or the
    /// component was registered through the static typed path.
    pub fn get_component_bytes_by_id(&self, entity: Entity, type_id: ComponentTypeId) -> Option<Borrow<'_, [u8]>> {
        let (archetype_id, row) = self.entity_location(entity)?;
        let info = self.component_registry.get(type_id)?;
        if !info.byte_accessible {
            return None;
        }
        self.archetypes.get(archetype_id).byte_slice_by_id(type_id, row)
    }

    /// Exclusive access to the raw bytes of a byte-registered component. Marks the
    /// row changed. Same `None` conditions as `get_component_bytes_by_id`.
    pub fn get_component_bytes_mut_by_id(&mut self, entity: Entity, type_id: ComponentTypeId) -> Option<&mut [u8]> {
        let (archetype_id, row) = self.entity_location(entity)?;
        let info = self.component_registry.get(type_id)?;
        if !info.byte_accessible {
            return None;
        }
        if !self.archetypes.get(archetype_id).has_component(type_id) {
            return None;
        }
        let change = self.change_clock.next();
        let table = self.archetypes.get_mut(archetype_id);
        let (column, trackers) = table
            .column_and_changes_mut(type_id)
            .unwrap_or_else(|| panic!("component column was checked above"));
        trackers.mark_changed(row, change);
        Some(
            column
                .get_mut()
                .as_any_mut()
                .downcast_mut::<ByteColumn>()
                .expect("byte-accessible component resolved to a non-byte column")
                .row_mut(row),
        )
    }

    pub fn add_boxed_component_by_id(
        &mut self,
        entity: Entity,
        type_id: ComponentTypeId,
        value: alloc::boxed::Box<dyn core::any::Any + Send + Sync>,
    ) -> Result<(), DynamicComponentError> {
        if !self.is_alive(entity) {
            return Err(DynamicComponentError::EntityDead);
        }
        if self.component_registry.get(type_id).is_none() {
            return Err(DynamicComponentError::NotRegistered);
        }
        if !self
            .archetypes
            .column_registration(type_id)
            .accepts_boxed(value.as_ref())
        {
            return Err(DynamicComponentError::TypeMismatch);
        }
        self.add_owned_component_by_id(entity, type_id, OwnedValue::Typed(value))
    }

    pub(super) fn add_owned_component_by_id(
        &mut self,
        entity: Entity,
        type_id: ComponentTypeId,
        value: OwnedValue,
    ) -> Result<(), DynamicComponentError> {
        if !self.is_alive(entity) {
            return Err(DynamicComponentError::EntityDead);
        }
        let info = self
            .component_registry
            .get(type_id)
            .ok_or(DynamicComponentError::NotRegistered)?;
        assert_eq!(
            info.byte_accessible,
            matches!(value, OwnedValue::Bytes(_)),
            "owned value kind does not match component registration"
        );
        let mut source = OwnedSource::new(type_id, value);
        self.add_component_from_source(entity, type_id, &mut source);
        Ok(())
    }

    /// Add or overwrite a byte-registered component. On `Err`, ownership stays
    /// with the caller; on success or unwind after transfer begins, storage owns it.
    pub fn add_component_by_id(
        &mut self,
        entity: Entity,
        type_id: ComponentTypeId,
        bytes: &[u8],
    ) -> Result<(), DynamicComponentError> {
        if !self.is_alive(entity) {
            return Err(DynamicComponentError::EntityDead);
        }

        let info = match self.component_registry.get(type_id) {
            Some(i) => i,
            None => return Err(DynamicComponentError::NotRegistered),
        };

        if !info.byte_accessible {
            return Err(DynamicComponentError::NotByteAccessible);
        }
        if bytes.len() != info.layout.size() {
            return Err(DynamicComponentError::SizeMismatch {
                expected: info.layout.size(),
                actual: bytes.len(),
            });
        }
        let mut source = ByteSource::new(type_id, bytes);
        self.add_component_from_source(entity, type_id, &mut source);
        Ok(())
    }

    fn add_component_from_source(
        &mut self,
        entity: Entity,
        type_id: ComponentTypeId,
        source: &mut dyn ComponentSource,
    ) {
        let (archetype_id, row) = self.entity_location(entity).expect("entity was validated");

        if self.archetypes.get(archetype_id).has_component(type_id) {
            let change = self.change_clock.next();
            {
                let table = self.archetypes.get_mut(archetype_id);
                let (column, changes) = table.column_and_changes_mut(type_id).expect("column must exist");
                source.swap_into(column.get_mut(), row);
                changes.mark_changed(row, change);
            }
            source.drop_staged();
            return;
        }

        self.add_missing_component_from_source(entity, archetype_id, row, type_id, source);
    }

    /// Add or overwrite a type-erased component batch with at most one
    /// archetype transition.
    ///
    /// Validation is atomic. On `Err`, no input ownership is transferred.
    pub fn add_components_by_id(
        &mut self,
        entity: Entity,
        components: &[(ComponentTypeId, &[u8])],
    ) -> Result<(), DynamicComponentError> {
        if !self.is_alive(entity) {
            return Err(DynamicComponentError::EntityDead);
        }
        if components.is_empty() {
            return Err(DynamicComponentError::EmptyBatch);
        }
        for (index, (type_id, bytes)) in components.iter().copied().enumerate() {
            if components[..index].iter().any(|(earlier, _)| *earlier == type_id) {
                return Err(DynamicComponentError::DuplicateComponent);
            }
            let Some(info) = self.component_registry.get(type_id) else {
                return Err(DynamicComponentError::NotRegistered);
            };
            if !info.byte_accessible {
                return Err(DynamicComponentError::NotByteAccessible);
            }
            if bytes.len() != info.layout.size() {
                return Err(DynamicComponentError::SizeMismatch {
                    expected: info.layout.size(),
                    actual: bytes.len(),
                });
            }
        }

        let mut staged: SmallVec<[ByteSource<'_>; 8]> = components
            .iter()
            .map(|(type_id, bytes)| ByteSource::new(*type_id, bytes))
            .collect();
        let mut sources: SmallVec<[&mut dyn ComponentSource; 8]> = staged
            .iter_mut()
            .map(|source| source as &mut dyn ComponentSource)
            .collect();
        let hook_types = self.insert_bundle_components(entity, &mut sources);
        self.finish_bundle_insert(entity, &hook_types);
        Ok(())
    }

    /// Exclusive borrow of `entity`'s `type_id` component row, holding the
    /// column's write guard and marking the row changed.
    ///
    /// Returns `None` if the entity is dead or does not carry the component.
    pub fn component_row_mut_by_id(
        &mut self,
        entity: Entity,
        type_id: ComponentTypeId,
    ) -> Option<crate::ComponentRowMut<'_>> {
        let (archetype_id, row) = self.entity_location(entity)?;
        if !self.archetypes.get(archetype_id).has_component(type_id) {
            return None;
        }
        let change = self.change_clock.next();
        let table = self.archetypes.get_mut(archetype_id);
        table.mark_changed(type_id, row, change);
        let column = table
            .get_owned_column_mut(type_id)
            .unwrap_or_else(|| panic!("component column was checked above"));
        Some(crate::ComponentRowMut::new(column, row))
    }

    /// Remove a component from an entity by dynamic component type id.
    ///
    /// Returns `Ok(true)` if the component was present and removed,
    /// `Ok(false)` if the component was not present, or `Err` if the entity is
    /// dead.
    pub fn remove_component_by_id(
        &mut self,
        entity: Entity,
        type_id: ComponentTypeId,
    ) -> Result<bool, DynamicComponentError> {
        self.remove_component_by_id_internal(entity, type_id, false)
    }

    /// Remove multiple component types with one archetype transition.
    ///
    /// Requirement policies are resolved against the prospective final
    /// component set before storage is changed. Duplicate and absent type ids
    /// are ignored. The returned count includes components reached through a
    /// cascade policy.
    pub fn remove_components_by_id(
        &mut self,
        entity: Entity,
        type_ids: &[ComponentTypeId],
    ) -> Result<usize, DynamicComponentError> {
        let Some((archetype_id, row)) = self.entity_location(entity) else {
            return Err(DynamicComponentError::EntityDead);
        };
        if type_ids.is_empty() {
            return Ok(0);
        }

        let present_types = self.archetypes.get(archetype_id).component_types().to_vec();
        let removed_types = self.plan_component_batch_removal(&present_types, type_ids)?;
        if removed_types.is_empty() {
            return Ok(0);
        }

        let target = self.find_or_create_batch_remove_target(archetype_id, &removed_types);
        let removed_values = self.move_entity_without_data(entity, archetype_id, row as u32, target);
        self.finish_component_removals(entity, &removed_types, removed_values);

        Ok(removed_types.len())
    }

    pub(crate) fn force_remove_component_by_id(
        &mut self,
        entity: Entity,
        type_id: ComponentTypeId,
    ) -> Result<bool, DynamicComponentError> {
        self.remove_component_by_id_internal(entity, type_id, true)
    }

    fn remove_component_by_id_internal(
        &mut self,
        entity: Entity,
        type_id: ComponentTypeId,
        force_cascade_dependents: bool,
    ) -> Result<bool, DynamicComponentError> {
        let Some((archetype_id, row)) = self.entity_location(entity) else {
            return Err(DynamicComponentError::EntityDead);
        };

        if !self.archetypes.get(archetype_id).has_component(type_id) {
            return Ok(false);
        }

        let cascade_ids = if force_cascade_dependents {
            self.component_registry
                .required_by(type_id)
                .iter()
                .copied()
                .filter(|dependent| self.has_component_by_id(entity, *dependent))
                .collect()
        } else {
            self.check_removal_guards(entity, type_id)?
        };

        let target_id = if let Some(cached) = self.archetypes.find_remove_target(archetype_id, type_id) {
            cached
        } else {
            let old_types = self.archetypes.get(archetype_id).component_types().to_vec();
            let retained_types: Vec<ComponentTypeId> =
                old_types.iter().filter(|tid| **tid != type_id).copied().collect();
            let target = self.archetypes.get_or_insert(&retained_types);
            self.archetypes.cache_remove_edge(archetype_id, type_id, target);
            target
        };

        let removed_values = self.move_entity_without_data(entity, archetype_id, row as u32, target_id);
        self.finish_component_removals(entity, &[type_id], removed_values);

        // A hook may despawn the entity or restore the removed requirement
        // (for example by reparenting during hierarchy cleanup). In either
        // case the precomputed dependent cascade no longer applies.
        if !self.is_alive(entity) || self.has_component_by_id(entity, type_id) {
            return Ok(true);
        }

        // Cascade: remove dependent components.
        for dep_tid in cascade_ids {
            self.remove_component_by_id_internal(entity, dep_tid, force_cascade_dependents)
                .ok();
        }

        Ok(true)
    }

    pub fn component_registry(&self) -> &ComponentRegistry {
        &self.component_registry
    }

    pub fn component_registry_mut(&mut self) -> ComponentRegistryMut<'_> {
        ComponentRegistryMut {
            registry: &mut self.component_registry,
            archetypes: &mut self.archetypes,
        }
    }

    /// Visit every `(Entity, &T)` visited under `policy` across all
    /// archetypes that contain a typed column for `T`; under `Active` a
    /// disabled `T` is skipped. Each archetype's column guard is held only
    /// while its rows are visited. A dynamically registered component id
    /// panics inside `typed_slice` rather than silently reinterpreting its
    /// bytes.
    pub fn for_each_component<T: Component>(
        &self,
        policy: impl Into<ActivityPolicyKind>,
        mut f: impl FnMut(Entity, &T),
    ) {
        let policy = policy.into();
        for &id in self.archetypes.active_ids() {
            let table = self.archetypes.get(id);
            let Some(values) = table.typed_slice::<T>() else {
                continue;
            };
            for (row, entity) in table.component_rows(ComponentTypeId::of::<T>(), policy) {
                f(entity, &values[row]);
            }
        }
    }

    /// Visit every typed component under `policy` (skipping a disabled `T`
    /// under `Active`) mutably and mark each visited row changed.
    pub fn for_each_component_mut<T: Component>(
        &mut self,
        policy: impl Into<ActivityPolicyKind>,
        mut f: impl FnMut(Entity, &mut T),
    ) {
        let policy = policy.into();
        let change = self.change_clock.next();
        let active_len = self.archetypes.active_ids().len();
        for active_index in 0..active_len {
            let id = self.archetypes.active_ids()[active_index];
            let table = self.archetypes.get_mut(id);
            let type_id = ComponentTypeId::of::<T>();
            let rows: Vec<(usize, Entity)> = table.component_rows(type_id, policy).collect();
            let Some((column, trackers)) = table.column_and_changes_mut(type_id) else {
                continue;
            };
            let values = column
                .get_mut()
                .as_any_mut()
                .downcast_mut::<TypedColumn<T>>()
                .expect("typed component id resolved to a non-typed column")
                .as_mut_slice();
            for (row, entity) in rows {
                trackers.mark_changed(row, change);
                f(entity, &mut values[row]);
            }
        }
    }

    /// Visit every byte-registered component row under `policy` (skipping a
    /// disabled component under `Active`) under its column guard.
    pub fn for_each_component_bytes(
        &self,
        type_id: ComponentTypeId,
        policy: impl Into<ActivityPolicyKind>,
        mut f: impl FnMut(Entity, &[u8]),
    ) {
        let policy = policy.into();
        let Some(info) = self.component_registry.get(type_id) else {
            return;
        };
        if !info.byte_accessible {
            return;
        }
        for &id in self.archetypes.active_ids() {
            let table = self.archetypes.get(id);
            for (row, entity) in table.component_rows(type_id, policy) {
                if let Some(bytes) = table.byte_slice_by_id(type_id, row) {
                    f(entity, &bytes);
                }
            }
        }
    }

    /// Visit every byte-registered component row under `policy` (skipping a
    /// disabled component under `Active`) mutably and mark each visited row
    /// changed.
    pub fn for_each_component_bytes_mut(
        &mut self,
        type_id: ComponentTypeId,
        policy: impl Into<ActivityPolicyKind>,
        mut f: impl FnMut(Entity, &mut [u8]),
    ) {
        let policy = policy.into();
        let Some(info) = self.component_registry.get(type_id) else {
            return;
        };
        if !info.byte_accessible {
            return;
        }
        let change = self.change_clock.next();
        let active_len = self.archetypes.active_ids().len();
        for active_index in 0..active_len {
            let id = self.archetypes.active_ids()[active_index];
            let table = self.archetypes.get_mut(id);
            let rows: Vec<(usize, Entity)> = table.component_rows(type_id, policy).collect();
            let Some((column, trackers)) = table.column_and_changes_mut(type_id) else {
                continue;
            };
            let values = column
                .get_mut()
                .as_any_mut()
                .downcast_mut::<ByteColumn>()
                .expect("byte-accessible component resolved to a non-byte column");
            for (row, entity) in rows {
                trackers.mark_changed(row, change);
                f(entity, values.row_mut(row));
            }
        }
    }

    pub fn resources(&self) -> &Resources {
        &self.resources
    }

    pub fn resources_mut(&mut self) -> &mut Resources {
        &mut self.resources
    }

    pub fn events(&self) -> &Events {
        &self.events
    }

    pub fn events_mut(&mut self) -> &mut Events {
        &mut self.events
    }
}
