//! Errors from building a [`NavMesh2D`](crate::navmesh::NavMesh2D).

use std::fmt;

/// Why a [`NavMesh2D`](crate::navmesh::NavMesh2D) could not be built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BakeError2D {
    /// No polygon was given.
    NoWalkableArea,
    /// Polygon `index` is not convex and counter-clockwise, repeats a vertex,
    /// has an area index from [`MAX_AREAS`](acacia_navigation::area::MAX_AREAS)
    /// up, or runs an edge the same way as an earlier polygon.
    InvalidPolygon { index: usize },
}

impl fmt::Display for BakeError2D {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoWalkableArea => f.write_str("no walkable area"),
            Self::InvalidPolygon { index } => write!(f, "polygon {index} is invalid"),
        }
    }
}

impl std::error::Error for BakeError2D {}
