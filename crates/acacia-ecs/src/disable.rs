use acacia_core::__private::collections::HashSet;
use alloc::vec::Vec;

use acacia_core::ComponentTypeId;
use acacia_core::Entity;
use acacia_derive::Component;
use serde::{Deserialize, Serialize};

use crate::archetype::ArchetypeTable;
use crate::borrow::Borrow;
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
    disabled_by_parent: Option<Borrow<'w, [DisabledByParent]>>,
}

impl QueryFilter for Active {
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
        let mut visited = HashSet::new();
        visited.insert(entity);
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
        let mut visited = HashSet::new();
        visited.insert(entity);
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
#[path = "tests/disable/mod.rs"]
mod tests;
