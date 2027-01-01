//! Why a ray over a navmesh stopped, shared by both dimensions' hits.

/// Why a navmesh raycast ended before its end point.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(u8)]
#[non_exhaustive]
pub enum NavRaycastReason {
    /// The ray reached an edge of the navmesh.
    #[default]
    Edge = 0,
    /// The start point is not on or near the navmesh.
    StartOffMesh = 1,
    /// The agent type has no navmesh loaded.
    NoNavMesh = 2,
}
