//! Per-dimension ownership of agents in the shared RVO simulation.

use core::marker::PhantomData;

use acacia_core::Entity;
use acacia_ecs::Resource;
use hashbrown::HashSet;

use super::RvoSimulation;

/// The agents that one agent component type `A` keeps in the shared
/// [`RvoSimulation`].
///
/// 2D and 3D agents avoid each other in one simulation, so neither dimension
/// may sweep it on its own. Each agent system instead marks the agents it
/// drives this tick, and [`Self::release_undriven`] removes the ones it drove
/// last tick but not this one: their component was disabled or removed, the
/// entity went inactive or was despawned, or the agent opted out of
/// avoidance.
pub struct RvoAgentRegistry<A> {
    registered: HashSet<Entity>,
    driven: HashSet<Entity>,
    _agent: PhantomData<fn() -> A>,
}

impl<A> Default for RvoAgentRegistry<A> {
    fn default() -> Self {
        Self {
            registered: HashSet::new(),
            driven: HashSet::new(),
            _agent: PhantomData,
        }
    }
}

impl<A: 'static> Resource for RvoAgentRegistry<A> {}

impl<A> RvoAgentRegistry<A> {
    /// Keep `entity` in the simulation for this tick.
    pub fn drive(&mut self, entity: Entity) {
        self.driven.insert(entity);
    }

    /// Remove every agent driven last tick but not this one, and start the
    /// next tick.
    pub fn release_undriven(&mut self, rvo: &mut RvoSimulation) {
        for entity in self.registered.difference(&self.driven) {
            rvo.remove_agent(*entity);
        }
        core::mem::swap(&mut self.registered, &mut self.driven);
        self.driven.clear();
    }
}

#[cfg(test)]
#[path = "../tests/rvo/registry/mod.rs"]
mod tests;
