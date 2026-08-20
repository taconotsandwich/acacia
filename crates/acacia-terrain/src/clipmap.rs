//! Clipmap LOD geometry tables and grid-snapping math.
//!
//! Spec the design notes section 5 ("Geometry and Rendering"). The
//! terrain renderer draws concentric square *rings* of grid geometry
//! centred on the camera, each ring at twice the cell spacing (and
//! hence half the resolution) of the ring inside it. The innermost
//! level (LOD 0) is a filled grid; every outer level is a hollow ring
//! whose inside is filled by the next-finer level.
//!
//! This slice (4) lands the CPU-side math:
//!
//! - [`ClipmapRingInstance`]: per-ring transform + heightmap UV slot,
//!   uploaded to the GPU as instance data once the render pass lands.
//! - [`ClipmapState`]: a snapshot of every ring for a given camera and
//!   configuration. The render system reads this every frame.
//! - [`compute_clipmap_state`]: pure function `(camera_xz, levels,
//!   base_resolution, finest_cell_size) -> ClipmapState`.
//! - [`snap_to_grid`]: floor-snap helper, applied per LOD level.
//!
//! GPU upload, instance buffer allocation, and the render passes
//! themselves land with slice 5.
//!
//! # Phase Gate properties verified here
//!
//! 1. **Clipmap ring LOD is monotonically coarser with distance**:
//!    `ring[i].scale < ring[i+1].scale` for every adjacent pair.
//!    Tested unit + proptest.
//! 2. **Grid snapping eliminates sub-texel offsets**: for any camera
//!    XZ position, `floor(p / texel_size) * texel_size` is divisible
//!    by `texel_size` within `f32::EPSILON * texel_size`. Tested
//!    proptest.

use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::MAX_CLIPMAP_LEVELS;

/// Per-ring transform data uploaded to the GPU as instance data.
///
/// Fields mirror the spec table at sec 5 ("Shared Grid Mesh"). The
/// heightmap UV fields default to a unit mapping until the streaming
/// system populates them with the actual tile-texture-array slot in a
/// later slice.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ClipmapRingInstance {
    /// XZ world-space position of the ring's `(0, 0)` corner. Snapped
    /// to the ring's own texel grid so vertex positions never drift
    /// sub-texel as the camera moves continuously.
    pub world_offset: Vec2,
    /// Metres per grid cell at this LOD level. `cell_scale * base_resolution`
    /// is the ring's full world extent on each edge.
    pub cell_scale: f32,
    /// `0` = finest, `levels - 1` = coarsest.
    pub lod_level: u32,
    /// Offset into the heightmap texture array slot for sampling.
    /// Populated by the streaming/upload integration; defaults to
    /// `(0, 0)` for a single-tile terrain.
    pub heightmap_uv_offset: Vec2,
    /// UV scale for heightmap sampling. Defaults to `(1, 1)`.
    pub heightmap_uv_scale: Vec2,
}

impl ClipmapRingInstance {
    /// Full world-space edge length of the ring. Equals
    /// `cell_scale * base_resolution`.
    pub fn extent(&self, base_resolution: u32) -> f32 {
        self.cell_scale * base_resolution as f32
    }
}

/// Snapshot of every clipmap ring for a single camera position and
/// terrain configuration. Cheap to construct (no allocation past the
/// initial `Vec`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClipmapState {
    /// Rings ordered from finest (`[0]`) to coarsest (`[N-1]`).
    pub rings: Vec<ClipmapRingInstance>,
    /// Number of LOD levels = `rings.len()`.
    pub levels: u32,
    /// Vertices per ring edge for the shared grid mesh.
    pub base_resolution: u32,
}

