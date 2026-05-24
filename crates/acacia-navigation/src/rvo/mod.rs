//! Reciprocal Velocity Obstacle (RVO / ORCA) local avoidance simulation.
//!
//! Public surface: [`RvoSimulation`] holds agents and static obstacles and
//! exposes `step(dt)` which performs one iteration of ORCA-based velocity
//! selection. Half-plane construction lives in [`orca`]; the 2D/3D linear
//! program solver lives in [`linear_program`]. Both are pure functions and
//! can be unit-tested in isolation.

pub mod linear_program;
pub mod orca;

use acacia_core::Entity;
use acacia_ecs::Resource;
use glam::Vec2;
use hashbrown::HashMap;

use linear_program::{solve_lp_2d, solve_lp_3d_fallback};
use orca::{compute_agent_orca_plane, compute_obstacle_orca_plane, OrcaPlane};

/// Per-agent RVO state. Internal to the simulation; the public surface goes
/// through [`RvoSimulation`].
#[derive(Clone, Debug)]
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
    /// Lower numeric value = higher importance (other agents avoid more).
    pub(crate) priority: u8,
}

/// Static obstacle line segment on the XZ plane. Carving populates this
/// list from navmesh region boundaries; the simulation treats them as
/// immobile walls during ORCA half-plane construction.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ObstacleSegment {
    pub(crate) start: Vec2,
    pub(crate) end: Vec2,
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
    /// Avoidance priority. 0 = highest (others deviate more); 99 = lowest.
    /// Maps to `NavMeshAgent::avoidance_priority` at the ECS layer.
    pub priority: u8,
}

impl Default for RvoAgentParams {
    fn default() -> Self {
        Self {
            radius: 0.5,
            max_speed: 3.5,
            max_neighbors: 8,
            neighbor_distance: 5.0,
            priority: 50,
        }
    }
}

/// Reciprocal Velocity Obstacle simulation for local agent avoidance.
///
/// One call to [`Self::step`] computes new velocities for every registered
/// agent, taking neighbors and registered static obstacles into account.
/// `step` does not integrate positions — the ECS systems branch reads the
/// computed velocities via [`Self::get_velocity`] and updates transforms.
#[derive(Clone, Debug)]
pub struct RvoSimulation {
    pub(crate) agents: Vec<RvoAgent>,
    pub(crate) agent_index: HashMap<Entity, usize>,
    pub(crate) obstacles: Vec<ObstacleSegment>,
    /// Time horizon for agent-vs-agent avoidance computation (seconds).
    pub time_horizon: f32,
    /// Time horizon for agent-vs-obstacle avoidance (seconds). Typically
    /// shorter so agents can hug walls more aggressively.
    pub obstacle_time_horizon: f32,
}

