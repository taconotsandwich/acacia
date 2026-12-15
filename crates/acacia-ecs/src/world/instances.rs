use super::*;

use crate::query::ActivityPolicyKind;

/// Error returned when looking up a dynamically identified component instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstanceLookupError {
    EntityDead,
    NotRegistered,
    NotByteAccessible { name: &'static str },
    NotFound,
    IndexOutOfRange,
}

impl core::fmt::Display for InstanceLookupError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::EntityDead => f.write_str("entity is dead"),
            Self::NotRegistered => f.write_str("component type not registered"),
            Self::NotByteAccessible { name } => write!(f, "component '{name}' is not byte-accessible"),
            Self::NotFound => f.write_str("component not found"),
            Self::IndexOutOfRange => f.write_str("instance index out of range"),
        }
    }
}

impl core::error::Error for InstanceLookupError {}

/// A borrowed view of one instance's bytes: the base instance lives under its
/// archetype column's guard, extras are plain side-table references.
pub enum InstanceBytes<'a> {
    Base(Borrow<'a, [u8]>),
    Extra(&'a [u8]),
}

impl Deref for InstanceBytes<'_> {
    type Target = [u8];

    fn deref(&self) -> &Self::Target {
        match self {
            Self::Base(bytes) => bytes,
            Self::Extra(bytes) => bytes,
        }
    }
}

impl World {
    // ------------------------------------------------------------------
    // Multi-instance components
    // ------------------------------------------------------------------

    /// Access the multi-instance map (read-only).
    pub fn multi_instance_map(&self) -> &MultiInstanceMap {
        &self.multi_instance_map
    }

    /// Access the multi-instance map (mutable).
    pub fn multi_instance_map_mut(&mut self) -> &mut MultiInstanceMap {
        &mut self.multi_instance_map
    }

    /// Add another instance of component `T` to `entity`. If the entity has no
    /// `T` yet, this behaves like `add_component`. If it already has one or
    /// more, the extra instance is stored in a side-table (no archetype change).
    ///
    /// Returns the 0-based instance index of the newly added instance.
    pub fn add_instance<T: Send + Sync + 'static>(&mut self, entity: Entity, value: T) -> usize {
        let location = self.entity_location(entity);
        assert!(location.is_some(), "entity is not alive");
        let (archetype_id, _) = location.expect("entity location checked above");

        let base_id = ComponentTypeId::of::<T>();
        assert!(
            self.component_registry.get(base_id).is_some(),
            "component type not registered"
        );

        // If the entity does NOT have the base component yet, use normal add.
        if !self.archetypes.get(archetype_id).has_component(base_id) {
            self.add_component(entity, value);
            return 0;
        }

        // Entity already has the base component — store extra in side-table.
        // Ensure the type is registered with the multi-instance map.
        let registration = self.archetypes.column_registration(base_id).clone();
        self.multi_instance_map.register(base_id, registration);

        let extra_index = self.multi_instance_map.push_extra_typed(entity, base_id, value);

        // Fire on_add hooks for the base type so hooks see all instances.
        self.fire_on_add_hooks(entity, &[base_id]);