/// Compute a [`ClipmapState`] for the given camera position and config.
///
/// Each ring `i`:
/// - Has `cell_scale = finest_cell_size * 2^i`
/// - Is centred on the camera, with its corner snapped to its own
///   texel grid (spec's "grid snapping" — line 436)
/// - Has lod_level = i
///
/// Returns an empty state for `levels == 0` or `base_resolution == 0`.
pub fn compute_clipmap_state(
    camera_xz: Vec2,
    levels: u32,
    base_resolution: u32,
    finest_cell_size: f32,
) -> ClipmapState {
    // `1u32 << level` panics for `level >= 32`. The MAX_CLIPMAP_LEVELS
    // cap (16) keeps every shift well-defined and bounds the coarsest
    // ring's extent to a sane planetary scale.
    let levels = levels.min(MAX_CLIPMAP_LEVELS);
    if levels == 0
        || base_resolution == 0
        || !finest_cell_size.is_finite()
        || finest_cell_size <= 0.0
    {
        // Return a fully-zeroed empty state. Previously this preserved
        // the input `levels` / `base_resolution` even when invalid,
        // creating the inconsistency `rings.is_empty()` && `levels != 0`
        // that callers checking `state.levels > 0` would misread.
        return ClipmapState {
            rings: Vec::new(),
            levels: 0,
            base_resolution: 0,
        };
    }

    let mut rings = Vec::with_capacity(levels as usize);
    for level in 0..levels {
        let cell_scale = finest_cell_size * (1u32 << level) as f32;
        let extent = cell_scale * base_resolution as f32;
        let half_extent = extent * 0.5;
        // Snap the ring's corner to its own texel grid so adjacent
        // frames produce vertex positions that differ by integer
        // multiples of `cell_scale` — eliminating swimming.
        let raw_corner = Vec2::new(camera_xz.x - half_extent, camera_xz.y - half_extent);
        let snapped_corner = Vec2::new(
            snap_to_grid(raw_corner.x, cell_scale),
            snap_to_grid(raw_corner.y, cell_scale),
        );
        rings.push(ClipmapRingInstance {
            world_offset: snapped_corner,
            cell_scale,
            lod_level: level,
            heightmap_uv_offset: Vec2::ZERO,
            heightmap_uv_scale: Vec2::ONE,
        });
    }

    ClipmapState {
        rings,
        levels,
        base_resolution,
    }
}

/// Enumerate the world-space vertex positions for a clipmap ring.
///
/// Produces a row-major `Vec2` for each vertex on the
/// `base_resolution × base_resolution` ring grid, starting at
/// `ring.world_offset` (corner of the ring) and stepping by
/// `ring.cell_scale`. Returns an empty `Vec` when `base_resolution`
/// is zero. Used by the spec's "clipmap geometry snapshot"
/// regression test (§15 Phase Gate); the GPU vertex shader produces
/// the same positions from `world_offset + (vertex_xy * cell_scale)`.
pub fn ring_vertex_positions(ring: &ClipmapRingInstance, base_resolution: u32) -> Vec<Vec2> {
    if base_resolution == 0 {
        return Vec::new();
    }
    let count = (base_resolution as usize).saturating_mul(base_resolution as usize);
    let mut out = Vec::with_capacity(count);
    for y in 0..base_resolution {
        for x in 0..base_resolution {
            out.push(Vec2::new(
                ring.world_offset.x + (x as f32) * ring.cell_scale,
                ring.world_offset.y + (y as f32) * ring.cell_scale,
            ));
        }
    }
    out
}

/// Snap `value` to the nearest lower multiple of `step`.
///
/// `snapped = floor(value / step) * step`
///
/// This is the spec's grid-snap formula (sec 5 line 436). For any
/// finite `value` and positive `step`, the result is divisible by
/// `step` within `f32::EPSILON * step` worth of floating-point noise.
/// Returns `0.0` for non-finite or non-positive `step`.
pub fn snap_to_grid(value: f32, step: f32) -> f32 {
    if !step.is_finite() || step <= 0.0 || !value.is_finite() {
        return 0.0;
    }
    (value / step).floor() * step
}

#[cfg(test)]
#[path = "tests/clipmap/mod.rs"]
mod tests;
