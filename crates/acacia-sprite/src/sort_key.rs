//! u64 sort key encoding for the sprite render feature.
//!
//! Bit layout, MSB → LSB:
//! ```text
//! [ layer:8 | translucency:1 | order_biased:16 | atlas_index:24 | tag:15 ]
//! ```
//!
//! - `layer`         — `SpriteRenderer2D.sort_layer` (0..=255).
//! - `translucency`  — `1` for translucent, `0` for opaque / alpha-tested.
//!                     Translucents sort after opaques within a layer (MSB-first).
//! - `order_biased`  — `i16` order biased into `u16`: `i16::MIN → 0`, `0 → 0x8000`,
//!                     `i16::MAX → 0xFFFF`. So negative orders sort before positive.
//! - `atlas_index`   — per-frame dense index assigned by the collect step,
//!                     keyed by `AssetId(TextureAtlas)`. Stable within one
//!                     frame; deterministic across runs given the same atlas
//!                     set (no hot-reload flicker).
//! - `tag`           — reserved for future use (debug pins, additional buckets).
//!
//! Sort with `sort_unstable_by_key(|i| i.sort_key)`. A larger u64 sorts later,
//! which matches `[layer asc | opaque before translucent | order asc | atlas asc]`.

const LAYER_SHIFT: u32 = 56;
const TRANSLUCENCY_SHIFT: u32 = 55;
const ORDER_SHIFT: u32 = 39;
const ATLAS_SHIFT: u32 = 15;
const TAG_SHIFT: u32 = 0;

const LAYER_MASK: u64 = 0xFF;
const TRANSLUCENCY_MASK: u64 = 0x1;
const ORDER_MASK: u64 = 0xFFFF;
const ATLAS_MASK: u64 = 0xFF_FFFF;
const TAG_MASK: u64 = 0x7FFF;

const ORDER_BIAS: i32 = 0x8000;

/// Maximum atlas index that fits in the 24-bit slot.
pub const MAX_ATLAS_INDEX: u32 = (1 << 24) - 1;

/// Bias an `i16` order-in-layer into the 16-bit slot. `i16::MIN → 0`,
/// `0 → 0x8000`, `i16::MAX → 0xFFFF`.
#[inline]
pub fn bias_order(order: i16) -> u16 {
    (order as i32 + ORDER_BIAS) as u16
}

/// Encode a sort key.
///
/// `atlas_index` is silently clamped to 24 bits — overflow should be
/// impossible in practice (sort keys are built from a per-frame dense map),
/// but clamping avoids surprises if a future bug pushes a larger value.
#[inline]
pub fn encode(layer: u8, translucent: bool, order: i16, atlas_index: u32, tag: u16) -> u64 {
    let layer_bits = (layer as u64 & LAYER_MASK) << LAYER_SHIFT;
    let translucent_bits = (translucent as u64 & TRANSLUCENCY_MASK) << TRANSLUCENCY_SHIFT;
    let order_bits = (bias_order(order) as u64 & ORDER_MASK) << ORDER_SHIFT;
    let atlas_bits = (atlas_index.min(MAX_ATLAS_INDEX) as u64 & ATLAS_MASK) << ATLAS_SHIFT;
    let tag_bits = (tag as u64 & TAG_MASK) << TAG_SHIFT;
    layer_bits | translucent_bits | order_bits | atlas_bits | tag_bits
}

/// Decode the layer field.
#[inline]
pub fn decode_layer(key: u64) -> u8 {
    ((key >> LAYER_SHIFT) & LAYER_MASK) as u8
}

/// Decode the translucency bit.
#[inline]
pub fn decode_translucent(key: u64) -> bool {
    ((key >> TRANSLUCENCY_SHIFT) & TRANSLUCENCY_MASK) != 0
}

/// Decode the order field (returns the original `i16`).
#[inline]
pub fn decode_order(key: u64) -> i16 {
    let biased = ((key >> ORDER_SHIFT) & ORDER_MASK) as i32;
    (biased - ORDER_BIAS) as i16
}

/// Decode the atlas index.
#[inline]
pub fn decode_atlas(key: u64) -> u32 {
    ((key >> ATLAS_SHIFT) & ATLAS_MASK) as u32
}

