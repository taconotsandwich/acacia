//! Hole punch tool.
//!
//! Spec the design notes §8 "Hole Punching": the tool toggles
//! [`crate::hole_mask::HoleMask`] bits within the brush footprint.
//! Direction depends on which mouse button is held:
//!
//! - [`HoleAction::Set`] — left-click in the editor, marks vertices
//!   as holes (the vertex shader discards them and, when the
//!   `physics-3d` feature is enabled, the Rapier collider substitutes
//!   [`crate::hole_mask::HOLE_SENTINEL_HEIGHT`]).
//! - [`HoleAction::Clear`] — right-click, removes the hole flag.
//!
//! `dt` is ignored: the hole mask is binary, so a hole either is or
//! is not — there is no smooth transition. The brush intensity is
//! still consulted as a per-vertex acceptance threshold so a circular
//! brush produces a circular hole, not a square stamp.

use glam::Vec3;

use crate::authoring::brush::TerrainBrush;
use crate::authoring::sculpt::{brush_texel_rect, TerrainTool};
use crate::components::TexelRect;
use crate::data::{TerrainData, TileData};

/// What the [`HoleTool`] should do per affected vertex.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoleAction {
    /// Mark every covered vertex as a hole.
    Set,
    /// Unmark every covered vertex.
    Clear,
}

/// Hole punching tool. The same instance handles both set and clear;
/// the editor flips `action` based on the mouse button.
#[derive(Debug, Clone, Copy)]
pub struct HoleTool {
    /// Direction of the toggle. Defaults to [`HoleAction::Set`].
    pub action: HoleAction,
    /// Per-vertex acceptance threshold in `[0.0, 1.0]`. A vertex is
    /// affected when its brush intensity is `>= threshold`. The
    /// default `0.0` lets the brush's own falloff curve decide the
    /// footprint — that produces approximately the full brush
    /// footprint with `BrushFalloff::Constant` and a soft-edged
    /// circular footprint with `Smooth`/`Linear`. Raise the
    /// threshold to shrink the affected area (useful for precise
    /// poke-out of a single hole at the edge of an existing one).
    pub threshold: f32,
}

impl HoleTool {
    /// Set tool with the default 0.0 threshold (full brush
    /// footprint).
    pub const fn set() -> Self {
        Self {
            action: HoleAction::Set,
            threshold: 0.0,
        }
    }

    /// Clear tool with the default 0.0 threshold.
    pub const fn clear() -> Self {
        Self {
            action: HoleAction::Clear,
            threshold: 0.0,
        }
    }
}

impl Default for HoleTool {
    fn default() -> Self {
        Self::set()
    }
}

impl TerrainTool for HoleTool {
    fn name(&self) -> &str {
        match self.action {
            HoleAction::Set => "Hole",
            HoleAction::Clear => "Unhole",
        }
    }

    fn icon(&self) -> &str {
        match self.action {
            HoleAction::Set => "icons/terrain/hole_set.png",
            HoleAction::Clear => "icons/terrain/hole_clear.png",
        }
    }

    fn apply(
        &self,
        brush: &TerrainBrush,
        hit_point: Vec3,
        tile_data: &mut TileData,
        terrain: &TerrainData,
        _dt: f32,
    ) -> Option<TexelRect> {
        // Hole mask resolution must match the heightmap resolution
        // (loader validates this); guard defensively anyway so a
        // hand-built TileData cannot trip an out-of-bounds.
        let resolution = terrain.heightmap_resolution;
        if tile_data.hole_mask.resolution() != resolution {
            return None;
        }
        let region = brush_texel_rect(brush, hit_point, tile_data.coord, terrain)?;
        let region = region.clip_to(resolution);
        if region.is_empty() {
            return None;
        }
        let threshold = self.threshold.clamp(0.0, 1.0);
        let tile_origin_x = tile_data.coord.x as f32 * terrain.tile_world_size;
        let tile_origin_y = tile_data.coord.y as f32 * terrain.tile_world_size;
        let texel_size = terrain.tile_world_size / (resolution.saturating_sub(1)).max(1) as f32;
        let new_state = matches!(self.action, HoleAction::Set);
        let mut affected = false;
        for y in region.y..region.y_end() {
            for x in region.x..region.x_end() {
                let world_x = tile_origin_x + x as f32 * texel_size;
                let world_y = tile_origin_y + y as f32 * texel_size;
                let intensity = brush.intensity_at(glam::Vec2::new(
                    world_x - hit_point.x,
                    world_y - hit_point.z,
                ));
                if intensity < threshold {
                    continue;
                }
                // `set_hole` returns Err only on out-of-bounds, which
                // the rect clip already prevents. Logging would be
                // noise; the bounded loop guarantees Ok.
                if tile_data.hole_mask.set_hole(x, y, new_state).is_ok() {
                    affected = true;
                }
            }
        }
        if affected {
            Some(region)
        } else {
            None
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "../tests/authoring/hole/mod.rs"]
mod tests;
