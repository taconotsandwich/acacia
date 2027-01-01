//! Agent type definition for navigation. An agent type describes the physical
//! characteristics (radius, height, step height, slope) of a class of
//! navigating entities. Each agent type bakes its own navmesh layer.

use serde::{Deserialize, Serialize};

/// Names an agent type: the navmesh layer its agents bake into and find
/// paths over. The default, 0, is the built-in humanoid type.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NavAgentTypeId(u32);

impl NavAgentTypeId {
    /// The agent type numbered `value` in the project's navigation settings.
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    /// The number the navigation settings give this agent type.
    pub const fn value(self) -> u32 {
        self.0
    }
}

/// Physical characteristics of a navigating entity. Drives navmesh baking and
/// path-following constraints. Multiple agent types can coexist in a scene.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentType {
    /// Unique identifier for this agent type.
    pub id: NavAgentTypeId,
    /// Human-readable name (e.g., "Humanoid", "Vehicle").
    pub name: String,
    /// Agent radius in world units. Determines navmesh erosion distance from walls.
    pub radius: f32,
    /// Agent height in world units. Determines minimum clearance for walkable space.
    pub height: f32,
    /// Maximum step height the agent can climb without a ramp.
    pub step_height: f32,
    /// Maximum walkable slope angle in radians.
    pub max_slope: f32,
}

impl Default for AgentType {
    fn default() -> Self {
        Self {
            id: NavAgentTypeId::default(),
            name: "Humanoid".to_string(),
            radius: 0.5,
            height: 2.0,
            step_height: 0.4,
            max_slope: 0.785,
        }
    }
}

#[cfg(test)]
#[path = "tests/agent_type/mod.rs"]
mod tests;
