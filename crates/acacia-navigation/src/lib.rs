//! Navmesh-based navigation: offline baking, runtime A* + funnel pathfinding,
//! steering, RVO local avoidance, off-mesh links, and dynamic obstacle
//! carving. See the design notes for the design rationale.
//!
//! This crate is organized so the foundation defines the full public API
//! surface (types, signatures, the `NavigationPlugin`) while leaving most
//! method bodies as stubs that return sensible defaults. Fan-out feature
//! branches fill in the real implementations against this contract.

pub mod agent_type;
pub mod area;
pub mod bake;
pub mod bvh;
pub(crate) mod cluster;
pub mod components;
pub mod config;
pub mod debug;
pub mod events;
#[cfg(feature = "ffi")]
pub mod ffi;
pub mod navmesh;
pub mod node_descriptors;
pub mod obstacle;
pub mod off_mesh_link;
pub mod path;
pub mod pathfind;
pub mod plugin;
pub mod query;
pub mod resources;
pub mod rvo;
pub mod serialize;
pub mod systems;
pub mod tiled;
pub mod tiled_streaming;

pub use agent_type::AgentType;
pub use area::{
    NavMeshArea, AREA_JUMP, AREA_NOT_WALKABLE, AREA_WALKABLE, COST_JUMP, COST_NOT_WALKABLE,
    COST_WALKABLE, MAX_AREAS,
};
pub use bake::{
    rebake_region, Aabb, BakeAreaModifier, BakeError, BakeHandle, BakeObstacle, BakeProgress,
    BakeProgressCallback, BakeStage, BakeSurface, NavMeshBakeSettings, NavMeshBuilder,
    TiledBakeOutput,
};
pub use bvh::{NavBvh, NavBvhNode};
pub use components::{
    AreaModifierShape, NavMeshAgent, NavMeshAgent2D, NavMeshAreaModifier, NavMeshObstacle,
    NavMeshObstacle2D, NavMeshSurface, NavMeshSurface2D, ObstacleShape2D,
};
pub use config::{NavigationAvoidanceDefaults, NavigationBakeDefaults, NavigationConfig};
pub use debug::{
    DebugArc, DebugLine, DebugPoint, DebugTri, NavDebugConfig, NavDebugDrawBuffer, NavDebugFlags,
    NavMeshStats,
};
pub use events::OffMeshLinkTraversal;
pub use navmesh::{ClusterId, ClusterPortal, NavMesh, NavMeshPolygon};
pub use node_descriptors::{
    register_nav_mesh_agent_2d_descriptor, register_nav_mesh_agent_descriptor,
    register_nav_mesh_area_modifier_descriptor, register_nav_mesh_obstacle_2d_descriptor,
    register_nav_mesh_obstacle_descriptor, register_nav_mesh_surface_2d_descriptor,
    register_nav_mesh_surface_descriptor, register_off_mesh_link_descriptor,
};
pub use obstacle::{ObstacleShape, ObstacleVolume};
pub use off_mesh_link::{OffMeshLink, OffMeshLinkData};
pub use path::NavPath;
pub use pathfind::{hpa_counters, reset_hpa_counters, HpaCounters};
pub use plugin::{NavigationPlugin, NavigationPluginError};
pub use query::{NavMeshHit, NavMeshQuery, NavMeshRaycastResult};
pub use resources::{NavigationWorld, PathHandle};
pub use rvo::{RvoAgentParams, RvoSimulation, STUCK_THRESHOLD};
pub use serialize::{
    read_navmesh, write_navmesh, NavMeshDeserializeError, MAGIC, NAVIGATION_MESH_V1,
};
pub use systems::{nav_debug_draw, nav_mesh_agent_system, nav_mesh_obstacle_system, rvo_system};
pub use tiled::{
    read_tile, write_tile, NavMeshTile, TileCoord, TileDeserializeError, TilePortal, TiledNavMesh,
    TiledNavMeshQuery, TiledPoly,
};
#[cfg(not(target_arch = "wasm32"))]
pub use tiled_streaming::FilesystemTileSource;
pub use tiled_streaming::{
    StreamingTickResult, TileRetryPolicy, TileSource, TileSourceError, TileStreamingPolicy,
};
