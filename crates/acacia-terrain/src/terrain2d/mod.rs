//! Terrain2D: a spline shape with a tiled fill, edges and corners.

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

pub use component::{Terrain2D, TerrainError};
pub use descriptor::register_terrain2d_descriptor;
pub use mesh::{
    ShapeEdgeBatch, ShapeMesh, ShapeMeshSettings, ShapeVertex, DEFAULT_CORNER_ANGLE_THRESHOLD,
    DEFAULT_FILL_PIXELS_PER_UNIT, DEFAULT_SPLINE_DETAIL,
};
pub use mesh_cache::{rebuild_terrain2d_mesh_system, ShapeMeshCache};
pub use outline::OutlineNearest;
pub use plugin::TerrainPlugin2D;
pub use points::{
    minimum_point_count, segment_count, ShapePoint, ShapePointError, ShapeTangentMode,
};
pub use profile::{
    ShapeAngleRange, ShapeCornerKind, ShapeCornerSprite, ShapeFill, ShapeProfile,
    ShapeProfileError, ShapeProfileLoader, StoredShapeAngleRange, StoredShapeCorner,
    StoredShapeFill, StoredShapeProfile, SHAPE_PROFILE_TYPE_NAME,
};
