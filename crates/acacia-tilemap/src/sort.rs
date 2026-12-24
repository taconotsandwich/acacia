//! Sort key encoding for tilemap layers.
//!
//! Tilemaps share the same sort-key encoding as sprites
//! (`acacia_render::sort_key`). A tilemap layer is always opaque — translucent
//! tile passes would defeat the single-draw-call advantage of the storage-
//! buffer pipeline — so the translucency bit is fixed at `0`. A tilemap does
//! not Y-sort, so its depth is `0`. The tag field is reserved for future use
//! and emits `0` for now.
//!
//! `sort_layer` and `sort_order` are coherent across sprite and tilemap
//! draws: an opaque sprite at `(layer=2, order=5)` and an opaque tilemap at
//! `(layer=2, order=5)` produce the same layer, order, depth and
//! translucency bits and therefore tie at the layer/order level. A
//! translucent sprite differs only in the translucency bit below the order,
//! so it draws after tilemaps of its own order and never above a
//! higher-order tilemap.
//!
//! The atlas index, by contrast, is **not** shared between the two paths.
//! Sprite collect (`acacia_render2d::collect_sprites`) builds a dense
//! `(sprite_atlas_id → u32)` table per frame; tilemap prep
//! (`prepare_tilemap_frame_system`) builds its own dense
//! `(tileset_atlas_id → u32)` table per frame. The same `AssetId` can land
//! at different indices in the two tables, so the `atlas_index` field is
//! only meaningful for batching *within* a render feature, not across
//! features. This keeps each path's table small and avoids coupling sprite
//! collect to the tilemap prep system.

use acacia_app::{SortLayer, SortOrder};
use acacia_render::sort_key;

/// Encode a tilemap layer's sort key. Opaque, no tag.
#[inline]
pub fn encode_tilemap_sort_key(sort_layer: SortLayer, sort_order: SortOrder, atlas_index: u32) -> u128 {
    sort_key::encode(sort_layer, false, sort_order, 0.0, atlas_index, 0)
}

#[cfg(test)]
#[path = "tests/sort/mod.rs"]
mod tests;
