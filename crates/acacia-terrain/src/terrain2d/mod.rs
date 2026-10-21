//! Terrain2D: a 2D shape drawn from control points, with a textured fill,
//! edge sprites chosen by the outline's angle and corner sprites.

pub mod outline;
mod points;

pub use outline::OutlineNearest;
pub use points::{
    minimum_point_count, segment_count, ShapePoint, ShapePointError, ShapeTangentMode,
};
