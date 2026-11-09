//! 3D navmesh baking, runtime queries, agents, avoidance, and tiled streaming.

#![forbid(unsafe_code)]

#[cfg(feature = "ffi")]
pub use acacia_navigation_core::ffi;
pub use acacia_navigation_core::{
    agent_type, area, bvh, config, debug, events, navmesh, obstacle, off_mesh_link, path, pathfind,
    query, rvo, serialize, tiled, tiled_streaming,
};

pub mod bake;
pub mod components;
pub mod node_descriptors;
pub mod plugin;
pub mod resources;
pub mod systems;

pub use agent_type::AgentType;
pub use area::{
    AREA_JUMP, AREA_NOT_WALKABLE, AREA_WALKABLE, COST_JUMP, COST_NOT_WALKABLE, COST_WALKABLE,
    MAX_AREAS, NavMeshArea,
};
pub use bake::{
    Aabb3D, BakeAreaModifier, BakeError, BakeHandle, BakeObstacle, BakeProgress,
    BakeProgressCallback, BakeStage, BakeSurface, NavMeshBakeSettings, NavMeshBuilder3D,
    TiledBakeOutput3D, rebake_region,
};
pub use bvh::{NavBvh, NavBvhNode};
pub use components::{
    AreaModifierShape, NavMeshAgent3D, NavMeshAreaModifier, NavMeshObstacle3D, NavMeshSurface3D,
};
pub use config::{NavigationAvoidanceDefaults, NavigationBakeDefaults, NavigationConfig};
pub use debug::{
    DebugArc, DebugLine, DebugPoint, DebugTri, NavDebugConfig, NavDebugDrawBuffer, NavDebugFlags,
    NavMeshStats3D,
};
pub use events::OffMeshLinkTraversal;
pub use navmesh::{ClusterId, ClusterPortal, NavMesh3D, NavMeshPolygon};
pub use node_descriptors::{
    register_nav_mesh_agent_3d_descriptor, register_nav_mesh_area_modifier_descriptor,
    register_nav_mesh_obstacle_3d_descriptor, register_nav_mesh_surface_3d_descriptor,
    register_off_mesh_link_descriptor,
};
pub use obstacle::{ObstacleShape3D, ObstacleVolume};
pub use off_mesh_link::{OffMeshLink, OffMeshLinkData};
pub use path::NavPath3D;
pub use plugin::{
    NavigationPlugin3D, NavigationPluginError, register_navigation3d_components,
    register_navigation3d_node_descriptors,
};
pub use query::{NavMeshHit3D, NavMeshQuery3D, NavMeshRaycastResult};
pub use resources::{NavigationWorld, PathHandle, bake_all_from_world};
pub use rvo::{RvoAgentParams, RvoSimulation, STUCK_THRESHOLD};
pub use serialize::{
    MAGIC, NAVIGATION_MESH_V1, NavMeshDeserializeError, read_navmesh, write_navmesh,
};
pub use systems::{nav_debug_draw, nav_mesh_agent_system, nav_mesh_obstacle_system, rvo_system};
pub use tiled::{
    NavMeshTile3D, TileCoord, TileDeserializeError, TilePortal, TiledNavMesh3D,
    TiledNavMeshQuery3D, TiledPoly, read_tile, write_tile,
};
#[cfg(not(target_arch = "wasm32"))]
pub use tiled_streaming::FilesystemTileSource;
pub use tiled_streaming::{
    StreamingTickResult, TileRetryPolicy, TileSource, TileSourceError, TileStreamingPolicy,
};
