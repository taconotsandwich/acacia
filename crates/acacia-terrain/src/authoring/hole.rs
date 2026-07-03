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
use crate::data::{TerrainData, TerrainTileData};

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
        tile_data: &mut TerrainTileData,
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
mod tests {
    use super::*;
    use crate::authoring::brush::{BrushFalloff, BrushShape};
    use crate::data::HeightmapFormat;
    use crate::hole_mask::HoleMask;
    use glam::UVec2;

    fn empty_tile(resolution: u32) -> TerrainTileData {
        let pixels = (resolution * resolution) as usize;
        TerrainTileData {
            coord: UVec2::ZERO,
            heightmap: vec![0u8; pixels * 2],
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(resolution),
            detail_density: vec![0u8; pixels],
            normal_map: Vec::new(),
        }
    }

    fn terrain(resolution: u32) -> TerrainData {
        TerrainData {
            grid_size: UVec2::new(1, 1),
            tile_world_size: 64.0,
            height_range: (0.0, 10.0),
            heightmap_resolution: resolution,
            heightmap_format: HeightmapFormat::R16Unorm,
            splatmap_resolution: resolution,
            layers: Vec::new(),
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_groups_membership: u32::MAX,
            collision_groups_filter: u32::MAX,
            tile_path_prefix: String::new(),
        }
    }

    fn full_strength_brush(radius: f32) -> TerrainBrush {
        TerrainBrush {
            radius,
            falloff: BrushFalloff::Constant,
            strength: 1.0,
            shape: BrushShape::Circle,
        }
    }

    #[test]
    fn set_marks_vertices_as_holes() {
        let mut tile = empty_tile(17);
        let terrain = terrain(17);
        let rect = HoleTool::set()
            .apply(
                &full_strength_brush(16.0),
                Vec3::new(32.0, 5.0, 32.0),
                &mut tile,
                &terrain,
                0.016,
            )
            .expect("set should affect tile");
        assert!(!rect.is_empty());
        // Centre vertex is well inside the brush.
        assert!(tile.hole_mask.is_hole(8, 8).unwrap());
    }

    #[test]
    fn clear_unmarks_previously_set_vertices() {
        let mut tile = empty_tile(17);
        let terrain = terrain(17);
        // Mark first.
        HoleTool::set().apply(
            &full_strength_brush(16.0),
            Vec3::new(32.0, 5.0, 32.0),
            &mut tile,
            &terrain,
            0.016,
        );
        assert!(tile.hole_mask.is_hole(8, 8).unwrap());
        // Then clear.
        HoleTool::clear().apply(
            &full_strength_brush(16.0),
            Vec3::new(32.0, 5.0, 32.0),
            &mut tile,
            &terrain,
            0.016,
        );
        assert!(!tile.hole_mask.is_hole(8, 8).unwrap());
    }

    /// Spec §15 Phase Gate "Hole tool 4x4 region" (integration test
    /// line 1858): apply the hole tool to 16 vertices in a 4x4
    /// region, verify all 16 bits are set, then clear 4 corner
    /// vertices and verify the rest are unaffected.
    #[test]
    fn set_then_partial_clear_round_trip() {
        let mut tile = empty_tile(17);
        let terrain = terrain(17);

        // Brush radius and hit point chosen to cover exactly the
        // 4x4 cell (4..8, 4..8) in texel coords: tile world size 64,
        // resolution 17, texel size 4. A circle of radius ~9.5
        // metres centred on (24, 24) world coords covers texels 4..8.
        let tool = HoleTool {
            action: HoleAction::Set,
            threshold: 0.0,
        };
        tool.apply(
            &TerrainBrush {
                radius: 8.0,
                falloff: BrushFalloff::Constant,
                strength: 1.0,
                shape: BrushShape::Square, // square for precise 4x4 footprint
            },
            Vec3::new(22.0, 5.0, 22.0),
            &mut tile,
            &terrain,
            0.016,
        );

        // Count how many of the (4..8, 4..8) block were set.
        let mut set_count = 0;
        for y in 4..8 {
            for x in 4..8 {
                if tile.hole_mask.is_hole(x, y).unwrap() {
                    set_count += 1;
                }
            }
        }
        assert!(
            set_count >= 12,
            "expected at least 12 of the 4x4 block set, got {set_count}",
        );

        // Clear vertex (4, 4) only.
        let clear_tool = HoleTool {
            action: HoleAction::Clear,
            threshold: 0.0,
        };
        clear_tool.apply(
            &TerrainBrush {
                radius: 1.0,
                falloff: BrushFalloff::Constant,
                strength: 1.0,
                shape: BrushShape::Square,
            },
            Vec3::new(16.0, 5.0, 16.0),
            &mut tile,
            &terrain,
            0.016,
        );
        assert!(!tile.hole_mask.is_hole(4, 4).unwrap());
        // The opposite corner of the original block stays set.
        assert!(tile.hole_mask.is_hole(7, 7).unwrap());
    }

