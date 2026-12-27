use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_render::sort_key::{decode_atlas, decode_layer, decode_order, decode_translucent};

#[test]
fn tilemap_sort_key_round_trips_fields() {
    let key = encode_tilemap_sort_key(SortLayer::new(3), SortOrder::new(-7), 5);
    assert_eq!(decode_layer(key), SortLayer::new(3));
    assert_eq!(decode_order(key), SortOrder::new(-7));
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
        let (layer, order) = (SortLayer::new(layer), SortOrder::new(order));
        let key = encode_tilemap_sort_key(layer, order, atlas);
        assert_eq!(decode_layer(key), layer, "layer round-trip");
        assert_eq!(decode_order(key), order, "order round-trip");
        // Atlas index above 24 bits is clamped by `sort_key::encode`; we
        // assert the decode reflects the clamp rather than the raw input.
        let expected_atlas = atlas.min(acacia_render::sort_key::MAX_ATLAS_INDEX);
        assert_eq!(decode_atlas(key), expected_atlas, "atlas round-trip");
        assert!(!decode_translucent(key));
    }
}

#[test]
fn higher_layer_dominates_lower_atlas_index() {
    let layer0_max = encode_tilemap_sort_key(SortLayer::new(0), SortOrder::new(i16::MAX), u32::MAX);
    let layer1_min = encode_tilemap_sort_key(SortLayer::new(1), SortOrder::new(i16::MIN), 0);
    assert!(layer0_max < layer1_min, "higher sort_layer must always sort later");
}

#[test]
fn tilemaps_and_sprites_sort_in_the_same_layer_namespace() {
    // A sprite with `sort_layer=0, order=5` sorts identically to a
    // tilemap with the same values — both share the same key encoding.
    let (layer, order) = (SortLayer::new(0), SortOrder::new(5));
    let tilemap_key = encode_tilemap_sort_key(layer, order, 1);
    let sprite_key = acacia_render::sort_key::encode(layer, false, order, 0.0, 1, 0);
    assert_eq!(tilemap_key, sprite_key);
}

#[test]
fn atlas_index_only_orders_within_a_layer() {
    // Within a single (layer, order) bucket, atlas_index breaks the tie
    // exactly the same way sprites would — but since the two render
    // paths build independent atlas-index tables, the absolute index
    // values are not comparable across paths. The encoding is identical;
    // the table contents diverge.
    let tilemap_a = encode_tilemap_sort_key(SortLayer::new(0), SortOrder::new(0), 1);
    let tilemap_b = encode_tilemap_sort_key(SortLayer::new(0), SortOrder::new(0), 2);
    assert!(tilemap_a < tilemap_b, "atlas_index must order within a layer");
}

#[test]
fn tilemap_sort_key_with_depth_orders_ascending_and_round_trips() {
    use acacia_render::sort_key::decode_depth;

    let (layer, order) = (SortLayer::new(2), SortOrder::new(4));
    let north = encode_tilemap_sort_key_with_depth(layer, order, -12.5, 0);
    let mid = encode_tilemap_sort_key_with_depth(layer, order, 0.0, 0);
    let south = encode_tilemap_sort_key_with_depth(layer, order, 12.5, 0);

    assert!(north < mid && mid < south);
    assert_eq!(decode_depth(north), -12.5);
    assert_eq!(decode_depth(mid), 0.0);
    assert_eq!(decode_depth(south), 12.5);
    assert_eq!(mid, encode_tilemap_sort_key(layer, order, 0));
}
