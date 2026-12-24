use super::*;
use acacia_app::{SortLayer, SortOrder};

/// [`encode`] with the layer and order spelled as their raw values.
fn encode_raw(layer: u8, translucent: bool, order: i16, depth: f32, atlas_index: u32, tag: u16) -> u128 {
    encode(
        SortLayer::new(layer),
        translucent,
        SortOrder::new(order),
        depth,
        atlas_index,
        tag,
    )
}

#[test]
fn bias_round_trip_min_zero_max() {
    assert_eq!(bias_order(SortOrder::new(i16::MIN)), 0);
    assert_eq!(bias_order(SortOrder::new(0)), 0x8000);
    assert_eq!(bias_order(SortOrder::new(i16::MAX)), 0xFFFF);
}

#[test]
fn negative_orders_sort_before_positive() {
    let neg = encode_raw(0, false, -1, 0.0, 0, 0);
    let zero = encode_raw(0, false, 0, 0.0, 0, 0);
    let pos = encode_raw(0, false, 1, 0.0, 0, 0);
    assert!(neg < zero);
    assert!(zero < pos);
}

#[test]
fn higher_layer_sorts_later() {
    let layer0 = encode_raw(0, false, i16::MAX, 0.0, MAX_ATLAS_INDEX, u16::MAX);
    let layer1 = encode_raw(1, false, i16::MIN, 0.0, 0, 0);
    assert!(layer0 < layer1, "layer dominates even with maxed lower bits");
}

#[test]
fn order_sorts_before_translucency_in_same_layer() {
    let translucent = encode_raw(0, true, i16::MIN, 0.0, MAX_ATLAS_INDEX, u16::MAX);
    let opaque = encode_raw(0, false, i16::MIN + 1, 0.0, 0, 0);
    assert!(translucent < opaque, "order dominates even with maxed lower bits");
}

#[test]
fn opaque_sorts_before_translucent_at_same_order() {
    let opaque = encode_raw(0, false, 0, 0.0, MAX_ATLAS_INDEX, u16::MAX);
    let translucent = encode_raw(0, true, 0, 0.0, 0, 0);
    assert!(opaque < translucent);
}

#[test]
fn atlas_breaks_ties_within_same_order() {
    let a = encode_raw(0, false, 5, 0.0, 1, 0);
    let b = encode_raw(0, false, 5, 0.0, 2, 0);
    assert!(a < b);
}

#[test]
fn decode_round_trip() {
    let key = encode_raw(3, true, -1234, 0.0, 42, 0x1234);
    assert_eq!(decode_layer(key), SortLayer::new(3));
    assert!(decode_translucent(key));
    assert_eq!(decode_order(key), SortOrder::new(-1234));
    assert_eq!(decode_atlas(key), 42);
    assert_eq!(decode_tag(key), 0x1234);
}

#[test]
fn decode_round_trip_extremes() {
    let key = encode_raw(u8::MAX, false, i16::MAX, 0.0, MAX_ATLAS_INDEX, 0);
    assert_eq!(decode_layer(key), SortLayer::new(u8::MAX));
    assert!(!decode_translucent(key));
    assert_eq!(decode_order(key), SortOrder::new(i16::MAX));
    assert_eq!(decode_atlas(key), MAX_ATLAS_INDEX);

    let key = encode_raw(0, true, i16::MIN, 0.0, 0, 0);
    assert_eq!(decode_layer(key), SortLayer::new(0));
    assert!(decode_translucent(key));
    assert_eq!(decode_order(key), SortOrder::new(i16::MIN));
    assert_eq!(decode_atlas(key), 0);
}

#[test]
fn atlas_index_overflow_is_clamped() {
    // Past the 24-bit ceiling, clamps to MAX_ATLAS_INDEX rather than
    // wrapping into the order/translucency bits.
    let key = encode_raw(0, false, 0, 0.0, u32::MAX, 0);
    assert_eq!(decode_atlas(key), MAX_ATLAS_INDEX);
    assert!(!decode_translucent(key));
    assert_eq!(decode_order(key), SortOrder::new(0));
}

