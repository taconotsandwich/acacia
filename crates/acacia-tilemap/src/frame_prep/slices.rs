//! Depth-sorted draw-slice decomposition for tilemaps carrying `YSort` or
//! `IsometricSort`.
//!
//! `tilemap.wgsl` already enumerates cells within `info.range()` in an order
//! where constant-Y bands occupy contiguous `tile_index = vid / 6` ranges:
//! - Orthogonal and Staggered-Y / Hexagonal-Y: one contiguous row per `ly`.
//! - Staggered-X / Hexagonal-X: each row's unshifted columns, then its shifted
//!   columns.
//! - Isometric: one contiguous diagonal `d = lx + ly` in ascending `d`.
//!
//! When sorting depends only on world Y (`YSort`, or `IsometricSort` with a
//! vertical axis), each non-empty band emits one draw slice reusing the
//! tilemap's single uniform and bind groups. When `IsometricSort` uses a
//! non-vertical projection axis (such as the default `(1, 1)` axis), cells
//! along a band vary in world X and emit per-occupied-cell slices (coalescing
//! adjacent cells that share a sort key) in the exact shader cell order.

use std::ops::Range;

use acacia_app::{SortLayer, SortOrder};
use acacia_core::Entity;
use acacia_ecs::world::World;
use acacia_render2d::{IsometricProjection, IsometricSort, YSort};
use glam::Vec2;

use crate::frame_prep::TilemapInfo;
use crate::sort::encode_tilemap_sort_key_with_depth;
use crate::tilemap::Tilemap2D;

const PROJECTION_ORTHOGONAL: u32 = 0;
const PROJECTION_ISOMETRIC: u32 = 1;
const PROJECTION_STAGGERED: u32 = 2;
const PROJECTION_HEXAGONAL: u32 = 3;

/// One contiguous vertex range of a tilemap draw sharing a single 2D sort key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TilemapDrawSlice {
    pub vertex_range: Range<u32>,
    pub sort_key: u128,
}

/// Depth-sorting mode resolved for a tilemap entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TilemapSortMode {
    #[default]
    None,
    YSort,
    IsometricSort {
        axis_bits: [u32; 2],
    },
}

impl TilemapSortMode {
    /// Construct an `IsometricSort` mode from `projection`.
    pub fn isometric(projection: IsometricProjection) -> Self {
        Self::IsometricSort {
            axis_bits: [projection.axis.x.to_bits(), projection.axis.y.to_bits()],
        }
    }

    /// Resolve `entity`'s active sort mode from `world`, matching
    /// `acacia_render2d::sort::sort_depth` (`YSort` takes precedence if both
    /// markers are attached).
    pub fn from_world(world: &World, entity: Entity) -> Self {
        let ysort = world.get_component::<YSort>(entity).is_some();
        let isometric = world.get_component::<IsometricSort>(entity).is_some();
        if ysort {
            if isometric {
                tracing::error!("entity has both YSort and IsometricSort; preferring YSort");
            }
            return Self::YSort;
        }
        if isometric {
            let projection = world
                .get_resource::<IsometricProjection>()
                .map(|projection| *projection)
                .unwrap_or_default();
            return Self::isometric(projection);
        }
        Self::None
    }

    fn axis(self) -> Option<Vec2> {
        match self {
            Self::IsometricSort { axis_bits } => {
                Some(Vec2::new(f32::from_bits(axis_bits[0]), f32::from_bits(axis_bits[1])))
            }
            Self::None | Self::YSort => None,
        }
    }

    fn depth_for(self, point: Vec2) -> f32 {
        match self {
            Self::None => 0.0,
            Self::YSort => -point.y,
            Self::IsometricSort { axis_bits } => {
                let axis = Vec2::new(f32::from_bits(axis_bits[0]), f32::from_bits(axis_bits[1]));
                -(point.x * axis.x + point.y * axis.y)
            }
        }
    }

    fn is_vertical_only(self) -> bool {
        match self.axis() {
            None => true,
            Some(axis) => axis.x.abs() <= 1e-5,
        }
    }
}

fn line_shifts(info: &TilemapInfo, line: u32) -> bool {
    ((line & 1) == 1) != ((info.stagger & TilemapInfo::STAGGER_FIRST_SHIFTED) != 0)
}

fn is_staggered(info: &TilemapInfo) -> bool {
    matches!(info.projection_kind, PROJECTION_STAGGERED | PROJECTION_HEXAGONAL)
}

