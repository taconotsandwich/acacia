//! 3D navmesh baking, runtime queries, agents, avoidance, and tiled streaming.

#![forbid(unsafe_code)]

pub mod bake;
pub mod bvh;
mod cluster;
pub mod engine;
pub mod events;
pub mod nav_mesh;
pub mod obstacle;
pub mod off_mesh_link;
#[doc(hidden)]
pub mod pathfind;
pub mod query;
pub mod resources;
mod runtime;
pub mod serialize;
pub mod settings;
pub mod source;
pub mod systems;
pub mod tiled;
pub mod tiled_streaming;
mod warp;

pub mod components;
pub mod node_descriptors;
pub mod plugin;

pub use bake::{
    AreaModifierShape, BakeAreaModifier, BakeError3D, BakeHandle, BakeObstacle, BakeProgress, BakeProgressCallback,
    BakeStage, BakeSurface, NavMeshBakeSettings3D, NavMeshBuilder3D, TiledBakeOutput, rebake_region,
};
pub use bvh::{NavBvh, NavBvhNode};
pub use events::OffMeshLinkTraversal;
pub use nav_mesh::{ClusterId, ClusterPortal, NavMesh3D, NavMeshPolygon3D, NavMeshStats3D};
pub use obstacle::{NavigationObstacleObservations, ObstacleShape3D, ObstacleVolume, update_nav_mesh_obstacles_3d};
pub use off_mesh_link::{OffMeshLink, OffMeshLinkError};
pub type NavPath3D = acacia_navigation::path::NavPath<acacia_core::Vector3>;
pub use query::{NavMeshHit3D, NavMeshQuery3D, NavRaycastHit3D};
pub use resources::{Avoidance3D, NavigationWorld3D, PathHandle3D};
pub use serialize::{MAGIC, NAVIGATION_MESH_VERSION, NavMeshDeserializeError, read_nav_mesh, write_nav_mesh};
pub use systems::nav_debug_draw_nav_mesh_3d;
pub use tiled::{
    TileCoord,
    format::{NavMeshTile, TileDeserializeError, TilePortal, read_tile, write_tile},
    mesh::TiledNavMesh,
    query::{TiledNavMeshHit, TiledNavMeshQuery, TiledPoly},
};
#[cfg(not(target_arch = "wasm32"))]
pub use tiled_streaming::FilesystemTileSource;
pub use tiled_streaming::{StreamingTickResult, TileRetryPolicy, TileSource, TileSourceError, TileStreamingPolicy};

pub use components::{NavMeshAgent3D, NavMeshAreaModifier, NavMeshObstacle3D, NavMeshSurface3D};
pub use node_descriptors::{
    register_nav_mesh_agent_3d_descriptor, register_nav_mesh_area_modifier_descriptor,
    register_nav_mesh_obstacle_3d_descriptor, register_nav_mesh_surface_3d_descriptor,
    register_off_mesh_link_descriptor,
};
pub use plugin::{NavigationPlugin3D, register_navigation_3d_components, register_navigation_3d_node_descriptors};
pub use resources::bake_all_from_world;
pub use settings::{NavigationBakeDefaults, NavigationSettings3D};
pub use source::{NavMeshSource3D, SourceSurface3D};
pub use systems::{auto_bake_system_3d, nav_mesh_agent_system_3d, nav_mesh_obstacle_system_3d, rvo_system_3d};

pub mod script;
