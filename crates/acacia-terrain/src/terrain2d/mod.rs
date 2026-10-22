//! Terrain2D: a 2D shape drawn from control points, with a textured fill,
//! edge sprites chosen by the outline's angle and corner sprites.

mod corners;
mod edges;
mod fill;
mod mesh;
pub mod outline;
mod points;
mod profile;

pub use mesh::{
    ShapeEdgeBatch, ShapeMesh, ShapeMeshSettings, ShapeVertex, DEFAULT_CORNER_ANGLE_THRESHOLD,
    DEFAULT_FILL_PIXELS_PER_UNIT, DEFAULT_SPLINE_DETAIL,
};
pub use outline::OutlineNearest;
pub use points::{
    minimum_point_count, segment_count, ShapePoint, ShapePointError, ShapeTangentMode,
};
pub use profile::{
    ShapeAngleRange, ShapeCornerKind, ShapeCornerSprite, ShapeFill, ShapeProfile,
    ShapeProfileError, ShapeProfileLoader, StoredShapeAngleRange, StoredShapeCorner,
    StoredShapeFill, StoredShapeProfile, SHAPE_PROFILE_TYPE_NAME,
};
