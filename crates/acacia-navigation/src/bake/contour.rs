//! Region contour tracing and simplification. Foundation stub; filled in by
//! the baking fan-out branch.

#![allow(dead_code)] // foundation stub wired by the baking branch

use glam::Vec3;

use super::region::RegionMap;
use super::voxelize::Heightfield;
use super::NavMeshBakeSettings;

/// Closed polyline boundary of a single region.
#[derive(Clone, Debug, Default)]
pub(crate) struct Contour {
    pub region_id: u16,
    pub vertices: Vec<Vec3>,
    pub area_id: u8,
}

/// Set of contours produced by the contour tracing pass.
#[derive(Clone, Debug, Default)]
pub(crate) struct ContourSet {
    pub contours: Vec<Contour>,
}

/// Trace and simplify region contours.
///
/// Foundation stub: returns an empty contour set.
pub(crate) fn trace_contours(
    _heightfield: &Heightfield,
    _regions: &RegionMap,
    _settings: &NavMeshBakeSettings,
) -> ContourSet {
    ContourSet::default()
}
