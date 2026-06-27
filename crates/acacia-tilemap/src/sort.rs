//! Sort key encoding for tilemap layers.
//!
//! Tilemaps share the same 64-bit sort-key encoding as sprites
//! (`acacia_render2d::sort_key`). A tilemap layer is always opaque — translucent
//! tile passes would defeat the single-draw-call advantage of the storage-
//! buffer pipeline — so the translucency bit is fixed at `0`. The tag field
//! is reserved for future use and emits `0` for now.
//!
//! `sort_layer` and `sort_order` are coherent across sprite and tilemap
//! draws: an opaque sprite at `(layer=2, order=5)` and an opaque tilemap at
//! `(layer=2, order=5)` produce the same upper 41 bits of the key and
//! therefore tie at the layer/order level.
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

use acacia_render2d::sort_key;

/// Encode a tilemap layer's sort key. Opaque, no tag.
#[inline]
pub fn encode_tilemap_sort_key(sort_layer: u8, sort_order: i16, atlas_index: u32) -> u64 {
    sort_key::encode(sort_layer, false, sort_order, atlas_index, 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_render2d::sort_key::{decode_atlas, decode_layer, decode_order, decode_translucent};

    #[test]
    fn tilemap_sort_key_round_trips_fields() {
        let key = encode_tilemap_sort_key(3, -7, 5);
        assert_eq!(decode_layer(key), 3);
        assert_eq!(decode_order(key), -7);
        assert_eq!(decode_atlas(key), 5);
        assert!(!decode_translucent(key), "tilemap layers are always opaque");
    }

    #[test]
    fn tilemap_sort_key_round_trips_boundary_values() {
        for (layer, order, atlas) in [
            (0u8, i16::MIN, 0u32),
            (u8::MAX, i16::MIN, 0),
            (0, i16::MAX, 0),
            (u8::MAX, i16::MAX, 0),
            (0, 0, u32::MAX),
        ] {
            let key = encode_tilemap_sort_key(layer, order, atlas);
            assert_eq!(decode_layer(key), layer, "layer round-trip");
            assert_eq!(decode_order(key), order, "order round-trip");
            // Atlas index above 24 bits is clamped by `sort_key::encode`; we
            // assert the decode reflects the clamp rather than the raw input.
            let expected_atlas = atlas.min(acacia_render2d::sort_key::MAX_ATLAS_INDEX);
            assert_eq!(decode_atlas(key), expected_atlas, "atlas round-trip");
            assert!(!decode_translucent(key));
        }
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
        let sprite_key = acacia_render2d::sort_key::encode(0, false, 5, 1, 0);
        assert_eq!(tilemap_key, sprite_key);
    }

    #[test]
    fn atlas_index_only_orders_within_a_layer() {
        // Within a single (layer, order) bucket, atlas_index breaks the tie
        // exactly the same way sprites would — but since the two render
        // paths build independent atlas-index tables, the absolute index
        // values are not comparable across paths. The encoding is identical;
        // the table contents diverge.
        let tilemap_a = encode_tilemap_sort_key(0, 0, 1);
        let tilemap_b = encode_tilemap_sort_key(0, 0, 2);
        assert!(
            tilemap_a < tilemap_b,
            "atlas_index must order within a layer"
        );
    }
}
