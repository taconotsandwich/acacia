//! Agent type definition for navigation. An agent type describes the physical
//! characteristics (radius, height, step height, slope) of a class of
//! navigating entities. Each agent type bakes its own navmesh layer.

use serde::{Deserialize, Serialize};

/// Physical characteristics of a navigating entity. Drives navmesh baking and
/// path-following constraints. Multiple agent types can coexist in a scene.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentType {
    /// Unique identifier for this agent type.
    pub id: u32,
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
            id: 0,
            name: "Humanoid".to_string(),
            radius: 0.5,
            height: 2.0,
            step_height: 0.4,
            max_slope: 0.785,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_agent_type_matches_spec() {
        let agent = AgentType::default();
        assert_eq!(agent.id, 0);
        assert_eq!(agent.name, "Humanoid");
        assert!((agent.radius - 0.5).abs() < f32::EPSILON);
        assert!((agent.height - 2.0).abs() < f32::EPSILON);
        assert!((agent.step_height - 0.4).abs() < f32::EPSILON);
        assert!((agent.max_slope - 0.785).abs() < f32::EPSILON);
    }
}
