//! Property: the 64-bit sort-key layout round-trips.
//!
//! The 64-bit sort key
//!
//! ```text
//! | sort_layer(8) | sort_order(16) | atlas_id(16) | entity_index(24) |
//! |  bits 56-63   |  bits 40-55    |  bits 24-39  |   bits 0-23      |
//! ```
//!
//! encodes and decodes round-trip losslessly for every valid input. This
//! test lives in `acacia-material` because the `SortKey` type is defined in
//! `acacia_material::sort_key`; placing it in `acacia-render` would create a
//! reverse dependency cycle (`acacia-material` already depends on
//! `acacia-render`).

use acacia_material::SortKey;

const MAX_ENTITY_INDEX: u32 = (1u32 << 24) - 1;

#[test]
fn round_trip_zeros() {
    let key = SortKey::encode(0, 0, 0, 0);
    assert_eq!(key.decode(), (0, 0, 0, 0));
}

#[test]
fn round_trip_maximums() {
    let key = SortKey::encode(u8::MAX, u16::MAX, u16::MAX, MAX_ENTITY_INDEX);
    let (layer, order, atlas, entity) = key.decode();
    assert_eq!(layer, u8::MAX);
    assert_eq!(order, u16::MAX);
    assert_eq!(atlas, u16::MAX);
    assert_eq!(entity, MAX_ENTITY_INDEX);
}

#[test]
fn round_trip_field_boundaries() {
    // Walk each field across its boundary values (0, 1, mid, max - 1, max).
    let layers = [0u8, 1, 127, u8::MAX - 1, u8::MAX];
    let orders = [0u16, 1, 32_768, u16::MAX - 1, u16::MAX];
    let atlases = [0u16, 1, 32_768, u16::MAX - 1, u16::MAX];
    let indices = [0u32, 1, 1 << 12, MAX_ENTITY_INDEX - 1, MAX_ENTITY_INDEX];

    for &layer in &layers {
        for &order in &orders {
            for &atlas in &atlases {
                for &index in &indices {
                    let key = SortKey::encode(layer, order, atlas, index);
                    let decoded = key.decode();
                    assert_eq!(
                        decoded,
                        (layer, order, atlas, index),
                        "round-trip failed for ({layer}, {order}, {atlas}, {index})"
                    );
                }
            }
        }
    }
}

#[test]
fn round_trip_typical_drawcall_keys() {
    // A handful of representative draw calls a real frame might emit.
    let cases = [
        (0u8, 0u16, 0u16, 0u32),
        (1, 100, 0, 42),
        (5, 4096, 7, 1234),
        (10, 32_000, 65_000, 16_000_000),
        (255, 1, 1, 1),
    ];

    for (layer, order, atlas, entity) in cases {
        let key = SortKey::encode(layer, order, atlas, entity);
        assert_eq!(key.decode(), (layer, order, atlas, entity));
        assert_eq!(key.sort_layer(), layer);
        assert_eq!(key.sort_order(), order);
        assert_eq!(key.atlas_id(), atlas);
        assert_eq!(key.entity_index(), entity);
    }
}

#[test]
fn entity_index_above_24_bits_is_masked_consistently() {
    // The 24-bit entity index is masked, which is a documented part of the
    // encoding contract -- the decoder must return the masked value, not
    // the original input.
    let overflow_input = (1u32 << 24) + 7;
    let key = SortKey::encode(3, 1000, 50, overflow_input);
    let (_, _, _, decoded_index) = key.decode();
    assert_eq!(
        decoded_index, 7,
        "expected masked value (7), got {decoded_index}"
    );
}

#[test]
fn field_independence_under_round_trip() {
    // Encoding with only one field set must yield only that field on decode.
    let layer_only = SortKey::encode(42, 0, 0, 0).decode();
    assert_eq!(layer_only, (42, 0, 0, 0));

    let order_only = SortKey::encode(0, 31415, 0, 0).decode();
    assert_eq!(order_only, (0, 31415, 0, 0));

    let atlas_only = SortKey::encode(0, 0, 27182, 0).decode();
    assert_eq!(atlas_only, (0, 0, 27182, 0));

    let entity_only = SortKey::encode(0, 0, 0, 16_777_214).decode();
    assert_eq!(entity_only, (0, 0, 0, 16_777_214));
}
