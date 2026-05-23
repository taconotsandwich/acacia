//! Watershed / monotone region building over the walkable heightfield.
//! Foundation stub; filled in by the baking fan-out branch.

#![allow(dead_code)] // foundation stub wired by the baking branch

use super::voxelize::Heightfield;
use super::NavMeshBakeSettings;

/// Per-span region identifier (0 = unassigned).
pub(crate) type RegionId = u16;

/// Output of the region-building pass: a parallel array of region ids over
/// the heightfield spans.
#[derive(Clone, Debug, Default)]
pub(crate) struct RegionMap {
    /// Region ids, one per span in row-major order.
    pub regions: Vec<RegionId>,
    /// Total number of distinct regions.
    pub region_count: u32,
}

/// Build contiguous walkable regions from the heightfield.
///
/// Foundation stub: returns an empty region map.
pub(crate) fn build_regions(
    _heightfield: &Heightfield,
    _settings: &NavMeshBakeSettings,
) -> RegionMap {
    RegionMap::default()
}