fn cell_centre(info: &TilemapInfo, gx: u32, gy: u32) -> Vec2 {
    let origin = Vec2::from(info.origin);
    let size = Vec2::from(info.tile_world_size);
    match info.projection_kind {
        PROJECTION_ISOMETRIC => {
            let half = size * 0.5;
            origin + Vec2::new((gx as i32 - gy as i32) as f32, -(gx as i32 + gy as i32) as f32) * half
        }
        PROJECTION_STAGGERED | PROJECTION_HEXAGONAL => {
            let g = Vec2::new(gx as f32, gy as f32);
            if (info.stagger & TilemapInfo::STAGGER_AXIS_X) != 0 {
                let start = origin + Vec2::new(g.x * (size.x + info.hex_side) * 0.5, -g.y * size.y);
                if line_shifts(info, gx) {
                    start + Vec2::new(0.0, -0.5 * size.y)
                } else {
                    start
                }
            } else {
                let start = origin + Vec2::new(g.x * size.x, -g.y * (size.y + info.hex_side) * 0.5);
                if line_shifts(info, gy) {
                    start + Vec2::new(0.5 * size.x, 0.0)
                } else {
                    start
                }
            }
        }
        _ => origin + Vec2::new(gx as f32 + 0.5, gy as f32 + 0.5) * size,
    }
}

/// Decompose `info.range()` into depth-sorted vertex-range slices for
/// `sort_mode`. Returns an empty `Vec` for `TilemapSortMode::None` or when no
/// visible cell is occupied.
pub(crate) fn build_tilemap_draw_slices(
    tilemap: &Tilemap2D,
    info: &TilemapInfo,
    sort_layer: SortLayer,
    sort_order: SortOrder,
    atlas_index: u32,
    sort_mode: TilemapSortMode,
) -> Vec<TilemapDrawSlice> {
    if sort_mode == TilemapSortMode::None {
        return Vec::new();
    }
    let range = info.range();
    let range_w = range.width();
    let range_h = range.height();
    if range_w == 0 || range_h == 0 {
        return Vec::new();
    }
    let total_vertices = u64::from(range_w).saturating_mul(u64::from(range_h)).saturating_mul(6);
    if u32::try_from(total_vertices).is_err() {
        return Vec::new();
    }

    let grid_width = info.grid_width as usize;
    let tiles = tilemap.tiles();
    let cell_occupied = |gx: u32, gy: u32| -> bool {
        (gy as usize)
            .checked_mul(grid_width)
            .and_then(|row| row.checked_add(gx as usize))
            .and_then(|idx| tiles.get(idx))
            .is_some_and(|cell| !cell.is_empty())
    };
    let encode_slice = |first_tile: u32, end_tile: u32, depth: f32| TilemapDrawSlice {
        vertex_range: (first_tile * 6)..(end_tile * 6),
        sort_key: encode_tilemap_sort_key_with_depth(sort_layer, sort_order, depth, atlas_index),
    };

    if sort_mode.is_vertical_only() {
        return build_vertical_band_slices(info, range_w, range_h, sort_mode, cell_occupied, encode_slice);
    }
    build_projected_cell_slices(
        info,
        range_w,
        range_h,
        sort_layer,
        sort_order,
        atlas_index,
        sort_mode,
        cell_occupied,
    )
}