impl RvoSimulation {
    /// Construct a new RVO simulation with default time horizons (1.5 s for
    /// agents, 0.5 s for obstacles).
    pub fn new() -> Self {
        Self {
            agents: Vec::new(),
            agent_index: HashMap::new(),
            obstacles: Vec::new(),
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
            priority: params.priority,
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

    /// Update an agent's position on the XZ plane. ECS callers (the
    /// `nav_mesh_agent_system`) push the agent transform into the simulation
    /// each tick before invoking [`Self::step`].
    pub fn set_position(&mut self, entity: Entity, position: Vec2) {
        if let Some(&index) = self.agent_index.get(&entity) {
            if let Some(agent) = self.agents.get_mut(index) {
                agent.position = position;
            }
        }
    }

    /// Register a static obstacle line segment for avoidance. Carving
    /// populates these from navmesh region boundaries; in tests they can be
    /// added directly to constrain agent motion.
    pub fn add_static_obstacle(&mut self, segment_start: Vec2, segment_end: Vec2) {
        self.obstacles.push(ObstacleSegment {
            start: segment_start,
            end: segment_end,
        });
    }

    /// Clear all registered static obstacles. The carving branch calls this
    /// before pushing a fresh set of obstacles for the new tick.
    pub fn clear_static_obstacles(&mut self) {
        self.obstacles.clear();
    }

    /// Run one avoidance step.
    ///
    /// For each agent: enumerate neighbors within `neighbor_distance` (up
    /// to `max_neighbors`), build ORCA half-planes for each neighbor and for
    /// every registered static obstacle, then solve the 2D LP for the
    /// velocity closest to `preferred_velocity` subject to the half-plane
    /// constraints and `|v| <= max_speed`. Falls back to the 3D safest-
    /// velocity LP if the 2D LP is infeasible.
    ///
    /// `step` does not advance positions; the caller integrates positions
    /// using the computed velocities after this call returns.
    pub fn step(&mut self, _dt: f32) {
        // Snapshot the current velocities so neighbor-pair construction sees
        // a coherent set of "current" velocities (rather than partial updates
        // from already-processed agents in this tick).
        let snapshot: Vec<(Vec2, Vec2, f32, u8)> = self
            .agents
            .iter()
            .map(|a| (a.position, a.velocity, a.radius, a.priority))
            .collect();

        let mut new_velocities: Vec<Vec2> = Vec::with_capacity(self.agents.len());
        for i in 0..self.agents.len() {
            let agent = &self.agents[i];
            let v = self.compute_new_velocity(i, agent, &snapshot);
            new_velocities.push(v);
        }
        for (i, v) in new_velocities.into_iter().enumerate() {
            self.agents[i].velocity = v;
        }
    }

    /// Return the most recently computed avoidance velocity for an agent.
    /// Returns `None` if the entity is not registered.
    pub fn get_velocity(&self, entity: Entity) -> Option<Vec2> {
        self.agent_index
            .get(&entity)
            .and_then(|&i| self.agents.get(i).map(|a| a.velocity))
    }

    /// Return the agent's most recently published preferred velocity (the
    /// pre-ORCA goal vector). Returns `None` if the entity is not registered.
    pub fn get_preferred_velocity(&self, entity: Entity) -> Option<Vec2> {
        self.agent_index
            .get(&entity)
            .and_then(|&i| self.agents.get(i).map(|a| a.preferred_velocity))
    }

    /// Number of agents currently registered with the simulation.
    pub fn agent_count(&self) -> usize {
        self.agents.len()
    }

    /// Inner helper: compute the new velocity for agent `i` against the
    /// given snapshot of all other agents (current positions, velocities,
    /// radii, priorities).
    fn compute_new_velocity(
        &self,
        i: usize,
        agent: &RvoAgent,
        snapshot: &[(Vec2, Vec2, f32, u8)],
    ) -> Vec2 {
        let max_neighbors = agent.max_neighbors as usize;
        let neighbor_dist_sq = agent.neighbor_distance * agent.neighbor_distance;

        // Brute-force neighbor sweep: collect (distance_squared, index) pairs
        // for all agents within `neighbor_distance`, then truncate to the
        // closest `max_neighbors`.
        let mut neighbors: Vec<(f32, usize)> = Vec::with_capacity(snapshot.len());
        for (j, other) in snapshot.iter().enumerate() {
            if j == i {
                continue;
            }
            let d2 = (other.0 - agent.position).length_squared();
            if d2 <= neighbor_dist_sq {
                neighbors.push((d2, j));
            }
        }
        if neighbors.len() > max_neighbors {
            // Partial-sort by distance.
            neighbors.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            neighbors.truncate(max_neighbors);
        }

        // Build half-planes. Obstacle planes come first because the obstacle
        // time horizon is typically shorter and the resulting constraints are
        // tighter; ordering also matches the RVO2 reference where the LP
        // processes obstacles before agents.
        let mut planes: Vec<OrcaPlane> = Vec::with_capacity(neighbors.len() + self.obstacles.len());
        for obs in &self.obstacles {
            if let Some(plane) = compute_obstacle_orca_plane(
                agent.position,
                agent.velocity,
                agent.radius,
                obs.start,
                obs.end,
                self.obstacle_time_horizon,
            ) {
                planes.push(plane);
            }
        }
        for &(_, j) in &neighbors {
            let (other_pos, other_vel, other_radius, other_priority) = snapshot[j];
            let share = priority_share(agent.priority, other_priority);
            let plane = compute_agent_orca_plane(
                agent.position,
                agent.velocity,
                agent.radius,
                other_pos,
                other_vel,
                other_radius,
                self.time_horizon,
                share,
            );
            planes.push(plane);
        }

        // Solve the LP. On infeasibility fall back to the 3D safest velocity.
        match solve_lp_2d(&planes, agent.preferred_velocity, agent.max_speed) {
            Ok(v) => v,
            Err(infeasible_start) => {
                solve_lp_3d_fallback(&planes, infeasible_start, agent.max_speed)
            }
        }
    }
}

impl Default for RvoSimulation {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for RvoSimulation {}

/// Compute the priority-weighted share of the avoidance displacement borne
/// by the "self" agent.
///
/// Spec §7: lower numeric `priority` = more important; "an agent with
/// priority 0 barely adjusts its velocity". In ORCA, the half-plane
/// `n . (v - (v_self + share * u)) >= 0` becomes more permissive (allows
/// the current preferred velocity) as `share` increases toward 1. A
/// high-importance self therefore needs a HIGH share, so we take
/// `share_self = priority_other / (priority_self + priority_other)`:
/// a low `priority_self` (high importance) pushes `share_self` toward 1
/// and the burden onto the other agent.
///
/// When both priorities are zero we fall back to the symmetric reciprocal
/// 0.5 to keep the classical ORCA reciprocity intact.
fn priority_share(priority_self: u8, priority_other: u8) -> f32 {
    let s = priority_self as f32;
    let o = priority_other as f32;
    let total = s + o;
    if total <= 0.0 {
        0.5
    } else {
        o / total
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priority_share_equal_priorities_returns_half() {
        assert!((priority_share(50, 50) - 0.5).abs() < 1e-6);
        assert!((priority_share(99, 99) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn priority_share_high_importance_self_gets_permissive_plane() {
        // Spec §7: priority 0 = "barely adjusts its velocity"; priority 99
        // = adjusts the most. The ORCA half-plane is more permissive when
        // `share` is high (the plane offset is pushed further along the
        // avoidance direction). With `share = priority_other / (sum)`, the
        // share is high when self priority is low (high importance).
        let s = priority_share(0, 99);
        assert!(
            s > 0.95,
            "priority-0 self should have permissive plane; got {s}"
        );

        let s = priority_share(99, 0);
        assert!(
            s < 0.05,
            "priority-99 self should have restrictive plane; got {s}"
        );
    }
}
