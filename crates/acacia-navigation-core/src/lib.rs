//! Shared navigation machinery whose mesh, query, and bake types are 3D, with
//! the 2D surface projecting onto them.

pub mod bake;
pub mod bvh;
mod cluster;
pub mod debug;
pub mod events;
#[cfg(feature = "ffi")]
pub mod ffi;
pub mod navmesh;
pub mod obstacle;
pub mod off_mesh_link;
pub mod path;
#[doc(hidden)]
pub mod pathfind;
pub mod provider;
pub mod query;
pub mod resources;
pub mod runtime;
pub mod serialize;
pub mod systems;
pub mod tiled;
pub mod tiled_streaming;

pub use bake::{
    Aabb3D, AreaModifierShape, BakeAreaModifier, BakeError, BakeHandle, BakeObstacle, BakeProgress,
    BakeProgressCallback, BakeStage, BakeSurface, NavMeshBakeSettings, NavMeshBuilder3D,
    TiledBakeOutput3D, rebake_region,
};
pub use bvh::{NavBvh, NavBvhNode};
pub use debug::NavMeshStats3D;
pub use events::OffMeshLinkTraversal;
pub use navmesh::{ClusterId, ClusterPortal, NavMesh3D, NavMeshPolygon};
pub use obstacle::{ObstacleShape3D, ObstacleVolume};
pub use off_mesh_link::{OffMeshLink, OffMeshLinkData};
pub use path::NavPath3D;
pub use query::{NavMeshHit3D, NavMeshQuery3D, NavMeshRaycastResult};
pub use resources::{NavigationWorld, PathHandle};
pub use runtime::install_navigation_runtime;
pub use serialize::{
    MAGIC, NAVIGATION_MESH_V1, NavMeshDeserializeError, read_navmesh, write_navmesh,
};
pub use systems::{
    NavigationObstacleObservations, apply_config_area_costs_system, nav_debug_draw,
    update_nav_mesh_obstacles,
};
pub use tiled::{
    NavMeshTile3D, TileCoord, TileDeserializeError, TilePortal, TiledNavMesh3D,
    TiledNavMeshQuery3D, TiledPoly, read_tile, write_tile,
};
#[cfg(not(target_arch = "wasm32"))]
pub use tiled_streaming::FilesystemTileSource;
pub use tiled_streaming::{
    StreamingTickResult, TileRetryPolicy, TileSource, TileSourceError, TileStreamingPolicy,
};