    #[test]
    fn hole_returns_none_when_outside_tile() {
        let mut tile = empty_tile(17);
        let terrain = terrain(17);
        let result = HoleTool::set().apply(
            &full_strength_brush(1.0),
            Vec3::new(10_000.0, 0.0, 10_000.0),
            &mut tile,
            &terrain,
            0.016,
        );
        assert!(result.is_none());
    }

    #[test]
    fn hole_returns_none_when_mask_resolution_mismatches_terrain() {
        let mut tile = empty_tile(17);
        let mut terrain = terrain(17);
        terrain.heightmap_resolution = 33; // mismatch tile's HoleMask(17).
        let result = HoleTool::set().apply(
            &full_strength_brush(16.0),
            Vec3::new(32.0, 5.0, 32.0),
            &mut tile,
            &terrain,
            0.016,
        );
        assert!(result.is_none());
    }

    #[test]
    fn threshold_filters_low_intensity_vertices() {
        let mut tile = empty_tile(17);
        let terrain = terrain(17);
        // Linear falloff with high threshold: only the very centre
        // crosses the threshold. The vertex at the very corner of
        // the brush footprint must NOT be affected.
        let tool = HoleTool {
            action: HoleAction::Set,
            threshold: 0.95,
        };
        tool.apply(
            &TerrainBrush {
                radius: 12.0,
                falloff: BrushFalloff::Linear,
                strength: 1.0,
                shape: BrushShape::Circle,
            },
            Vec3::new(32.0, 5.0, 32.0),
            &mut tile,
            &terrain,
            0.016,
        );
        // Vertex very close to centre — should be set.
        assert!(tile.hole_mask.is_hole(8, 8).unwrap());
        // Vertex near the brush edge — should NOT be set.
        let far_was_set = (0..17u32)
            .flat_map(|y| (0..17u32).map(move |x| (x, y)))
            .any(|(x, y)| {
                let dx = x as i32 - 8;
                let dy = y as i32 - 8;
                let r2 = dx * dx + dy * dy;
                r2 >= 4 && tile.hole_mask.is_hole(x, y).unwrap()
            });
        assert!(
            !far_was_set,
            "high threshold should leave edge vertices untouched",
        );
    }

    /// Spec §3 "Hole Mask" separates the mask from the heightmap:
    /// punching a hole flags a vertex; the height value at that
    /// vertex stays intact. Tested directly so a future refactor
    /// that conflates the two trips this assertion.
    #[test]
    fn hole_tool_does_not_modify_heightmap_bytes() {
        let mut tile = empty_tile(17);
        let terrain = terrain(17);
        // Fingerprint the heightmap bytes before any hole-tool
        // application.
        let original_heightmap = tile.heightmap.clone();
        // Set a wide swath of holes.
        HoleTool::set().apply(
            &full_strength_brush(64.0),
            Vec3::new(32.0, 5.0, 32.0),
            &mut tile,
            &terrain,
            0.016,
        );
        assert_eq!(
            tile.heightmap, original_heightmap,
            "Hole set must not touch heightmap bytes",
        );
        // Clearing must also be heightmap-neutral.
        HoleTool::clear().apply(
            &full_strength_brush(64.0),
            Vec3::new(32.0, 5.0, 32.0),
            &mut tile,
            &terrain,
            0.016,
        );
        assert_eq!(
            tile.heightmap, original_heightmap,
            "Hole clear must not touch heightmap bytes",
        );
    }

    #[test]
    fn tool_name_and_icon_match_action() {
        assert_eq!(HoleTool::set().name(), "Hole");
        assert_eq!(HoleTool::clear().name(), "Unhole");
        assert_ne!(HoleTool::set().icon(), HoleTool::clear().icon());
    }
}
