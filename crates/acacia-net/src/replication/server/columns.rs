use std::collections::HashSet;

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::{ChangeRead, World};

use super::membership::ServerEmitWork;

/// The entities that hold one component, kept from one emit to the next.
///
/// The stamps of the column tell which entities gained the component. No stamp
/// is left of one that lost it: only the number of rows tells that there is one.
pub(super) struct FollowedColumn {
    component: ComponentTypeId,
    holders: HashSet<Entity>,
}

impl FollowedColumn {
    pub(super) fn new(component: ComponentTypeId) -> Self {
        Self {
            component,
            holders: HashSet::new(),
        }
    }

    pub(super) const fn component(&self) -> ComponentTypeId {
        self.component
    }

    /// The entities that gained or lost the component in `read`, and with
    /// `writes` also those whose component was written.
    pub(super) fn follow(
        &mut self,
        world: &World,
        read: ChangeRead,
        writes: bool,
        work: &mut ServerEmitWork,
    ) -> Vec<Entity> {
        let mut touched = Vec::new();
        for change in world.iter_component_changes_by_id(self.component, read) {
            if change.added {
                self.holders.insert(change.entity);
            }
            if change.added || writes {
                touched.push(change.entity);
            }
        }
        // Every holder of the world is in `holders` by now, so equal numbers
        // mean equal sets.
        let rows = rows_with(world, self.component);
        if self.holders.len() != rows {
            for change in world.iter_activity_changes(read) {
                if change.despawned && self.holders.remove(&change.entity) {
                    touched.push(change.entity);
                }
            }
        }
        if self.holders.len() != rows {
            work.column_holders_walked += self.holders.len();
            self.holders.retain(|entity| {
                let holds = world.has_component_by_id(*entity, self.component);
                if !holds {
                    touched.push(*entity);
                }
                holds
            });
        }
        touched
    }
}

/// The number of entities that hold `component`.
pub(super) fn rows_with(world: &World, component: ComponentTypeId) -> usize {
    world
        .archetypes()
        .tables()
        .filter(|table| table.has_component(component))
        .map(|table| table.len())
        .sum()
}
