//! Sort key encoding for tilemap layers.
//!
//! Tilemaps share the same 64-bit sort-key encoding as sprites
//! (`acacia_sprite::sort_key`). A tilemap layer is always opaque — translucent
//! tile passes would defeat the single-draw-call advantage of the storage-
//! buffer pipeline — so the translucency bit is fixed at `0`. The tag field
//! is reserved for future use and emits `0` for now.
//!
//! The atlas index is the per-frame dense atlas id assigned by the collect
//! step, identical to the sprite path; tilemap atlases and sprite atlases
//! share the same `(AssetId → u32)` table so a scene with both kinds of
//! draws produces a single coherent sort order.

use acacia_sprite::sort_key;

/// Encode a tilemap layer's sort key. Opaque, no tag.
#[inline]
pub fn encode_tilemap_sort_key(sort_layer: u8, sort_order: i16, atlas_index: u32) -> u64 {
    sort_key::encode(sort_layer, false, sort_order, atlas_index, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_sprite::sort_key::{decode_atlas, decode_layer, decode_order, decode_translucent};

    #[test]
    fn tilemap_sort_key_round_trips_fields() {
        let key = encode_tilemap_sort_key(3, -7, 5);
        assert_eq!(decode_layer(key), 3);
        assert_eq!(decode_order(key), -7);
        assert_eq!(decode_atlas(key), 5);
        assert!(!decode_translucent(key), "tilemap layers are always opaque");
    }

    #[test]
    fn higher_layer_dominates_lower_atlas_index() {
        let layer0_max = encode_tilemap_sort_key(0, i16::MAX, u32::MAX);
        let layer1_min = encode_tilemap_sort_key(1, i16::MIN, 0);
        assert!(
            layer0_max < layer1_min,
            "higher sort_layer must always sort later"
        );
    }

    #[test]
    fn tilemaps_and_sprites_sort_in_the_same_layer_namespace() {
        // A sprite with `sort_layer=0, order=5` sorts identically to a
        // tilemap with the same values — both share the same key encoding.
        let tilemap_key = encode_tilemap_sort_key(0, 5, 1);
        let sprite_key = acacia_sprite::sort_key::encode(0, false, 5, 1, 0);
        assert_eq!(tilemap_key, sprite_key);
    }
}
