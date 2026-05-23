//! ECS components for navigation: `NavMeshSurface` (geometry source),
//! `NavMeshAgent` (path follower), `NavMeshObstacle` (dynamic carver).

use acacia_ecs::Component;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

use crate::obstacle::ObstacleShape;
use crate::path::NavPath;

/// Marks a node's geometry as input for navmesh baking. Surface geometry is
/// collected at bake time and rasterized into the heightfield.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Component)]
pub struct NavMeshSurface {
    /// Which agent types this surface contributes to. Empty = all.
    pub agent_type_ids: SmallVec<[u32; 2]>,
    /// Area override. `None` = use default (Walkable).
    pub area_override: Option<u8>,
    /// Whether to include child nodes' geometry.
    pub collect_children: bool,
}

impl Default for NavMeshSurface {
    fn default() -> Self {
        Self {
            agent_type_ids: SmallVec::new(),
            area_override: None,
            collect_children: true,
        }
    }
}

/// Moves an entity along a computed navmesh path. Runtime state fields
/// (`destination`, `path`, `waypoint_index`, `on_off_mesh_link`, `velocity`,
/// `has_reached`) are managed by the agent system and not serialized.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Component)]
pub struct NavMeshAgent {
    /// Agent type this agent uses for pathfinding.
    pub agent_type_id: u32,
    /// Movement speed in world units per second.
    pub speed: f32,
    /// Angular speed in radians per second.
    pub angular_speed: f32,
    /// Acceleration in world units per second squared.
    pub acceleration: f32,
    /// Stopping distance from the destination.
    pub stopping_distance: f32,
    /// Whether the agent participates in RVO avoidance.
    pub avoidance_enabled: bool,
    /// Avoidance priority (0 = highest, 99 = lowest). Higher-priority agents are
    /// avoided more aggressively by lower-priority agents.
    pub avoidance_priority: u8,
    /// Auto-braking: decelerate as the agent approaches the destination.
    pub auto_braking: bool,
    // -- Runtime state (managed by the system, not serialized) --
    /// Current destination. `None` if the agent has no active path.
    #[serde(skip)]
    pub(crate) destination: Option<Vec3>,
    /// Current computed path.
    #[serde(skip)]
    pub(crate) path: NavPath,
    /// Index of the next waypoint in the path.
    #[serde(skip)]
    pub(crate) waypoint_index: usize,
    /// Whether the agent is currently on an off-mesh link.
    #[serde(skip)]
    pub(crate) on_off_mesh_link: bool,
    /// Current velocity (output of steering + avoidance).
    #[serde(skip)]
    pub(crate) velocity: Vec3,
    /// Whether the agent has reached its destination.
    #[serde(skip)]
    pub(crate) has_reached: bool,
}

impl Default for NavMeshAgent {
    fn default() -> Self {
        Self {
            agent_type_id: 0,
            speed: 3.5,
            angular_speed: 120.0,
            acceleration: 8.0,
            stopping_distance: 0.1,
            avoidance_enabled: true,
            avoidance_priority: 50,
            auto_braking: true,
            destination: None,
            path: NavPath::empty(),
            waypoint_index: 0,
            on_off_mesh_link: false,
            velocity: Vec3::ZERO,
            has_reached: false,
        }
    }
}

/// Dynamic obstacle that carves into the runtime navmesh. Carving is
/// debounced by `carve_move_threshold` to avoid per-frame re-triangulation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Component)]
pub struct NavMeshObstacle {
    /// Obstacle shape for carving.
    pub shape: ObstacleShape,
    /// Whether carving is enabled. When `false`, the obstacle only
    /// participates in RVO.
    pub carve: bool,
    /// Threshold: obstacle must move more than this distance before re-carving.
    pub carve_move_threshold: f32,
}

impl Default for NavMeshObstacle {
    fn default() -> Self {
        Self {
            shape: ObstacleShape::default(),
            carve: true,
            carve_move_threshold: 0.1,
        }
    }
}
