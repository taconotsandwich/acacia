//! Navmesh area definitions. Areas tag polygons with traversal cost
//! multipliers, letting designers steer pathfinding (e.g. prefer roads over
//! grass). Indices 0-2 are built-in; 3-63 are user-defined.

use serde::{Deserialize, Serialize};

/// Built-in area index for walkable terrain (cost 1.0).
pub const AREA_WALKABLE: u8 = 0;

/// Built-in area index for non-walkable terrain (cost 0.0, impassable).
pub const AREA_NOT_WALKABLE: u8 = 1;

/// Built-in area index for jump traversal (cost 2.0).
pub const AREA_JUMP: u8 = 2;

/// Default cost multiplier for the Walkable area.
pub const COST_WALKABLE: f32 = 1.0;

/// Default cost multiplier for the NotWalkable area (impassable).
pub const COST_NOT_WALKABLE: f32 = 0.0;

/// Default cost multiplier for the Jump area.
pub const COST_JUMP: f32 = 2.0;

/// Maximum number of area types supported by the pathfinder.
pub const MAX_AREAS: usize = 64;

/// Names a navmesh area, 0 to 63: the tag a polygon carries and an area
/// cost table is indexed by. The default, 0, is the built-in walkable area.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NavAreaId(pub u8);

/// A tagged navmesh region with a traversal cost multiplier. Pathfinding
/// multiplies geometric edge cost by this factor; a cost of 0.0 makes the
/// area impassable.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NavMeshArea {
    /// Area index (0-63). Index 0 is reserved for "Walkable" (cost 1.0).
    pub index: u8,
    /// Human-readable name.
    pub name: String,
    /// Cost multiplier. Higher values make the area less attractive to pathfinding.
    /// A cost of 0.0 means the area is not traversable.
    pub cost: f32,
}

impl NavMeshArea {
    /// Built-in walkable area with cost 1.0.
    pub fn walkable() -> Self {
        Self {
            index: AREA_WALKABLE,
            name: "Walkable".to_string(),
            cost: COST_WALKABLE,
        }
    }

    /// Built-in non-walkable area with cost 0.0 (impassable).
    pub fn not_walkable() -> Self {
        Self {
            index: AREA_NOT_WALKABLE,
            name: "NotWalkable".to_string(),
            cost: COST_NOT_WALKABLE,
        }
    }

    /// Built-in jump area with cost 2.0.
    pub fn jump() -> Self {
        Self {
            index: AREA_JUMP,
            name: "Jump".to_string(),
            cost: COST_JUMP,
        }
    }

    /// Return the three built-in areas in canonical order.
    pub fn built_in() -> [NavMeshArea; 3] {
        [Self::walkable(), Self::not_walkable(), Self::jump()]
    }
}

#[cfg(test)]
#[path = "tests/area/mod.rs"]
mod tests;