/// Decode the tag.
#[inline]
pub fn decode_tag(key: u64) -> u16 {
    ((key >> TAG_SHIFT) & TAG_MASK) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bias_round_trip_min_zero_max() {
        assert_eq!(bias_order(i16::MIN), 0);
        assert_eq!(bias_order(0), 0x8000);
        assert_eq!(bias_order(i16::MAX), 0xFFFF);
    }

    #[test]
    fn negative_orders_sort_before_positive() {
        let neg = encode(0, false, -1, 0, 0);
        let zero = encode(0, false, 0, 0, 0);
        let pos = encode(0, false, 1, 0, 0);
        assert!(neg < zero);
        assert!(zero < pos);
    }

    #[test]
    fn higher_layer_sorts_later() {
        let layer0 = encode(0, false, i16::MAX, MAX_ATLAS_INDEX, u16::MAX);
        let layer1 = encode(1, false, i16::MIN, 0, 0);
        assert!(
            layer0 < layer1,
            "layer dominates even with maxed lower bits"
        );
    }

    #[test]
    fn opaque_sorts_before_translucent_in_same_layer() {
        let opaque = encode(0, false, i16::MAX, MAX_ATLAS_INDEX, u16::MAX);
        let translucent = encode(0, true, i16::MIN, 0, 0);
        assert!(opaque < translucent);
    }

    #[test]
    fn atlas_breaks_ties_within_same_order() {
        let a = encode(0, false, 5, 1, 0);
        let b = encode(0, false, 5, 2, 0);
        assert!(a < b);
    }

    #[test]
    fn decode_round_trip() {
        let key = encode(3, true, -1234, 42, 0x1234);
        assert_eq!(decode_layer(key), 3);
        assert!(decode_translucent(key));
        assert_eq!(decode_order(key), -1234);
        assert_eq!(decode_atlas(key), 42);
        assert_eq!(decode_tag(key), 0x1234);
    }

    #[test]
    fn decode_round_trip_extremes() {
        let key = encode(u8::MAX, false, i16::MAX, MAX_ATLAS_INDEX, 0);
        assert_eq!(decode_layer(key), u8::MAX);
        assert!(!decode_translucent(key));
        assert_eq!(decode_order(key), i16::MAX);
        assert_eq!(decode_atlas(key), MAX_ATLAS_INDEX);

        let key = encode(0, true, i16::MIN, 0, 0);
        assert_eq!(decode_layer(key), 0);
        assert!(decode_translucent(key));
        assert_eq!(decode_order(key), i16::MIN);
        assert_eq!(decode_atlas(key), 0);
    }

    #[test]
    fn atlas_index_overflow_is_clamped() {
        // Past the 24-bit ceiling, clamps to MAX_ATLAS_INDEX rather than
        // wrapping into the order/translucency bits.
        let key = encode(0, false, 0, u32::MAX, 0);
        assert_eq!(decode_atlas(key), MAX_ATLAS_INDEX);
        assert!(!decode_translucent(key));
        assert_eq!(decode_order(key), 0);
    }

    #[test]
    fn sort_stability_across_typical_scene() {
        // A handful of mixed sprites should sort: by layer asc, opaque first,
        // then by order asc, then by atlas index asc.
        let mut keys = vec![
            encode(1, false, 0, 0, 0),  // UI layer
            encode(0, true, -10, 0, 0), // translucent before order 0
            encode(0, false, 0, 1, 0),  // default layer, opaque, order 0, atlas 1
            encode(0, false, 0, 0, 0),  // default layer, opaque, order 0, atlas 0
            encode(0, false, -5, 0, 0), // default layer, opaque, order -5
            encode(0, false, 5, 0, 0),  // default layer, opaque, order 5
        ];
        keys.sort_unstable();
        assert_eq!(decode_layer(keys[0]), 0);
        assert!(!decode_translucent(keys[0]));
        assert_eq!(decode_order(keys[0]), -5);
        assert_eq!(decode_order(keys[1]), 0);
        assert_eq!(decode_atlas(keys[1]), 0);
        assert_eq!(decode_order(keys[2]), 0);
        assert_eq!(decode_atlas(keys[2]), 1);
        assert_eq!(decode_order(keys[3]), 5);
        assert!(decode_translucent(keys[4]));
        assert_eq!(decode_layer(keys[5]), 1);
    }
}
