use std::collections::HashSet;

use acacia_core::ComponentTypeId;
use acacia_core::Entity;
use acacia_derive::Component;
use serde::{Deserialize, Serialize};

use crate::archetype::ArchetypeTable;
use crate::column::ColumnBorrow;
use crate::hierarchy::Children;
use crate::query::access::Access;
use crate::query::filter::QueryFilter;
use crate::world::World;

/// Marker: entity's own active state is false (ActiveSelf=false).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Component)]
pub struct Disabled;

/// Derived state: whether an ancestor of this entity is disabled.
///
/// The component remains attached after an entity first joins a hierarchy, so
/// changing effective activity only mutates this value instead of moving every
/// descendant to another archetype.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Component)]
pub struct DisabledByParent(pub bool);

/// Query filter: include only entities active in the hierarchy.
pub struct Active;

pub struct ActiveFetch<'w> {
    disabled_by_parent: Option<ColumnBorrow<'w, [DisabledByParent]>>,
}

/// SAFETY: `Active` excludes authored-disabled archetypes and reads the
/// row-local derived state when it is present, matching
/// [`World::is_active_in_hierarchy`].
unsafe impl QueryFilter for Active {
    type Fetch<'w> = ActiveFetch<'w>;

    fn update_access(access: &mut Access) {
        access.add_component_read(ComponentTypeId::of::<DisabledByParent>());
    }

    fn validate_query_access(query_access: &Access) {
        assert!(
            !query_access
                .component_writes()
                .contains(&ComponentTypeId::of::<DisabledByParent>()),
            "Active cannot filter a query that mutably borrows DisabledByParent"
        );
    }

    fn matches_archetype(table: &ArchetypeTable) -> bool {
        !table.has_component(ComponentTypeId::of::<Disabled>())
    }

    fn init_fetch(table: &ArchetypeTable) -> Self::Fetch<'_> {
        let disabled_by_parent = if table.has_component(ComponentTypeId::of::<DisabledByParent>()) {
            Some(
                table
                    .borrow_typed_slice::<DisabledByParent>()
                    .expect("active filter resolved to a non-typed component column"),
            )
        } else {
            None
        };
        ActiveFetch { disabled_by_parent }
    }

    fn matches_row(
        fetch: &Self::Fetch<'_>,
        row: usize,
        _read: crate::change_detection::ChangeRead,
    ) -> bool {
        fetch
            .disabled_by_parent
            .as_ref()
            .is_none_or(|values| !values[row].0)
    }
}

impl World {
    /// Set the active state of an entity.
    ///
    /// When set to false: adds `Disabled` and marks descendants as inherited-disabled.
    /// When set to true: removes `Disabled` and updates descendant derived state.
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

    /// Recompute the derived active-in-hierarchy markers from the authored
    /// `Disabled` markers currently present in the world.
    pub fn propagate_active_hierarchy(&mut self) {
        let entities: Vec<Entity> = self.all_entities().collect();
        for entity in &entities {
            if self.get::<DisabledByParent>(*entity).is_some() {
                self.set_disabled_by_parent(*entity, false);
            }
        }
        for entity in &entities {
            if self.get::<crate::hierarchy::Parent>(*entity).is_some() {
                self.set_disabled_by_parent(*entity, false);
            }
        }

        for entity in entities {
            if self.get::<Disabled>(entity).is_some() {
                self.propagate_disabled(entity);
            }
        }
    }

    pub fn is_active_in_hierarchy(&self, entity: Entity) -> bool {
        self.is_alive(entity)
            && self.get::<Disabled>(entity).is_none()
            && !self.is_disabled_by_parent(entity)
    }

    fn disable_entity(&mut self, entity: Entity) {
        self.register_clonable_component::<Disabled>("Disabled");
        self.insert(entity, Disabled);
        self.propagate_disabled(entity);
    }

    fn enable_entity(&mut self, entity: Entity) {
        self.remove::<Disabled>(entity);
        if !self.is_disabled_by_parent(entity) {
            self.propagate_enabled(entity);
        }
    }

    pub(crate) fn is_disabled_by_parent(&self, entity: Entity) -> bool {
        self.get::<DisabledByParent>(entity)
            .is_some_and(|state| state.0)
    }

    pub(crate) fn set_disabled_by_parent(&mut self, entity: Entity, disabled: bool) {
        self.register_component::<DisabledByParent>("DisabledByParent");
        let current = self.get::<DisabledByParent>(entity).map(|state| state.0);
        match current {
            Some(current) if current == disabled => {}
            Some(_) => {
                self.get_component_mut::<DisabledByParent>(entity)
                    .expect("inherited disabled state must remain present")
                    .0 = disabled;
            }
            None => self.insert(entity, DisabledByParent(disabled)),
        }
    }

