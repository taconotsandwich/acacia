//! Entity-stable replication ticks.
//!
//! Replication owns a wrapping network tick and nonwrapping ECS change identity
//! per `(entity, replicated component type)`. Entity keys remain stable across
//! archetype moves and swap-removes, preserving retransmission state until
//! every connection acknowledges the update.

use std::collections::{HashMap, HashSet};

use acacia_core::{ComponentTypeId, Entity, Resource};
use acacia_ecs::ChangeCursor;

use crate::replication::wire::ReplicatedTypeId;

pub struct ReplicationClock {
    tick: u32,
}

impl ReplicationClock {
    pub(crate) fn new() -> Self {
        Self { tick: 0 }
    }

    pub fn advance(&mut self) -> u32 {
        self.tick = self.tick.wrapping_add(1);
        if self.tick == 0 {
            self.tick = 1;
        }
        self.tick
    }

    pub fn current(&self) -> u32 {
        self.tick
    }
}

impl Default for ReplicationClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for ReplicationClock {}

pub struct ReplicationTicks {
    by_entity: HashMap<(Entity, ComponentTypeId), ReplicationTickState>,
    wire_to_rust: HashMap<ReplicatedTypeId, ComponentTypeId>,
}

#[derive(Clone, Copy)]
struct ReplicationTickState {
    tick: u32,
    change_identity: ChangeCursor,
}

impl ReplicationTicks {
    pub(crate) fn new() -> Self {
        Self {
            by_entity: HashMap::new(),
            wire_to_rust: HashMap::new(),
        }
    }

    pub fn register_wire_id(&mut self, wire: ReplicatedTypeId, rust: ComponentTypeId) {
        self.wire_to_rust.insert(wire, rust);
    }

    pub fn rust_id_for(&self, wire: ReplicatedTypeId) -> Option<ComponentTypeId> {
        self.wire_to_rust.get(&wire).copied()
    }

    pub(crate) fn mark_changed(
        &mut self,
        entity: Entity,
        component: ComponentTypeId,
        tick: u32,
        change_identity: ChangeCursor,
    ) {
        self.by_entity.insert(
            (entity, component),
            ReplicationTickState {
                tick,
                change_identity,
            },
        );
    }

    pub fn get(&self, entity: Entity, component: ComponentTypeId) -> u32 {
        self.by_entity
            .get(&(entity, component))
            .map(|state| state.tick)
            .unwrap_or(0)
    }

    pub(crate) fn change_identity(
        &self,
        entity: Entity,
        component: ComponentTypeId,
    ) -> ChangeCursor {
        self.by_entity
            .get(&(entity, component))
            .map(|state| state.change_identity)
            .unwrap_or(ChangeCursor::START)
    }

    pub(crate) fn retain_membership(&mut self, membership: &HashSet<(Entity, ComponentTypeId)>) {
        self.by_entity.retain(|key, _tick| membership.contains(key));
    }
}

impl Default for ReplicationTicks {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for ReplicationTicks {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_advances_past_zero() {
        let mut clock = ReplicationClock::new();
        assert_eq!(clock.current(), 0);
        assert_eq!(clock.advance(), 1);
        assert_eq!(clock.advance(), 2);
        assert_eq!(clock.current(), 2);
    }

    #[test]
    fn clock_wrap_skips_zero() {
        let mut clock = ReplicationClock { tick: u32::MAX - 1 };

        assert_eq!(clock.advance(), u32::MAX);
        assert_eq!(clock.advance(), 1);
    }

    #[test]
    fn ticks_are_stable_per_entity_and_component() {
        let mut ticks = ReplicationTicks::new();
        let component = ComponentTypeId(7);
        let first = Entity::new(1, 1);
        let second = Entity::new(2, 1);

        ticks.mark_changed(first, component, 10, ChangeCursor::START);
        ticks.mark_changed(second, component, 20, ChangeCursor::START);

        assert_eq!(ticks.get(first, component), 10);
        assert_eq!(ticks.get(second, component), 20);
    }

    #[test]
    fn dead_entity_ticks_are_removed_without_touching_live_entities() {
        let mut ticks = ReplicationTicks::new();
        let component = ComponentTypeId(7);
        let dead = Entity::new(1, 1);
        let live = Entity::new(2, 1);
        ticks.mark_changed(dead, component, 10, ChangeCursor::START);
        ticks.mark_changed(live, component, 20, ChangeCursor::START);

        ticks.retain_membership(&HashSet::from([(live, component)]));

        assert_eq!(ticks.get(dead, component), 0);
        assert_eq!(ticks.get(live, component), 20);
    }

    #[test]
    fn removed_component_tick_is_pruned_from_live_entity() {
        let mut ticks = ReplicationTicks::new();
        let entity = Entity::new(1, 1);
        let retained = ComponentTypeId(7);
        let removed = ComponentTypeId(8);
        ticks.mark_changed(entity, retained, 10, ChangeCursor::START);
        ticks.mark_changed(entity, removed, 20, ChangeCursor::START);

        ticks.retain_membership(&HashSet::from([(entity, retained)]));

        assert_eq!(ticks.get(entity, retained), 10);
        assert_eq!(ticks.get(entity, removed), 0);
    }
}
