use super::*;

impl World {
    pub fn component_is_enableable(&self, type_id: ComponentTypeId) -> bool {
        self.component_registry
            .get(type_id)
            .is_some_and(|info| info.is_enableable())
    }

    pub fn register_enableable_component<T: crate::EnableableComponent>(
        &mut self,
        name: &'static str,
    ) -> ComponentTypeId {
        let id = self.register_component::<T>(name);
        self.component_registry.register_enableable::<T>(name);
        self.archetypes.register_enablement(id);
        id
    }

    pub fn register_clonable_enableable_component<T: crate::EnableableComponent + Clone>(
        &mut self,
        name: &'static str,
    ) -> ComponentTypeId {
        let id = self.register_clonable_component::<T>(name);
        self.component_registry
            .register_clonable_enableable::<T>(name);
        self.archetypes.register_enablement(id);
        id
    }

    /// Enable or disable an eligible component without removing its value.
    /// Returns false when the component is absent or not registered as enableable.
    ///
    /// ```compile_fail
    /// use acacia_ecs::{World, tags::Name};
    /// let mut world = World::new();
    /// let entity = world.spawn();
    /// world.set_component_enabled::<Name>(entity, false);
    /// ```
    pub fn set_component_enabled<T: crate::EnableableComponent>(
        &mut self,
        entity: Entity,
        enabled: bool,
    ) -> bool {
        self.set_instance_enabled_by_id(entity, ComponentTypeId::of::<T>(), 0, enabled)
    }

    /// Whether `entity` has component `T` and it is enabled.
    pub fn is_component_enabled<T: crate::EnableableComponent>(&self, entity: Entity) -> bool {
        self.is_instance_enabled_by_id(entity, ComponentTypeId::of::<T>(), 0)
    }

    /// Enable or disable one instance of a component. Instance 0 is the
    /// archetype instance; later indices are the extras. Returns false when
    /// there is no such instance.
    pub fn set_instance_enabled_by_id(
        &mut self,
        entity: Entity,
        type_id: ComponentTypeId,
        instance_index: usize,
        enabled: bool,
    ) -> bool {
        if !self.component_is_enableable(type_id) {
            return false;
        }
        let Some((archetype_id, row)) = self.entity_location(entity) else {
            return false;
        };
        if row == u32::MAX as usize {
            return false;
        }
        if instance_index > 0 {
            return self.archetypes.get(archetype_id).has_component(type_id)
                && self.multi_instance_map.set_extra_enabled(
                    entity,
                    type_id,
                    instance_index - 1,
                    enabled,
                );
        }
        match self
            .archetypes
            .get(archetype_id)
            .component_enabled(type_id, row)
        {
            None => false,
            Some(current) if current == enabled => true,
            Some(_) => {
                let cursor = self.next_change_cursor();
                self.archetypes
                    .get_mut(archetype_id)
                    .set_component_enabled(type_id, row, enabled, cursor);
                true
            }
        }
    }

    /// Whether `entity` has this instance of a component and it is enabled.
    pub fn is_instance_enabled_by_id(
        &self,
        entity: Entity,
        type_id: ComponentTypeId,
        instance_index: usize,
    ) -> bool {
        if !self.component_is_enableable(type_id) {
            return false;
        }
        let Some((archetype_id, row)) = self.entity_location(entity) else {
            return false;
        };
        if row == u32::MAX as usize {
            return false;
        }
        let table = self.archetypes.get(archetype_id);
        if instance_index == 0 {
            return table.component_enabled(type_id, row) == Some(true);
        }
        table.has_component(type_id)
            && self
                .multi_instance_map
                .extra_enabled(entity, type_id, instance_index - 1)
                == Some(true)
    }
}

#[cfg(test)]
#[path = "../tests/world/enable/mod.rs"]
mod tests;