fn build_vertical_band_slices(
    info: &TilemapInfo,
    range_w: u32,
    range_h: u32,
    sort_mode: TilemapSortMode,
    cell_occupied: impl Fn(u32, u32) -> bool,
    encode_slice: impl Fn(u32, u32, f32) -> TilemapDrawSlice,
) -> Vec<TilemapDrawSlice> {
    let range = info.range();
    let mut slices = Vec::new();

    if info.projection_kind == PROJECTION_ISOMETRIC {
        let diag_count = range_w + range_h - 1;
        slices.reserve(diag_count as usize);
        let mut first_tile = 0u32;
        for d in 0..diag_count {
            let ly_start = d.saturating_sub(range_w - 1);
            let ly_end = d.min(range_h - 1);
            let diag_len = ly_end - ly_start + 1;
            let end_tile = first_tile + diag_len;
            let occupied = (ly_start..=ly_end).any(|ly| {
                let lx = d - ly;
                cell_occupied(range.min_x + lx, range.min_y + ly)
            });
            if occupied {
                let centre_y =
                    info.origin[1] - (range.min_x + range.min_y + d) as f32 * (info.tile_world_size[1] * 0.5);
                let depth = sort_mode.depth_for(Vec2::new(info.origin[0], centre_y));
                slices.push(encode_slice(first_tile, end_tile, depth));
            }
            first_tile = end_tile;
        }
        return slices;
    }

    if is_staggered(info) && (info.stagger & TilemapInfo::STAGGER_AXIS_X) != 0 {
        slices.reserve((range_h * 2) as usize);
        let first_unshifted = u32::from(line_shifts(info, range.min_x));
        let unshifted_count = (range_w + 1 - first_unshifted) / 2;
        let shifted_count = range_w - unshifted_count;
        for ly in 0..range_h {
            let gy = range.min_y + ly;
            let row_start = ly * range_w;
            if unshifted_count > 0 {
                let occupied = (0..unshifted_count).any(|k| {
                    let lx = first_unshifted + 2 * k;
                    cell_occupied(range.min_x + lx, gy)
                });
                if occupied {
                    let centre_y = info.origin[1] - gy as f32 * info.tile_world_size[1];
                    let depth = sort_mode.depth_for(Vec2::new(info.origin[0], centre_y));
                    slices.push(encode_slice(row_start, row_start + unshifted_count, depth));
                }
            }
            if shifted_count > 0 {
                let occupied = (0..shifted_count).any(|k| {
                    let lx = (1 - first_unshifted) + 2 * k;
                    cell_occupied(range.min_x + lx, gy)
                });
                if occupied {
                    let centre_y = info.origin[1] - (gy as f32 + 0.5) * info.tile_world_size[1];
                    let depth = sort_mode.depth_for(Vec2::new(info.origin[0], centre_y));
                    slices.push(encode_slice(row_start + unshifted_count, row_start + range_w, depth));
                }
            }
        }
        return slices;
    }

    slices.reserve(range_h as usize);
    let ref_x = info.origin[0] + (range.min_x as f32 + range_w as f32 * 0.5) * info.tile_world_size[0];
    for ly in 0..range_h {
        let gy = range.min_y + ly;
        let row_start = ly * range_w;
        if !(0..range_w).any(|lx| cell_occupied(range.min_x + lx, gy)) {
            continue;
        }
        let centre_y = if info.projection_kind == PROJECTION_ORTHOGONAL {
            info.origin[1] + (gy as f32 + 0.5) * info.tile_world_size[1]
        } else {
            info.origin[1] - gy as f32 * (info.tile_world_size[1] + info.hex_side) * 0.5
        };
        let depth = sort_mode.depth_for(Vec2::new(ref_x, centre_y));
        slices.push(encode_slice(row_start, row_start + range_w, depth));
    }
    slices
}

#[allow(clippy::too_many_arguments)]
fn build_projected_cell_slices(
    info: &TilemapInfo,
    range_w: u32,
    range_h: u32,
    sort_layer: SortLayer,
    sort_order: SortOrder,
    atlas_index: u32,
    sort_mode: TilemapSortMode,
    cell_occupied: impl Fn(u32, u32) -> bool,
) -> Vec<TilemapDrawSlice> {
    let range = info.range();
    let mut slices: Vec<TilemapDrawSlice> = Vec::new();
    let mut push_cell = |tile_index: u32, lx: u32, ly: u32| {
        let gx = range.min_x + lx;
        let gy = range.min_y + ly;
        if !cell_occupied(gx, gy) {
            return;
        }
        let depth = sort_mode.depth_for(cell_centre(info, gx, gy));
        let sort_key = encode_tilemap_sort_key_with_depth(sort_layer, sort_order, depth, atlas_index);
        let start = tile_index * 6;
        let end = start + 6;
        if let Some(last) = slices.last_mut()
            && last.vertex_range.end == start
            && last.sort_key == sort_key
        {
            last.vertex_range.end = end;
        } else {
            slices.push(TilemapDrawSlice {
                vertex_range: start..end,
                sort_key,
            });
        }
    };

    if info.projection_kind == PROJECTION_ISOMETRIC {
        let diag_count = range_w + range_h - 1;
        let mut tile_index = 0u32;
        for d in 0..diag_count {
            let ly_start = d.saturating_sub(range_w - 1);
            let ly_end = d.min(range_h - 1);
            for ly in ly_start..=ly_end {
                let lx = d - ly;
                push_cell(tile_index, lx, ly);
                tile_index += 1;
            }
        }
        return slices;
    }

    if is_staggered(info) && (info.stagger & TilemapInfo::STAGGER_AXIS_X) != 0 {
        let first_unshifted = u32::from(line_shifts(info, range.min_x));
        let unshifted_count = (range_w + 1 - first_unshifted) / 2;
        let shifted_count = range_w - unshifted_count;
        let mut tile_index = 0u32;
        for ly in 0..range_h {
            for k in 0..unshifted_count {
                push_cell(tile_index, first_unshifted + 2 * k, ly);
                tile_index += 1;
            }
            for k in 0..shifted_count {
                push_cell(tile_index, (1 - first_unshifted) + 2 * k, ly);
                tile_index += 1;
            }
        }
        return slices;
    }

    let mut tile_index = 0u32;
    for ly in 0..range_h {
        for lx in 0..range_w {
            push_cell(tile_index, lx, ly);
            tile_index += 1;
        }
    }
    slices
}
