//! The parameters of one navmesh bake.

use acacia_core::Aabb3D;

use super::BakeError3D;
use crate::settings::NavigationBakeDefaults;

/// Bake-time parameters controlling voxelization granularity, region size,
/// and detail mesh accuracy. Defaults follow the Recast reference values.
#[derive(Clone, Debug, PartialEq)]
pub struct NavMeshBakeSettings3D {
    pub(crate) cell_size: f32,
    pub(crate) cell_height: f32,
    pub(crate) min_region_area: u32,
    pub(crate) merge_region_area: u32,
    pub(crate) max_edge_length: f32,
    pub(crate) max_simplification_error: f32,
    pub(crate) max_verts_per_poly: u8,
    pub(crate) detail_sample_distance: f32,
    pub(crate) detail_sample_max_error: f32,
    pub(crate) bounds: Option<Aabb3D>,
    /// When `true`, both upward- and downward-facing triangles are eligible to
    /// become walkable (the slope test uses `normal.y.abs()`). This matches the
    /// original Recast behavior and is useful for input geometry whose winding
    /// is inconsistent.
    ///
    /// Defaults to `false` so that only upward-facing surfaces are walkable,
    /// matching the rule "slopes steeper than `max_slope`
    /// are non-walkable" and preventing ceilings / backward-facing quads from
    /// generating spurious walkable polygons.
    pub(crate) two_sided_surfaces: bool,
}

impl Default for NavMeshBakeSettings3D {
    fn default() -> Self {
        NavigationBakeDefaults::default().to_bake_settings()
    }
}

impl NavMeshBakeSettings3D {
    /// Voxel cell size (horizontal). Smaller = more accurate, slower bake.
    pub fn cell_size(&self) -> f32 {
        self.cell_size
    }

    /// Refuses a value that is not finite and positive.
    pub fn with_cell_size(mut self, value: f32) -> Result<Self, BakeError3D> {
        self.cell_size = value;
        self.check()?;
        Ok(self)
    }

    /// Voxel cell height (vertical).
    pub fn cell_height(&self) -> f32 {
        self.cell_height
    }

    /// Refuses a value that is not finite and positive.
    pub fn with_cell_height(mut self, value: f32) -> Result<Self, BakeError3D> {
        self.cell_height = value;
        self.check()?;
        Ok(self)
    }

    /// Minimum region area in voxel cells. Regions smaller than this are removed.
    pub fn min_region_area(&self) -> u32 {
        self.min_region_area
    }

    pub fn with_min_region_area(mut self, value: u32) -> Self {
        self.min_region_area = value;
        self
    }

    /// Regions smaller than this are merged into larger neighbors.
    pub fn merge_region_area(&self) -> u32 {
        self.merge_region_area
    }

    pub fn with_merge_region_area(mut self, value: u32) -> Self {
        self.merge_region_area = value;
        self
    }

    /// Maximum edge length in the polygon mesh (world units); 0 leaves edges whole.
    pub fn max_edge_length(&self) -> f32 {
        self.max_edge_length
    }

    /// Refuses a value that is not finite and non-negative.
    pub fn with_max_edge_length(mut self, value: f32) -> Result<Self, BakeError3D> {
        self.max_edge_length = value;
        self.check()?;
        Ok(self)
    }

    /// Maximum distance the simplified contour may deviate from the raw contour.
    pub fn max_simplification_error(&self) -> f32 {
        self.max_simplification_error
    }

    /// Refuses a value that is not finite and non-negative.
    pub fn with_max_simplification_error(mut self, value: f32) -> Result<Self, BakeError3D> {
        self.max_simplification_error = value;
        self.check()?;
        Ok(self)
    }

    /// Maximum number of vertices per polygon.
    pub fn max_verts_per_poly(&self) -> u8 {
        self.max_verts_per_poly
    }

    /// Refuses a value that is not from 3 to 6.
    pub fn with_max_verts_per_poly(mut self, value: u8) -> Result<Self, BakeError3D> {
        self.max_verts_per_poly = value;
        self.check()?;
        Ok(self)
    }

    /// Detail mesh sampling distance.
    pub fn detail_sample_distance(&self) -> f32 {
        self.detail_sample_distance
    }

    /// Refuses a value that is not finite and non-negative.
    pub fn with_detail_sample_distance(mut self, value: f32) -> Result<Self, BakeError3D> {
        self.detail_sample_distance = value;
        self.check()?;
        Ok(self)
    }

    /// Maximum error allowed in the detail mesh height.
    pub fn detail_sample_max_error(&self) -> f32 {
        self.detail_sample_max_error
    }

    /// Refuses a value that is not finite and non-negative.
    pub fn with_detail_sample_max_error(mut self, value: f32) -> Result<Self, BakeError3D> {
        self.detail_sample_max_error = value;
        self.check()?;
        Ok(self)
    }

    /// Bake bounds. `None` takes the bounds of the input geometry.
    pub fn bounds(&self) -> Option<Aabb3D> {
        self.bounds
    }

    /// Refuses a value that is not a box with finite corners.
    pub fn with_bounds(mut self, value: Option<Aabb3D>) -> Result<Self, BakeError3D> {
        self.bounds = value;
        self.check()?;
        Ok(self)
    }

    /// Whether downward-facing triangles can become walkable too.
    pub fn two_sided_surfaces(&self) -> bool {
        self.two_sided_surfaces
    }

    pub fn with_two_sided_surfaces(mut self, value: bool) -> Self {
        self.two_sided_surfaces = value;
        self
    }

    /// Whether the baker can work with these settings.
    pub(crate) fn check(&self) -> Result<(), BakeError3D> {
        for (name, value) in [("cell_size", self.cell_size), ("cell_height", self.cell_height)] {
            if !value.is_finite() || value <= 0.0 {
                return Err(refused(format!("{name} must be finite and positive, got {value}")));
            }
        }
        for (name, value) in [
            ("max_edge_length", self.max_edge_length),
            ("max_simplification_error", self.max_simplification_error),
            ("detail_sample_distance", self.detail_sample_distance),
            ("detail_sample_max_error", self.detail_sample_max_error),
        ] {
            if !value.is_finite() || value < 0.0 {
                return Err(refused(format!("{name} must be finite and non-negative, got {value}")));
            }
        }
        if !(3..=6).contains(&self.max_verts_per_poly) {
            return Err(refused(format!(
                "max_verts_per_poly must be 3 to 6, got {}",
                self.max_verts_per_poly
            )));
        }
        if let Some(bounds) = self.bounds
            && !(bounds.min().is_finite() && bounds.max().is_finite())
        {
            return Err(refused("bounds must have finite corners".to_string()));
        }
        Ok(())
    }
}

fn refused(reason: String) -> BakeError3D {
    BakeError3D::InvalidSettings { reason }
}

#[cfg(test)]
#[path = "../tests/bake/settings/mod.rs"]
mod tests;
