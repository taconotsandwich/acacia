//! Shared agent runtime state, steering, and RVO integration helpers for 2D
//! and 3D navigation agents.

use acacia_app::Time;
use acacia_core::Entity;
use acacia_ecs::FixedTimestep;
use glam::Vec2;

use crate::component::NavAgentError;
use crate::path::{NavPath, NavPoint};
use crate::rvo::{RvoAgentParams, RvoAgentRegistry, RvoSimulation};

/// Fallback waypoint arrival threshold when an agent's `stopping_distance` is
/// smaller, preventing intermediate corner orbiting.
pub const WAYPOINT_ARRIVE_FALLBACK: f32 = 0.25;

/// Default move threshold before a carved obstacle re-triggers carving.
pub const DEFAULT_CARVE_MOVE_THRESHOLD: f32 = 0.1;

/// Non-serialized runtime navigation state shared by `NavMeshAgent2D` and
/// `NavMeshAgent3D`.
#[derive(Clone, Debug, PartialEq)]
pub struct NavAgentState<V> {
    pub destination: Option<V>,
    pub path: NavPath<V>,
    pub waypoint_index: usize,
    pub velocity: V,
    pub preferred_velocity: V,
    pub has_reached: bool,
    pub path_generation: u32,
    pub pending_move: V,
}

impl<V: NavPoint> Default for NavAgentState<V> {
    fn default() -> Self {
        Self {
            destination: None,
            path: NavPath::empty(),
            waypoint_index: 0,
            velocity: V::default(),
            preferred_velocity: V::default(),
            has_reached: false,
            path_generation: 0,
            pending_move: V::default(),
        }
    }
}

impl<V: NavPoint> NavAgentState<V> {
    /// Sets a new destination, resetting cached path state if it changed, and
    /// answers whether it did. Refuses a target that is not finite.
    pub fn set_destination(&mut self, target: V) -> Result<bool, NavAgentError> {
        if !target.is_finite() {
            return Err(NavAgentError::NotFinite("target"));
        }
        let changed = self.destination != Some(target);
        if changed {
            self.destination = Some(target);
            self.path = NavPath::empty();
            self.waypoint_index = 0;
            self.has_reached = false;
        }
        Ok(changed)
    }

    /// Cancels any active path and resets movement velocities and flags.
    pub fn reset_path(&mut self) {
        self.destination = None;
        self.path = NavPath::empty();
        self.waypoint_index = 0;
        self.has_reached = false;
        self.velocity = V::default();
        self.preferred_velocity = V::default();
    }

    /// Forgets everything the agent was doing, a movement offset still to apply
    /// included: what a teleport leaves behind.
    pub fn reset_motion(&mut self) {
        self.reset_path();
        self.pending_move = V::default();
    }

    /// Accumulates a relative movement offset to apply on the next navigation
    /// integration tick without touching destination or cached path state.
    /// Refuses a delta that is not finite.
    pub fn move_by(&mut self, delta: V) -> Result<(), NavAgentError> {
        if !delta.is_finite() {
            return Err(NavAgentError::NotFinite("delta"));
        }
        self.pending_move = self.pending_move.add(delta);
        Ok(())
    }

    /// Takes and clears the accumulated relative movement offset.
    pub fn take_pending_move(&mut self) -> V {
        std::mem::take(&mut self.pending_move)
    }

    /// Returns the active destination, if any.
    pub fn destination(&self) -> Option<V> {
        self.destination
    }

    /// Returns the currently computed path.
    pub fn path(&self) -> &NavPath<V> {
        &self.path
    }

    /// Returns whether a computed path is available.
    pub fn has_path(&self) -> bool {
        !self.path.is_empty()
    }

    /// Returns whether the agent has an active destination awaiting path
    /// computation and has not already reached it.
    pub fn path_pending(&self) -> bool {
        self.destination.is_some() && self.path.is_empty() && !self.has_reached
    }

    /// Returns post-avoidance velocity.
    pub fn velocity(&self) -> V {
        self.velocity
    }

    /// Returns pre-avoidance steering velocity.
    pub fn desired_velocity(&self) -> V {
        self.preferred_velocity
    }

    /// Returns whether the agent has arrived at its destination.
    pub fn has_reached_destination(&self) -> bool {
        self.has_reached
    }

    /// Returns the navmesh generation observed when `path` was computed.
    pub fn path_generation(&self) -> u32 {
        self.path_generation
    }

    /// Returns summed segment lengths from `waypoint_index` through the end of
    /// the current path.
    pub fn remaining_distance(&self) -> f32 {
        let waypoints = self.path.waypoints();
        if waypoints.is_empty() {
            return 0.0;
        }
        let start = self.waypoint_index.min(waypoints.len().saturating_sub(1));
        waypoints[start..]
            .windows(2)
            .map(|window| window[0].distance(window[1]))
            .sum()
    }
}