        // Return the overall instance index (base is 0, extras start at 1).
        extra_index + 1
    }

    /// Visit every instance of `T` on `entity`, base (archetype) instance
    /// first, then the extra instances in order. Visits nothing if the entity
    /// has no `T` at all. The base column's guard is held only while the base
    /// instance is visited.
    pub fn for_each_instance_of<T: 'static>(&self, entity: Entity, mut f: impl FnMut(&T)) {
        let Some((archetype_id, row)) = self.entity_location(entity) else {
            return;
        };

        let base_id = ComponentTypeId::of::<T>();
        let table = self.archetypes.get(archetype_id);
        if !table.has_component(base_id) {
            return;
        }
        {
            let values = table
                .typed_slice::<T>()
                .expect("typed multi-instance access resolved to a raw component column");
            let value = values.get(row).expect("component row is out of bounds");
            f(value);
        }
        if let Some(values) = self.multi_instance_map.get_typed_extras::<T>(entity, base_id) {
            for value in values {
                f(value);
            }
        }
    }

    /// Remove the extra instance at `extra_index` (0-based among extras, i.e.
    /// the 2nd overall instance is extra_index 0). Returns true if removed.
    ///
    /// To remove the base (first) instance, use `remove_component::<T>()`.
    /// Note: removing the base while extras exist will also remove all extras.
    pub fn remove_instance<T: 'static>(&mut self, entity: Entity, extra_index: usize) -> bool {
        if !self.is_alive(entity) {
            return false;
        }

        let base_id = ComponentTypeId::of::<T>();
        if !self.multi_instance_map.remove_extra(entity, base_id, extra_index) {
            return false;
        }

        // Fire on_remove hooks for the base type.
        self.fire_on_remove_hooks(entity, &[base_id]);
        true
    }

    /// Visit every instance of `T` (base component + extras) across the
    /// entities visited under `policy`; under `Active` disabled instances are
    /// skipped too. Base columns are visited under their archetype's column
    /// guard; extra instances come from the multi-instance side table.
    pub fn for_each_instance<T: 'static>(&self, policy: impl Into<ActivityPolicyKind>, mut f: impl FnMut(Entity, &T)) {
        let policy = policy.into();
        let base_id = ComponentTypeId::of::<T>();
        for &archetype_id in self.archetypes.active_ids() {
            let table = self.archetypes.get(archetype_id);
            if !table.has_component(base_id) {
                continue;
            }
            let values = table
                .typed_slice::<T>()
                .expect("typed multi-instance iteration resolved to a raw component column");
            for (row, entity) in table.component_rows(base_id, policy) {
                f(entity, &values[row]);
            }
        }
        for (entity, values, disabled) in self.multi_instance_map.iter_typed_extras_for_type::<T>(base_id) {
            let active = policy == ActivityPolicyKind::Active;
            if active && !self.is_active_in_hierarchy(entity) {
                continue;
            }
            for (value, &disabled) in values.iter().zip(disabled) {
                if !(active && disabled) {
                    f(entity, value);
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Multi-instance components (dynamic / by-id)
    // ------------------------------------------------------------------

    /// Add another instance of a component by dynamic type id. If the entity has
    /// no base component yet, delegates to `add_component_by_id`. Returns the
    /// 0-based instance index of the newly added instance.
    ///
    pub fn add_instance_by_id(
        &mut self,
        entity: Entity,
        type_id: ComponentTypeId,
        bytes: &[u8],
    ) -> Result<usize, DynamicComponentError> {
        let Some((archetype_id, _)) = self.entity_location(entity) else {
            return Err(DynamicComponentError::EntityDead);
        };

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

        // If the entity does NOT have the base component yet, use normal add.
        if !self.archetypes.get(archetype_id).has_component(type_id) {
            self.add_component_by_id(entity, type_id, bytes)?;
            return Ok(0);
        }

        // Entity already has the base component — store extra in side-table.
        let value = OwnedValue::from_bytes(info, bytes);
        let registration = self.archetypes.column_registration(type_id).clone();
        self.multi_instance_map.register(type_id, registration);

        let extra_index = self.multi_instance_map.push_extra_erased(entity, type_id, value);

        self.fire_on_add_hooks(entity, &[type_id]);

        Ok(extra_index + 1)
    }

    /// Get the total number of instances of a component on an entity (base + extras).
    /// Returns 0 if the entity is dead or has no such component.
    pub fn get_instance_count_by_id(&self, entity: Entity, type_id: ComponentTypeId) -> usize {
        let Some((archetype_id, _)) = self.entity_location(entity) else {
            return 0;
        };
        if !self.archetypes.get(archetype_id).has_component(type_id) {
            return 0;
        }
        1 + self.multi_instance_map.extra_count(entity, type_id)
    }

    /// Borrow a specific instance of a component as bytes.
    /// Instance index 0 is the base (archetype) instance; index > 0 are extras.
    pub fn get_instance_by_id(
        &self,
        entity: Entity,
        type_id: ComponentTypeId,
        instance_index: usize,
    ) -> Result<InstanceBytes<'_>, InstanceLookupError> {
        let Some((archetype_id, row)) = self.entity_location(entity) else {
            return Err(InstanceLookupError::EntityDead);
        };
        let info = self
            .component_registry
            .get(type_id)
            .ok_or(InstanceLookupError::NotRegistered)?;
        if !info.byte_accessible {
            return Err(InstanceLookupError::NotByteAccessible { name: info.name });
        }
        if !self.archetypes.get(archetype_id).has_component(type_id) {
            return Err(InstanceLookupError::NotFound);
        }

        if instance_index == 0 {
            // Base instance from archetype.
            let bytes = self
                .archetypes
                .get(archetype_id)
                .byte_slice_by_id(type_id, row)
                .ok_or(InstanceLookupError::NotFound)?;
            Ok(InstanceBytes::Base(bytes))
        } else {
            // Extra instance from side-table.
            let extra_idx = instance_index - 1;
            match self.multi_instance_map.get_extra(entity, type_id, extra_idx) {
                Some(bytes) => Ok(InstanceBytes::Extra(bytes)),
                None => Err(InstanceLookupError::IndexOutOfRange),
            }
        }
    }

    /// Remove an extra instance by its extra-index (0-based among extras, so the
    /// 2nd overall instance is extra_index 0). Returns true if removed.
    pub fn remove_instance_by_id(&mut self, entity: Entity, type_id: ComponentTypeId, extra_index: usize) -> bool {
        if !self.is_alive(entity) {
            return false;
        }
        if !self.multi_instance_map.remove_extra(entity, type_id, extra_index) {
            return false;
        }
        self.fire_on_remove_hooks(entity, &[type_id]);
        true
    }
}
