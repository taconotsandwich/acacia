//! Reciprocal Velocity Obstacle (RVO / ORCA) local avoidance simulation.
//! Foundation provides the public API surface; the rvo fan-out branch fills
//! in ORCA half-plane construction and the linear program solver.

pub mod linear_program;
pub mod orca;

use acacia_core::Entity;
use acacia_ecs::Resource;
use glam::Vec2;
use hashbrown::HashMap;

/// Per-agent RVO state. Internal to the simulation; the public surface goes
/// through [`RvoSimulation`].
#[derive(Clone, Debug)]
#[allow(dead_code)] // foundation stub fields read by the rvo branch
pub(crate) struct RvoAgent {
    pub(crate) id: Entity,
    pub(crate) position: Vec2, // XZ plane projection
    pub(crate) velocity: Vec2,
    pub(crate) preferred_velocity: Vec2,
    pub(crate) radius: f32,
    pub(crate) max_speed: f32,
    /// Number of nearby agents to consider for avoidance.
    pub(crate) max_neighbors: u32,
    /// Distance within which to consider neighbors.
    pub(crate) neighbor_distance: f32,
}

/// Public parameters for adding an agent to the RVO simulation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RvoAgentParams {
    /// Agent radius for avoidance computations.
    pub radius: f32,
    /// Maximum permitted speed.
    pub max_speed: f32,
    /// Number of nearby agents to consider for avoidance.
    pub max_neighbors: u32,
    /// Distance within which to consider neighbors.
    pub neighbor_distance: f32,
}

impl Default for RvoAgentParams {
    fn default() -> Self {
        Self {
            radius: 0.5,
            max_speed: 3.5,
            max_neighbors: 8,
            neighbor_distance: 5.0,
        }
    }
}

/// Reciprocal Velocity Obstacle simulation for local agent avoidance.
///
/// Foundation provides a stub `step` that no-ops and `get_velocity` that
/// returns `Vec2::ZERO`. The rvo fan-out branch implements ORCA half-plane
/// computation and the LP velocity selection.
#[derive(Clone, Debug)]
pub struct RvoSimulation {
    pub(crate) agents: Vec<RvoAgent>,
    pub(crate) agent_index: HashMap<Entity, usize>,
    /// Time horizon for avoidance computation (seconds).
    pub time_horizon: f32,
    /// Time horizon for obstacle avoidance (seconds).
    pub obstacle_time_horizon: f32,
}

impl RvoSimulation {
    /// Construct a new RVO simulation with default time horizons (1.5 s for
    /// agents, 0.5 s for obstacles).
    pub fn new() -> Self {
        Self {
            agents: Vec::new(),
            agent_index: HashMap::new(),
            time_horizon: 1.5,
            obstacle_time_horizon: 0.5,
        }
    }

    /// Add an agent to the simulation. Returns the agent's index in the
    /// internal vector (stable until [`Self::remove_agent`] is called).
    pub fn add_agent(&mut self, entity: Entity, params: RvoAgentParams) -> usize {
        let index = self.agents.len();
        self.agents.push(RvoAgent {
            id: entity,
            position: Vec2::ZERO,
            velocity: Vec2::ZERO,
            preferred_velocity: Vec2::ZERO,
            radius: params.radius,
            max_speed: params.max_speed,
            max_neighbors: params.max_neighbors,
            neighbor_distance: params.neighbor_distance,
        });
        self.agent_index.insert(entity, index);
        index
    }

    /// Remove an agent from the simulation. No-ops if the entity is not
    /// registered.
    pub fn remove_agent(&mut self, entity: Entity) {
        if let Some(index) = self.agent_index.remove(&entity) {
            self.agents.swap_remove(index);
            // Fix the index map if a swap happened.
            if index < self.agents.len() {
                let swapped = self.agents[index].id;
                self.agent_index.insert(swapped, index);
            }
        }
    }

    /// Set the preferred velocity for an agent. No-ops if the entity is not
    /// registered.
    pub fn set_preferred_velocity(&mut self, entity: Entity, velocity: Vec2) {
        if let Some(&index) = self.agent_index.get(&entity) {
            if let Some(agent) = self.agents.get_mut(index) {
                agent.preferred_velocity = velocity;
            }
        }
    }

    /// Run one avoidance step. Foundation stub: no-op. The rvo branch will
    /// implement ORCA half-plane construction and LP velocity selection.
    pub fn step(&mut self, _dt: f32) {
        // Foundation stub: intentionally empty.
    }

    /// Return the computed avoidance velocity for an agent.
    ///
    /// Foundation stub: returns `Some(Vec2::ZERO)` if the agent is
    /// registered, `None` otherwise.
    pub fn get_velocity(&self, entity: Entity) -> Option<Vec2> {
        if self.agent_index.contains_key(&entity) {
            Some(Vec2::ZERO)
        } else {
            None
        }
    }

    /// Number of agents currently registered with the simulation.
    pub fn agent_count(&self) -> usize {
        self.agents.len()
    }
}

impl Default for RvoSimulation {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for RvoSimulation {}