/// Computes the simulation timestep for agent steering and RVO integration.
pub fn navigation_delta_secs(time: &Time, fixed_timestep: Option<&FixedTimestep>) -> f32 {
    fixed_timestep
        .map(|timestep| timestep.fixed_delta_secs)
        .filter(|delta| *delta > 0.0)
        .unwrap_or_else(|| time.delta_secs())
        .max(0.0)
}

/// Registers an avoiding agent with `rvo` if needed, and hands over its
/// present settings and its position on the RVO plane.
#[allow(clippy::too_many_arguments)]
pub fn sync_rvo_agent(
    entity: Entity,
    rvo: &mut RvoSimulation,
    registry: &mut RvoAgentRegistry,
    avoidance_enabled: bool,
    radius: f32,
    speed: f32,
    avoidance_priority: u8,
    rvo_pos: Vec2,
) {
    if avoidance_enabled {
        registry.drive(entity);
        let params = RvoAgentParams {
            radius: radius.max(0.0),
            max_speed: speed.max(0.0),
            max_neighbors: 8,
            neighbor_distance: 5.0,
            priority: avoidance_priority,
        };
        if rvo.velocity(entity).is_none() {
            rvo.add_agent(entity, params);
        } else {
            rvo.set_params(entity, params);
        }
    }
    rvo.set_position(entity, rvo_pos);
}

/// Zeros an agent's steering and avoidance velocities.
pub fn stop_agent<V: NavPoint>(state: &mut NavAgentState<V>, entity: Entity, rvo: &mut RvoSimulation) {
    state.velocity = V::default();
    state.preferred_velocity = V::default();
    rvo.set_preferred_velocity(entity, Vec2::ZERO);
}

/// Advances waypoints using `plane_distance`, setting `has_reached` and stopping
/// the agent when within `stopping_distance` of the final waypoint. Returns
/// `true` when the destination was reached.
pub fn advance_agent_waypoints<V: NavPoint>(
    state: &mut NavAgentState<V>,
    agent_pos: V,
    stopping_distance: f32,
    entity: Entity,
    rvo: &mut RvoSimulation,
    plane_distance: impl Fn(V, V) -> f32,
) -> bool {
    let waypoint_threshold = stopping_distance.max(WAYPOINT_ARRIVE_FALLBACK);
    loop {
        let waypoints = state.path.waypoints();
        let last_index = waypoints.len() - 1;
        let index = state.waypoint_index.min(last_index);
        let distance = plane_distance(agent_pos, waypoints[index]);
        if index == last_index {
            if distance <= stopping_distance {
                state.has_reached = true;
                state.destination = None;
                stop_agent(state, entity, rvo);
            }
            break;
        }
        if distance > waypoint_threshold {
            break;
        }
        state.waypoint_index += 1;
    }
    state.has_reached
}

/// Applies optional final-segment auto-braking to target speed.
pub fn auto_braking_speed(
    speed: f32,
    distance: f32,
    stopping_distance: f32,
    auto_braking: bool,
    is_last_waypoint: bool,
) -> f32 {
    let mut preferred_speed = speed;
    if auto_braking && is_last_waypoint {
        preferred_speed *= (distance / stopping_distance.max(1e-3)).clamp(0.0, 1.0);
    }
    preferred_speed.max(0.0)
}

/// Smooths `state.velocity` toward `target_velocity` clamped by
/// `acceleration * dt` and records both `preferred_velocity` and `velocity`.
pub fn steer_agent_velocity<V: NavPoint>(state: &mut NavAgentState<V>, target_velocity: V, acceleration: f32, dt: f32) {
    let max_delta = (acceleration * dt).max(0.0);
    let delta = target_velocity.sub(state.velocity);
    let smoothed = if max_delta > 0.0 && delta.length() > max_delta {
        state.velocity.add(delta.normalized_or_zero().scale(max_delta))
    } else {
        target_velocity
    };
    state.preferred_velocity = smoothed;
    state.velocity = smoothed;
}

/// Shortest signed angular delta (radians in `[-PI, PI]`) from `current` to `target`.
pub fn shortest_angle_delta(current: f32, target: f32) -> f32 {
    let mut delta = target - current;
    while delta > std::f32::consts::PI {
        delta -= std::f32::consts::TAU;
    }
    while delta < -std::f32::consts::PI {
        delta += std::f32::consts::TAU;
    }
    delta
}

/// Steps scalar angle `current` toward `target` by at most `max_step` radians.
pub fn step_angle_toward(current: f32, target: f32, max_step: f32) -> f32 {
    let delta = shortest_angle_delta(current, target);
    if max_step <= 0.0 || delta.abs() <= max_step {
        target
    } else {
        current + delta.signum() * max_step
    }
}

#[cfg(test)]
#[path = "tests/agent/mod.rs"]
mod tests;
