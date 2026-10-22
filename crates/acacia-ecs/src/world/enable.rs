use super::*;

impl World {
    pub fn component_is_enableable(&self, type_id: ComponentTypeId) -> bool {
        self.component_registry
            .get(type_id)
            .is_some_and(|info| info.is_enableable())
    }

    /// Enable or disable an eligible component without removing its value.
    /// Returns false when the component is absent.
    ///
    /// ```compile_fail
    /// use acacia_ecs::{World, tags::Name};
    /// let mut world = World::new();
    /// let entity = world.spawn();
    /// world.set_component_enabled::<Name>(entity, false);
    /// ```
    ///
    /// A hand-written capability must match the type's declaration:
    ///
    /// ```compile_fail
    /// use acacia_ecs::{Component, EnableableComponent, World};
    /// struct Undeclared;
    /// impl Component for Undeclared {
    ///     fn name() -> &'static str {
    ///         "Undeclared"
    ///     }
    /// }
    /// impl EnableableComponent for Undeclared {}
    /// let mut world = World::new();
    /// let entity = world.spawn();
    /// world.set_component_enabled::<Undeclared>(entity, false);
    /// ```
    pub fn set_component_enabled<T: crate::EnableableComponent>(
        &mut self,
        entity: Entity,
        enabled: bool,
    ) -> bool {
        const {
            assert!(
                T::ENABLEABLE,
                "EnableableComponent requires #[component(enableable)]"
            )
        };
        self.set_instance_enabled_by_id(entity, ComponentTypeId::of::<T>(), 0, enabled)
    }

    /// Whether `entity` has component `T` and it is enabled.
    #[expect(
        clippy::disallowed_methods,
        reason = "the ECS owns component enable state"
    )]
    pub fn is_component_enabled<T: crate::EnableableComponent>(&self, entity: Entity) -> bool {
        const {
            assert!(
                T::ENABLEABLE,
                "EnableableComponent requires #[component(enableable)]"
            )
        };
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
