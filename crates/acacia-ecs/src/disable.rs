use acacia_core::__private::collections::HashSet;
use alloc::vec::Vec;

use acacia_core::Entity;
use acacia_derive::Component;
use serde::{Deserialize, Serialize};

use crate::archetype::{ArchetypeTable, RowActivity};
use crate::change_detection::ChangeRead;
use crate::hierarchy::Children;
use crate::query::filter::QueryFilter;
use crate::world::World;

/// Marker: entity's own active state is false (ActiveSelf=false).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Component)]
pub struct Disabled;

/// Query filter: include only entities active in the hierarchy.
pub struct Active;

pub struct ActiveFetch<'w> {
    activity: &'w RowActivity,
}

impl QueryFilter for Active {
    type Fetch<'w> = ActiveFetch<'w>;

    fn matches_archetype(table: &ArchetypeTable) -> bool {
        !table.is_self_disabled()
    }

    fn init_fetch(table: &ArchetypeTable) -> Self::Fetch<'_> {
        ActiveFetch {
            activity: table.activity(),
        }
    }

    fn matches_chunk(fetch: &Self::Fetch<'_>, chunk: usize, _read: ChangeRead) -> bool {
        !fetch.activity.chunk_inherited_inactive(chunk)
    }

    fn matches_row(fetch: &Self::Fetch<'_>, row: usize, _read: ChangeRead) -> bool {
        !fetch.activity.inherited_inactive(row)
    }
}

/// An entity whose activity in the hierarchy changed inside a change window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActivityChange {
    pub entity: Entity,
    /// Whether the entity is active in the hierarchy at the end of the window.
    pub active: bool,
    /// Whether the entity was despawned. Despawned entities are not active.
    pub despawned: bool,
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

    /// Recompute every entity's inherited activity from the authored
    /// `Disabled` markers currently present in the world.
    pub fn propagate_active_hierarchy(&mut self) {
        let entities: Vec<Entity> = self.all_entities().collect();
        let mut inherited_inactive = HashSet::new();
        for entity in &entities {
            if self.get::<Disabled>(*entity).is_some() {
                inherited_inactive.extend(self.collect_descendants(*entity));
            }
        }
        for entity in entities {
            self.set_disabled_by_parent(entity, inherited_inactive.contains(&entity));
        }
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

    pub(crate) fn propagate_disabled(&mut self, entity: Entity) {
        for descendant in self.collect_descendants(entity) {
            self.set_disabled_by_parent(descendant, true);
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
