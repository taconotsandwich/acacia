use acacia_core::Entity;
use acacia_derive::Component;
use serde::{Deserialize, Serialize};

use crate::hierarchy::Children;
use crate::world::World;

/// Marker: entity's own active state is false (ActiveSelf=false).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Component)]
pub struct Disabled;

/// Marker: an ancestor of this entity is disabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Component)]
pub struct DisabledByParent;

impl World {
    /// Set the active state of an entity.
    ///
    /// When set to false: adds `Disabled`, propagates `DisabledByParent` to descendants.
    /// When set to true: removes `Disabled`, removes `DisabledByParent` from descendants
    /// (skipping children that have their own `Disabled` marker).
    pub fn set_active(&mut self, entity: Entity, active: bool) {
        if !self.is_alive(entity) {
            return;
        }
        if active {
            self.enable_entity(entity);
        } else {
            self.disable_entity(entity);
        }
    }

    fn disable_entity(&mut self, entity: Entity) {
        self.insert(entity, Disabled);
        self.propagate_disabled(entity);
    }

    fn enable_entity(&mut self, entity: Entity) {
        self.remove::<Disabled>(entity);
        self.propagate_enabled(entity);
    }

    pub(crate) fn propagate_disabled(&mut self, entity: Entity) {
        let children: Vec<Entity> = self
            .get_component::<Children>(entity)
            .map(|c| c.0.iter().copied().collect())
            .unwrap_or_default();

        for child in children {
            if !self.is_alive(child) {
                continue;
            }
            self.insert(child, DisabledByParent);
            self.propagate_disabled(child);
        }
    }

    pub(crate) fn propagate_enabled(&mut self, entity: Entity) {
        let children: Vec<Entity> = self
            .get_component::<Children>(entity)
            .map(|c| c.0.iter().copied().collect())
            .unwrap_or_default();

        for child in children {
            if !self.is_alive(child) {
                continue;
            }
            if self.get::<Disabled>(child).is_some() {
                continue;
            }
            self.remove::<DisabledByParent>(child);
            self.propagate_enabled(child);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hierarchy::{Children, Parent};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        world.register_component::<Disabled>("Disabled");
        world.register_component::<DisabledByParent>("DisabledByParent");
        world
    }

    #[test]
    fn set_active_false_adds_disabled() {
        let mut world = setup_world();
        let entity = world.spawn();

        world.set_active(entity, false);

        assert!(world.get::<Disabled>(entity).is_some());
    }

    #[test]
    fn set_active_true_removes_disabled() {
        let mut world = setup_world();
        let entity = world.spawn();

        world.set_active(entity, false);
        assert!(world.get::<Disabled>(entity).is_some());

        world.set_active(entity, true);
        assert!(world.get::<Disabled>(entity).is_none());
    }

    #[test]
    fn disabled_by_parent_propagates_to_descendants() {
        let mut world = setup_world();
        let parent = world.spawn();
        let child = world.spawn();
        let grandchild = world.spawn();

        world.set_parent(child, parent);
        world.set_parent(grandchild, child);

        world.set_active(parent, false);

        assert!(world.get::<Disabled>(parent).is_some());
        assert!(world.get::<DisabledByParent>(child).is_some());
        assert!(world.get::<DisabledByParent>(grandchild).is_some());
    }

    #[test]
    fn disabled_by_parent_removed_on_enable() {
        let mut world = setup_world();
        let parent = world.spawn();
        let child = world.spawn();
        let grandchild = world.spawn();

        world.set_parent(child, parent);
        world.set_parent(grandchild, child);

        world.set_active(parent, false);
        world.set_active(parent, true);

        assert!(world.get::<Disabled>(parent).is_none());
        assert!(world.get::<DisabledByParent>(child).is_none());
        assert!(world.get::<DisabledByParent>(grandchild).is_none());
    }

    #[test]
    fn child_with_own_disabled_keeps_disabled_by_parent_when_parent_enables() {
        let mut world = setup_world();
        let parent = world.spawn();
        let child = world.spawn();

        world.set_parent(child, parent);

        world.set_active(parent, false);
        assert!(world.get::<DisabledByParent>(child).is_some());

        world.set_active(child, false);
        assert!(world.get::<Disabled>(child).is_some());

        world.set_active(parent, true);

        assert!(world.get::<Disabled>(parent).is_none());
        assert!(world.get::<Disabled>(child).is_some());
        assert!(world.get::<DisabledByParent>(child).is_some());
    }

    #[test]
    fn dead_entity_is_noop() {
        let mut world = setup_world();
        let entity = world.spawn();
        world.despawn(entity);

        world.set_active(entity, false);
        world.set_active(entity, true);
    }

    #[test]
    fn deep_hierarchy_propagation() {
        let mut world = setup_world();
        let root = world.spawn();
        let level1 = world.spawn();
        let level2 = world.spawn();
        let level3 = world.spawn();

        world.set_parent(level1, root);
        world.set_parent(level2, level1);
        world.set_parent(level3, level2);

        world.set_active(root, false);

        assert!(world.get::<Disabled>(root).is_some());
        assert!(world.get::<DisabledByParent>(level1).is_some());
        assert!(world.get::<DisabledByParent>(level2).is_some());
        assert!(world.get::<DisabledByParent>(level3).is_some());

        world.set_active(root, true);

        assert!(world.get::<Disabled>(root).is_none());
        assert!(world.get::<DisabledByParent>(level1).is_none());
        assert!(world.get::<DisabledByParent>(level2).is_none());
        assert!(world.get::<DisabledByParent>(level3).is_none());
    }
}
