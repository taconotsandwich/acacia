//! Reciprocal Velocity Obstacle (RVO / ORCA) local avoidance simulation.
//!
//! Public surface: [`RvoSimulation`] holds agents and static obstacles and
//! exposes `step(dt)` which performs one iteration of ORCA-based velocity
//! selection. Half-plane construction lives in [`orca`]; the 2D/3D linear
//! program solver lives in [`linear_program`]. Both are pure functions and
//! can be unit-tested in isolation.

pub(crate) mod kdtree;
pub mod linear_program;
pub mod orca;

use acacia_core::Entity;
use acacia_ecs::Resource;
use glam::Vec2;
use hashbrown::HashMap;

use kdtree::KdTree2D;
use linear_program::{solve_lp_2d, solve_lp_3d_fallback};
use orca::{compute_agent_orca_plane, compute_obstacle_orca_plane, AgentKinematics, OrcaPlane};

/// Number of consecutive ticks an agent must be "stuck" (near-zero actual
/// velocity while wanting a non-zero preferred velocity) before the
/// deadlock-escape perturbation engages. At the default 60 Hz fixed step,
/// 60 ticks = 1 second of being immobilized.
///
/// Spec §13 documents that ORCA global deadlock-freedom is not provable for
/// arbitrary crowd configurations. The stuck-tick counter is a heuristic
/// mitigation only: it observes the symptom (no progress) and applies a
/// deterministic angular perturbation to the LP input until the agent
/// escapes. It is not a proof of progress.
pub const STUCK_THRESHOLD: u32 = 60;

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
    /// Consecutive ticks the agent has been stuck (actual velocity
    /// near-zero while preferred velocity is non-zero). Resets to 0 once
    /// the agent actually moves. See [`STUCK_THRESHOLD`].
    pub(crate) stuck_ticks: u32,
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
    /// Maps to a dimension-owned agent's avoidance priority at the ECS layer.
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
            stuck_ticks: 0,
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
    /// After computing new velocities, each agent's `stuck_ticks` counter
    /// is updated: incremented when the resulting velocity is near-zero
    /// despite a non-zero preferred velocity, otherwise reset. Once the
    /// counter exceeds [`STUCK_THRESHOLD`] subsequent ticks apply a
    /// deterministic angular perturbation to the agent's preferred velocity
    /// (LP input only; stored preferred velocity is untouched) to bias the
    /// LP toward a different feasible direction and break rotational
    /// deadlocks. This is a mitigation, not a proof of global progress --
    /// see [`STUCK_THRESHOLD`] and spec §13.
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

        // Build a static 2D kd-tree over current agent positions. Rebuilt
        // every tick; positions move and a fully incremental tree is not
        // worth the complexity for typical crowd sizes. Cost is O(n log n)
        // per build and O(log n + k) per per-agent query, replacing the
        // previous O(n^2) brute-force pairwise scan.
        let positions: Vec<(Vec2, usize)> = snapshot
            .iter()
            .enumerate()
            .map(|(idx, entry)| (entry.0, idx))
            .collect();
        let tree = KdTree2D::build(&positions);

        let mut new_velocities: Vec<Vec2> = Vec::with_capacity(self.agents.len());
        for i in 0..self.agents.len() {
            let agent = &self.agents[i];
            let v = self.compute_new_velocity(i, agent, &snapshot, &tree);
            new_velocities.push(v);
        }
        for (i, v) in new_velocities.into_iter().enumerate() {
            self.agents[i].velocity = v;
            // Update the stuck counter after committing the new velocity.
            // "Stuck" = barely moving (|v| < 10% max_speed) while the
            // agent wants to move (|preferred_v| >= 10% max_speed).
            let agent = &mut self.agents[i];
            let actual_speed = agent.velocity.length();
            let preferred_speed = agent.preferred_velocity.length();
            let speed_floor = 0.1 * agent.max_speed;
            if actual_speed < speed_floor && preferred_speed >= speed_floor {
                agent.stuck_ticks = agent.stuck_ticks.saturating_add(1);
            } else {
                agent.stuck_ticks = 0;
            }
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

    /// Returns `true` if the agent has been stuck (near-zero actual velocity
    /// while preferred velocity is non-zero) for more than [`STUCK_THRESHOLD`]
    /// consecutive `step` invocations. While stuck, the simulation applies a
    /// deterministic angular perturbation to the agent's preferred velocity
    /// when solving the LP each tick, sweeping through 8 candidate
    /// directions until the agent escapes. Returns `false` if the entity is
    /// not registered.
    pub fn is_stuck(&self, entity: Entity) -> bool {
        self.agent_index
            .get(&entity)
            .and_then(|&i| self.agents.get(i))
            .is_some_and(|a| a.stuck_ticks > STUCK_THRESHOLD)
    }

    /// Inner helper: compute the new velocity for agent `i` against the
    /// given snapshot of all other agents (current positions, velocities,
    /// radii, priorities) and the prebuilt position kd-tree.
    fn compute_new_velocity(
        &self,
        i: usize,
        agent: &RvoAgent,
        snapshot: &[(Vec2, Vec2, f32, u8)],
        tree: &KdTree2D,
    ) -> Vec2 {
        let max_neighbors = agent.max_neighbors as usize;

        // Kd-tree neighbor lookup. Asking for `usize::MAX` is equivalent to
        // "give me every hit" and lets us mirror the brute-force ordering
        // semantics below. Returned hits are sorted ascending by distance
        // with agent-index tie-breaks; we re-sort below to keep parity
        // with the previous brute-force iteration order when no truncation
        // is needed (the LP is sensitive to half-plane order).
        let mut hits = tree.query_radius(agent.position, agent.neighbor_distance, usize::MAX, i);
        let neighbors: Vec<(f32, usize)> = if hits.len() > max_neighbors {
            // Match brute-force: when we must cap, keep the closest agents
            // (already sorted by distance with index tie-breaks) and
            // truncate.
            hits.truncate(max_neighbors);
            hits.into_iter().map(|(idx, d)| (d * d, idx)).collect()
        } else {
            // Match brute-force: when no truncation is needed, the
            // pairwise scan emitted neighbors in agent-index ascending
            // order. Re-sort to that ordering so the LP processes
            // half-planes in the same sequence as before this change,
            // preserving snapshot tests byte-for-byte.
            hits.sort_by(|a, b| a.0.cmp(&b.0));
            hits.into_iter().map(|(idx, d)| (d * d, idx)).collect()
        };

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
                AgentKinematics {
                    position: agent.position,
                    velocity: agent.velocity,
                    radius: agent.radius,
                },
                AgentKinematics {
                    position: other_pos,
                    velocity: other_vel,
                    radius: other_radius,
                },
                self.time_horizon,
                share,
            );
            planes.push(plane);
        }

        // Deadlock-escape mitigation. When the agent has been stuck for
        // longer than `STUCK_THRESHOLD` ticks, rotate the preferred velocity
        // by a deterministic angle that sweeps 0, 45, 90, ... 315 degrees
        // over successive ticks. The stored preferred velocity is unchanged;
        // this only biases the LP input so the solver explores alternative
        // feasible directions and the rotational symmetry breaks. Once the
        // agent moves (stuck_ticks resets), the perturbation disengages and
        // the LP receives the original preferred velocity again.
        //
        // This is a heuristic mitigation, not a proof of global progress.
        // Pathological configurations may still fail to converge -- spec §13
        // documents that ORCA global deadlock-freedom is outside the
        // verification boundary.
        let lp_preferred = if agent.stuck_ticks > STUCK_THRESHOLD {
            let step_index = agent.stuck_ticks - STUCK_THRESHOLD - 1;
            let angle = (step_index % 8) as f32 * (std::f32::consts::PI / 4.0);
            rotate_vec2(agent.preferred_velocity, angle)
        } else {
            agent.preferred_velocity
        };

        // Solve the LP. On infeasibility fall back to the 3D safest velocity.
        match solve_lp_2d(&planes, lp_preferred, agent.max_speed) {
            Ok(v) => v,
            Err(infeasible_start) => {
                solve_lp_3d_fallback(&planes, infeasible_start, agent.max_speed)
            }
        }
    }
}

/// Rotate a 2D vector counter-clockwise by `angle` radians. Used by the
/// deadlock-escape perturbation to sweep through candidate preferred
/// directions deterministically. Pure function; no randomness, so snapshot
/// tests stay stable.
fn rotate_vec2(v: Vec2, angle: f32) -> Vec2 {
    let (sin, cos) = angle.sin_cos();
    Vec2::new(v.x * cos - v.y * sin, v.x * sin + v.y * cos)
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