#[test]
fn sort_stability_across_typical_scene() {
    // A handful of mixed sprites should sort: by layer asc, then by order
    // asc, then opaque first, then by atlas index asc.
    let mut keys = [
        encode_raw(1, false, 0, 0.0, 0, 0),  // UI layer
        encode_raw(0, true, -10, 0.0, 0, 0), // default layer, translucent, order -10
        encode_raw(0, false, 0, 0.0, 1, 0),  // default layer, opaque, order 0, atlas 1
        encode_raw(0, false, 0, 0.0, 0, 0),  // default layer, opaque, order 0, atlas 0
        encode_raw(0, false, -5, 0.0, 0, 0), // default layer, opaque, order -5
        encode_raw(0, false, 5, 0.0, 0, 0),  // default layer, opaque, order 5
    ];
    keys.sort_unstable();
    assert_eq!(decode_layer(keys[0]), SortLayer::new(0));
    assert!(decode_translucent(keys[0]));
    assert_eq!(decode_order(keys[0]), SortOrder::new(-10));
    assert_eq!(decode_order(keys[1]), SortOrder::new(-5));
    assert_eq!(decode_order(keys[2]), SortOrder::new(0));
    assert_eq!(decode_atlas(keys[2]), 0);
    assert_eq!(decode_order(keys[3]), SortOrder::new(0));
    assert_eq!(decode_atlas(keys[3]), 1);
    assert_eq!(decode_order(keys[4]), SortOrder::new(5));
    assert_eq!(decode_layer(keys[5]), SortLayer::new(1));
}

#[test]
fn depth_breaks_ties_after_order_and_before_translucency() {
    let behind = encode_raw(0, true, 0, 0.25, MAX_ATLAS_INDEX, u16::MAX);
    let in_front = encode_raw(0, false, 0, 0.5, 0, 0);
    assert!(behind < in_front, "depth dominates translucency and atlas");
    let higher_order = encode_raw(0, false, 1, f32::MIN, 0, 0);
    assert!(in_front < higher_order, "order dominates depth");
}

#[test]
fn depth_keeps_full_float_precision_and_sign() {
    let depths = [f32::NEG_INFINITY, -2.5, -1e-6, 0.0, 1e-6, 0.3, 0.3f32.next_up(), 7.0];
    let keys: Vec<u128> = depths.iter().map(|&d| encode_raw(0, false, 0, d, 0, 0)).collect();
    assert!(keys.windows(2).all(|pair| pair[0] < pair[1]), "{keys:?}");
    for depth in depths {
        assert_eq!(decode_depth(encode_raw(2, true, -3, depth, 4, 5)), depth);
    }
}

#[test]
fn negative_zero_and_nan_depths_tie_with_zero() {
    let zero = encode_raw(0, false, 0, 0.0, 0, 0);
    assert_eq!(encode_raw(0, false, 0, -0.0, 0, 0), zero);
    assert_eq!(encode_raw(0, false, 0, f32::NAN, 0, 0), zero);
}

#[test]
fn layer_and_order_keep_their_bits() {
    // The layer index sits in bits 88..96 and the order, biased by 0x8000,
    // in bits 72..88, so keys of a layer and order sort as the raw pair did.
    let key = encode(SortLayer::new(0xA5), false, SortOrder::new(-2), 0.0, 0, 0);
    assert_eq!(key >> 72, (0xA5 << 16) | 0x7FFE);
    let pairs = [
        (0_u8, i16::MIN),
        (0, -1),
        (0, 0),
        (0, i16::MAX),
        (1, i16::MIN),
        (u8::MAX, 0),
    ];
    let keys: Vec<u128> = pairs
        .iter()
        .map(|&(layer, order)| encode_raw(layer, false, order, 0.0, 0, 0))
        .collect();
    assert!(keys.windows(2).all(|pair| pair[0] < pair[1]), "{keys:?}");
}
