//! 3D navmesh baking, runtime queries, agents, avoidance, and tiled streaming.

#![forbid(unsafe_code)]

pub mod bake;
pub mod bvh;
mod cluster;
pub mod events;
pub mod navmesh;
pub mod obstacle;
pub mod off_mesh_link;
pub mod path;
#[doc(hidden)]
pub mod pathfind;
pub mod query;
pub mod resources;
mod runtime;
pub mod serialize;
pub mod systems;
pub mod tiled;
pub mod tiled_streaming;

pub mod components;
pub mod node_descriptors;
pub mod plugin;

pub use bake::{
    Aabb3D, AreaModifierShape, BakeAreaModifier, BakeError, BakeHandle, BakeObstacle, BakeProgress,
    BakeProgressCallback, BakeStage, BakeSurface, NavMeshBakeSettings, NavMeshBuilder3D,
    TiledBakeOutput3D, rebake_region,
};
pub use bvh::{NavBvh, NavBvhNode};
pub use events::OffMeshLinkTraversal;
pub use navmesh::{ClusterId, ClusterPortal, NavMesh3D, NavMeshPolygon, NavMeshStats3D};
pub use obstacle::{
    NavigationObstacleObservations, ObstacleShape3D, ObstacleVolume, update_nav_mesh_obstacles,
};
pub use off_mesh_link::{OffMeshLink, OffMeshLinkData};
pub use path::NavPath3D;
pub use query::{NavMeshHit3D, NavMeshQuery3D, NavMeshRaycastResult};
pub use resources::{Avoidance3D, NavigationWorld, PathHandle};
pub use serialize::{
    MAGIC, NAVIGATION_MESH_V1, NavMeshDeserializeError, read_navmesh, write_navmesh,
};
pub use systems::nav_debug_draw;
pub use tiled::{
    NavMeshTile3D, TileCoord, TileDeserializeError, TilePortal, TiledNavMesh3D,
    TiledNavMeshQuery3D, TiledPoly, read_tile, write_tile,
};
#[cfg(not(target_arch = "wasm32"))]
pub use tiled_streaming::FilesystemTileSource;
pub use tiled_streaming::{
    StreamingTickResult, TileRetryPolicy, TileSource, TileSourceError, TileStreamingPolicy,
};

pub use components::{NavMeshAgent3D, NavMeshAreaModifier, NavMeshObstacle3D, NavMeshSurface3D};
pub use node_descriptors::{
    register_nav_mesh_agent_3d_descriptor, register_nav_mesh_area_modifier_descriptor,
    register_nav_mesh_obstacle_3d_descriptor, register_nav_mesh_surface_3d_descriptor,
    register_off_mesh_link_descriptor,
};
pub use plugin::{
    NavigationPlugin3D, register_navigation3d_components, register_navigation3d_node_descriptors,
};
pub use resources::bake_all_from_world;
pub use systems::{nav_mesh_agent_system, nav_mesh_obstacle_system, rvo_system};
