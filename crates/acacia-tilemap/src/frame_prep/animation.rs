//! Tileset tile animation for the frame-prep path.
//!
//! A tile with a non-empty [`TileDef::animation`](crate::tileset::TileDef)
//! draws its current frame's tile instead of itself. All animated tiles share
//! one clock, `Time::total_secs`: the sum of the update deltas `Animator2D`
//! advances by, so tiles play, pause and step exactly when sprite animation
//! does. A tile's frame is that clock modulo the sum of its frame durations.
//!
//! Animation only changes lookup-table entries. An animated tileset's UV and
//! geometry tables are its unanimated tables with each animated tile's entry
//! replaced by its current frame tile's entry. The tables' `animation_step`
//! key changes exactly when some animated tile's drawn frame changes, so a
//! frame change rebuilds and re-uploads just those two tables; cell packing,
//! the prepared-tilemap cache and tile colliders never see it.

use std::{collections::HashMap, sync::Arc};

use acacia_core::AssetId;

use super::{CollectedTilemap, TilemapGeometryTableKey, TilemapLookupTableKey};
use crate::tileset::{TileAnimationFrame, Tileset};

/// Animation state of every tileset frame prep has drawn.
#[derive(Debug, Default)]
pub(super) struct TileAnimations {
    tilesets: HashMap<TilesetAnimationKey, TilesetAnimation>,
    /// Last animation step handed out. Steps are never reused, so a table key
    /// never names two different sets of frames, not even across `clear`.
    last_step: u64,
}

/// A tileset as the lookup-table keys identify it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct TilesetAnimationKey {
    tileset: AssetId,
    tile_count: u32,
}

#[derive(Debug)]
struct TilesetAnimation {
    /// The tileset's animated tiles; empty for a static tileset.
    tiles: Vec<AnimatedTile>,
    /// Animation step of the frames in `tiles`. 0 until a tile first draws
    /// another tile's image, matching the unanimated tables.
    step: u64,
    /// Clock `tiles` was last resolved at.
    clock_secs: Option<f64>,
    /// Tables for `step`, kept until the step or the base tables change.
    tile_uvs: Option<(TilemapLookupTableKey, Arc<[[f32; 4]]>)>,
    tile_geom: Option<(TilemapGeometryTableKey, Arc<[[f32; 4]]>)>,
}

#[derive(Debug, Clone, Copy)]
struct AnimatedTile {
    tile: u32,
    /// Tile whose image `tile` currently draws.
    frame_tile: u32,
}

impl TileAnimations {
    pub(super) fn clear(&mut self) {
        self.tilesets.clear();
    }

    /// Swap `collected`'s unanimated lookup tables, and their upload keys,
    /// for the animated ones of `tileset` at `clock_secs`. A tileset without
    /// animated tiles costs one map lookup and keeps its tables.
    pub(super) fn apply(
        &mut self,
        tileset: &Tileset,
        clock_secs: f64,
        collected: &mut CollectedTilemap,
    ) {
        let base = collected.upload_keys.tile_uvs;
        let animation = self
            .tilesets
            .entry(TilesetAnimationKey {
                tileset: base.tileset,
                tile_count: base.tile_count,
            })
            .or_insert_with(|| TilesetAnimation::new(tileset));
        if animation.tiles.is_empty() {
            return;
        }
        if animation.clock_secs != Some(clock_secs) {
            animation.clock_secs = Some(clock_secs);
            if animation.resolve(tileset, clock_secs) {
                self.last_step += 1;
                animation.step = self.last_step;
            }
        }
        if animation.step != 0 {
            animation.swap_tables(collected);
        }
    }
}

impl TilesetAnimation {
    fn new(tileset: &Tileset) -> Self {
        let tiles = (0u32..)
            .zip(&tileset.tiles)
            .filter(|(_, def)| !def.animation.is_empty())
            .map(|(tile, _)| AnimatedTile {
                tile,
                frame_tile: tile,
            })
            .collect();
        Self {
            tiles,
            step: 0,
            clock_secs: None,
            tile_uvs: None,
            tile_geom: None,
        }
    }

    /// Resolve every animated tile's frame at `clock_secs`; `true` when any
    /// tile now draws a different image.
    fn resolve(&mut self, tileset: &Tileset, clock_secs: f64) -> bool {
        let mut changed = false;
        for animated in &mut self.tiles {
            let frame_tile = tileset
                .tile(animated.tile)
                .and_then(|def| frame_tile_at(&def.animation, clock_secs))
                .unwrap_or(animated.tile);
            changed |= frame_tile != animated.frame_tile;
            animated.frame_tile = frame_tile;
        }
        changed
    }

    fn swap_tables(&mut self, collected: &mut CollectedTilemap) {
        let tile_uvs_key = TilemapLookupTableKey {
            animation_step: self.step,
            ..collected.upload_keys.tile_uvs
        };
        let tile_geom_key = TilemapGeometryTableKey {
            animation_step: self.step,
            ..collected.upload_keys.tile_geom
        };
        collected.tile_uvs = animated_table(
            &mut self.tile_uvs,
            tile_uvs_key,
            &collected.tile_uvs,
            &self.tiles,
        );
        collected.tile_geom = animated_table(
            &mut self.tile_geom,
            tile_geom_key,
            &collected.tile_geom,
            &self.tiles,
        );
        collected.upload_keys.tile_uvs = tile_uvs_key;
        collected.upload_keys.tile_geom = tile_geom_key;
    }
}

/// Tile `frames` draws at `clock_secs`. The clock wraps at the sum of the
/// frame durations and each frame covers `[start, start + duration)`, the
/// same forward loop as a sprite animation clip.
fn frame_tile_at(frames: &[TileAnimationFrame], clock_secs: f64) -> Option<u32> {
    let cycle_secs: f64 = frames
        .iter()
        .map(|frame| f64::from(frame.duration_secs))
        .sum();
    let mut time = clock_secs.rem_euclid(cycle_secs);
    for frame in frames {
        let duration = f64::from(frame.duration_secs);
        if time < duration {
            return Some(frame.tile_id);
        }
        time -= duration;
    }
    frames.last().map(|frame| frame.tile_id)
}

/// `base` with every animated tile's entry replaced by its frame tile's
/// entry, reused from `cached` while its key matches.
fn animated_table<K: Copy + PartialEq>(
    cached: &mut Option<(K, Arc<[[f32; 4]]>)>,
    key: K,
    base: &[[f32; 4]],
    tiles: &[AnimatedTile],
) -> Arc<[[f32; 4]]> {
    if let Some((_, table)) = cached.as_ref().filter(|(cached_key, _)| *cached_key == key) {
        return table.clone();
    }
    let mut table = base.to_vec();
    for animated in tiles {
        let entry = table.get_mut(animated.tile as usize);
        if let (Some(entry), Some(frame)) = (entry, base.get(animated.frame_tile as usize)) {
            *entry = *frame;
        }
    }
    let table: Arc<[[f32; 4]]> = table.into();
    *cached = Some((key, table.clone()));
    table
}
