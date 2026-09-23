//! u64 sort key encoding for the sprite render feature.
//!
//! Bit layout, MSB → LSB:
//! ```text
//! [ layer:8 | order_biased:16 | translucency:1 | atlas_index:24 | tag:15 ]
//! ```
//!
//! - `layer`         — `SpriteRenderer.sort_layer` (0..=255).
//! - `order_biased`  — `i16` order biased into `u16`: `i16::MIN → 0`, `0 → 0x8000`,
//!   `i16::MAX → 0xFFFF`. So negative orders sort before positive.
//! - `translucency`  — `1` for translucent, `0` for opaque / alpha-tested.
//!   Only breaks ties within one `(layer, order)`: a translucent draw lands
//!   after opaque draws of its own order and never above a higher order. The
//!   2D pass alpha-blends every draw in painter order with no depth buffer,
//!   so nothing needs all opaque draws submitted before all translucent ones.
//! - `atlas_index`   — per-frame dense index assigned by the collect step,
//!   keyed by `AssetId(TextureAtlas)`. Stable within one frame; deterministic
//!   across runs given the same atlas set (no hot-reload flicker).
//! - `tag`           — reserved for future use (debug pins, additional buckets).
//!
//! Sort with `sort_unstable_by_key(|i| i.sort_key)`. A larger u64 sorts later,
//! which matches `[layer asc | order asc | opaque before translucent | atlas asc]`.

const LAYER_SHIFT: u32 = 56;
const ORDER_SHIFT: u32 = 40;
const TRANSLUCENCY_SHIFT: u32 = 39;
const ATLAS_SHIFT: u32 = 15;
const TAG_SHIFT: u32 = 0;

const LAYER_MASK: u64 = 0xFF;
const ORDER_MASK: u64 = 0xFFFF;
const TRANSLUCENCY_MASK: u64 = 0x1;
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
    let order_bits = (bias_order(order) as u64 & ORDER_MASK) << ORDER_SHIFT;
    let translucent_bits = (translucent as u64 & TRANSLUCENCY_MASK) << TRANSLUCENCY_SHIFT;
    let atlas_bits = (atlas_index.min(MAX_ATLAS_INDEX) as u64 & ATLAS_MASK) << ATLAS_SHIFT;
    let tag_bits = (tag as u64 & TAG_MASK) << TAG_SHIFT;
    layer_bits | order_bits | translucent_bits | atlas_bits | tag_bits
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
#[path = "tests/sort_key/mod.rs"]
mod tests;