    pub(crate) fn propagate_disabled(&mut self, entity: Entity) {
        let mut visited = HashSet::from([entity]);
        let mut stack: Vec<Entity> = self
            .get_component::<Children>(entity)
            .map(|children| children.0.iter().rev().copied().collect())
            .unwrap_or_default();

        while let Some(child) = stack.pop() {
            if !self.is_alive(child) || !visited.insert(child) {
                continue;
            }
            self.set_disabled_by_parent(child, true);
            if let Some(children) = self.get_component::<Children>(child) {
                stack.extend(children.0.iter().rev().copied());
            }
        }
    }

    pub(crate) fn propagate_enabled(&mut self, entity: Entity) {
        let mut visited = HashSet::from([entity]);
        let mut stack: Vec<Entity> = self
            .get_component::<Children>(entity)
            .map(|children| children.0.iter().rev().copied().collect())
            .unwrap_or_default();

        while let Some(child) = stack.pop() {
            if !self.is_alive(child) || !visited.insert(child) {
                continue;
            }
            self.set_disabled_by_parent(child, false);
            if self.get::<Disabled>(child).is_some() {
                continue;
            }
            if let Some(children) = self.get_component::<Children>(child) {
                stack.extend(children.0.iter().rev().copied());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hierarchy::{Children, Parent};

    fn inherited_disabled(world: &World, entity: Entity) -> bool {
        world
            .get::<DisabledByParent>(entity)
            .is_some_and(|state| state.0)
    }

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        world.register_clonable_component::<Disabled>("Disabled");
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
        assert!(inherited_disabled(&world, child));
        assert!(inherited_disabled(&world, grandchild));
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
        assert!(!inherited_disabled(&world, child));
        assert!(!inherited_disabled(&world, grandchild));
    }

    #[test]
    fn child_with_own_disabled_clears_stale_inherited_state_when_parent_enables() {
        let mut world = setup_world();
        let parent = world.spawn();
        let child = world.spawn();

        world.set_parent(child, parent);

        world.set_active(parent, false);
        assert!(inherited_disabled(&world, child));

        world.set_active(child, false);
        assert!(world.get::<Disabled>(child).is_some());

        world.set_active(parent, true);

        assert!(world.get::<Disabled>(parent).is_none());
        assert!(world.get::<Disabled>(child).is_some());
        assert!(!inherited_disabled(&world, child));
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
        assert!(inherited_disabled(&world, level1));
        assert!(inherited_disabled(&world, level2));
        assert!(inherited_disabled(&world, level3));

        world.set_active(root, true);

        assert!(world.get::<Disabled>(root).is_none());
        assert!(!inherited_disabled(&world, level1));
        assert!(!inherited_disabled(&world, level2));
        assert!(!inherited_disabled(&world, level3));
    }

    #[test]
    fn propagate_active_hierarchy_rebuilds_derived_markers() {
        let mut world = setup_world();
        let parent = world.spawn();
        let child = world.spawn();
        let grandchild = world.spawn();

        world.set_parent(child, parent);
        world.set_parent(grandchild, child);
        world.insert(parent, Disabled);

        assert!(!inherited_disabled(&world, child));

        world.propagate_active_hierarchy();

        assert!(!world.is_active_in_hierarchy(parent));
        assert!(inherited_disabled(&world, child));
        assert!(inherited_disabled(&world, grandchild));

        world.remove::<Disabled>(parent);
        world.propagate_active_hierarchy();

        assert!(world.is_active_in_hierarchy(parent));
        assert!(world.is_active_in_hierarchy(child));
        assert!(world.is_active_in_hierarchy(grandchild));
    }

    #[test]
    fn hierarchy_toggles_do_not_move_descendants_between_archetypes() {
        let mut world = setup_world();
        let root = world.spawn();
        let child = world.spawn();
        let grandchild = world.spawn();
        world.set_parent(child, root);
        world.set_parent(grandchild, child);

        let child_archetype = world.entity_meta(child).archetype_id;
        let grandchild_archetype = world.entity_meta(grandchild).archetype_id;
        for _ in 0..64 {
            world.set_active(root, false);
            world.set_active(root, true);
        }

        assert_eq!(world.entity_meta(child).archetype_id, child_archetype);
        assert_eq!(
            world.entity_meta(grandchild).archetype_id,
            grandchild_archetype
        );
    }

    #[test]
    fn active_filter_reads_row_local_inherited_state() {
        let mut world = setup_world();
        let root = world.spawn();
        let child = world.spawn();
        world.set_parent(child, root);

        let mut active = Vec::new();
        world.query_each::<Entity, Active>(|entity| active.push(entity));
        assert!(active.contains(&root));
        assert!(active.contains(&child));

        world.set_active(root, false);
        active.clear();
        world.query_each::<Entity, Active>(|entity| active.push(entity));
        assert!(!active.contains(&root));
        assert!(!active.contains(&child));

        let conflicting_query = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            world.query_each_mut::<&mut DisabledByParent, Active>(|_| {});
        }));
        assert!(conflicting_query.is_err());
    }
}
