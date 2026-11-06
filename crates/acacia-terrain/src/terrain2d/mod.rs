//! Terrain2D: a spline shape with a tiled fill, edges and corners.

#[cfg(feature = "physics-2d")]
mod collider;
mod component;
mod corners;
mod descriptor;
mod edges;
mod fill;
mod mesh;
mod mesh_cache;
pub mod outline;
mod plugin;
mod point_values;
mod points;
mod profile;
#[cfg(feature = "render-2d")]
mod render;
#[cfg(feature = "render-2d")]
mod render_pipeline;
#[cfg(feature = "render-2d")]
mod render_resources;
#[cfg(feature = "render-2d")]
mod render_upload;
#[cfg(feature = "shader-authoring")]
mod shaders;

#[cfg(feature = "physics-2d")]
pub use collider::sync_terrain2d_collider_system;
pub use component::{Terrain2D, TerrainError};
pub use descriptor::register_terrain2d_descriptor;
pub use mesh::{
    DEFAULT_CORNER_ANGLE_THRESHOLD, DEFAULT_FILL_PIXELS_PER_UNIT, DEFAULT_SPLINE_DETAIL,
    ShapeEdgeBatch, ShapeMesh, ShapeMeshSettings, ShapeVertex,
};
pub use mesh_cache::{ShapeMeshCache, rebuild_terrain2d_mesh_system};
pub use outline::OutlineNearest;
pub use plugin::TerrainPlugin2D;
pub use points::{
    ShapePoint, ShapePointError, ShapeTangentMode, minimum_point_count, segment_count,
};
pub use profile::{
    SHAPE_PROFILE_TYPE_NAME, ShapeAngleRange, ShapeCornerKind, ShapeCornerSprite, ShapeFill,
    ShapeProfile, ShapeProfileError, ShapeProfileLoader, StoredShapeAngleRange, StoredShapeCorner,
    StoredShapeFill, StoredShapeProfile,
};
#[cfg(feature = "render-2d")]
pub use render::{TERRAIN2D_DRAW_CONTRIBUTOR, TerrainRenderPlugin2D};
#[cfg(feature = "shader-authoring")]
pub use shaders::SHAPE_SHADER_VARIANTS;

#[cfg(feature = "ffi")]
pub mod ffi;
