//! u128 sort key encoding for the sprite render feature.
//!
//! Bit layout of the low 96 bits, MSB → LSB:
//! ```text
//! [ layer:8 | order_biased:16 | depth:32 | translucency:1 | atlas_index:24 | tag:15 ]
//! ```
//!
//! - `layer`         — the draw's [`SortLayer`] index (0..=255).
//! - `order_biased`  — its [`SortOrder`] biased into `u16`: `i16::MIN → 0`,
//!   `0 → 0x8000`, `i16::MAX → 0xFFFF`. So negative orders sort before positive.
//! - `depth`         — the `f32` a `YSort` or `IsometricSort` sprite sorts by
//!   within one `(layer, order)`, mapped to bits that order like the float
//!   (`0` for everything else). It breaks ties only after the layer and
//!   order, as Unity's transparency sort axis does, and keeps the float's
//!   full precision.
//! - `translucency`  — `1` for translucent, `0` for opaque / alpha-tested.
//!   Only breaks ties within one `(layer, order, depth)`: a translucent draw
//!   lands after opaque draws of its own order and never above a higher
//!   order. The 2D pass alpha-blends every draw in painter order with no
//!   depth buffer, so nothing needs all opaque draws submitted before all
//!   translucent ones.
//! - `atlas_index`   — per-frame dense index assigned by the collect step,
//!   keyed by `AssetId(TextureAtlas)`. Stable within one frame; deterministic
//!   across runs given the same atlas set (no hot-reload flicker).
//! - `tag`           — reserved for future use (debug pins, additional buckets).
//!
//! Sort with `sort_unstable_by_key(|i| i.sort_key)`. A larger key sorts later,
//! which matches
//! `[layer asc | order asc | depth asc | opaque before translucent | atlas asc]`.

use acacia_app::{SortLayer, SortOrder};

const LAYER_SHIFT: u32 = 88;
const ORDER_SHIFT: u32 = 72;
const DEPTH_SHIFT: u32 = 40;
const TRANSLUCENCY_SHIFT: u32 = 39;
const ATLAS_SHIFT: u32 = 15;
const TAG_SHIFT: u32 = 0;

const LAYER_MASK: u128 = 0xFF;
const ORDER_MASK: u128 = 0xFFFF;
const DEPTH_MASK: u128 = 0xFFFF_FFFF;
const TRANSLUCENCY_MASK: u128 = 0x1;
const ATLAS_MASK: u128 = 0xFF_FFFF;
const TAG_MASK: u128 = 0x7FFF;

const ORDER_BIAS: i32 = 0x8000;
const SIGN_BIT: u32 = 0x8000_0000;

/// Maximum atlas index that fits in the 24-bit slot.
pub const MAX_ATLAS_INDEX: u32 = (1 << 24) - 1;

/// Bias a [`SortOrder`] into a 16-bit slot whose unsigned order is the
/// order's. `i16::MIN → 0`, `0 → 0x8000`, `i16::MAX → 0xFFFF`.
#[inline]
pub fn bias_order(order: SortOrder) -> u16 {
    (order.value() as i32 + ORDER_BIAS) as u16
}

/// Map a depth to bits whose unsigned order is the float's order. NaN
/// maps like `0`, and `-0` like `+0`, so equal depths tie.
#[inline]
fn depth_bits(depth: f32) -> u32 {
    let depth = if depth.is_nan() { 0.0 } else { depth + 0.0 };
    let bits = depth.to_bits();
    if bits & SIGN_BIT != 0 { !bits } else { bits | SIGN_BIT }
}

/// Encode a sort key.
///
/// `atlas_index` is silently clamped to 24 bits — overflow should be
/// impossible in practice (sort keys are built from a per-frame dense map),
/// but clamping avoids surprises if a future bug pushes a larger value.
#[inline]
pub fn encode(layer: SortLayer, translucent: bool, order: SortOrder, depth: f32, atlas_index: u32, tag: u16) -> u128 {
    let layer_bits = (layer.index() as u128 & LAYER_MASK) << LAYER_SHIFT;
    let order_bits = (bias_order(order) as u128 & ORDER_MASK) << ORDER_SHIFT;
    let depth_field = (depth_bits(depth) as u128 & DEPTH_MASK) << DEPTH_SHIFT;
    let translucent_bits = (translucent as u128 & TRANSLUCENCY_MASK) << TRANSLUCENCY_SHIFT;
    let atlas_bits = (atlas_index.min(MAX_ATLAS_INDEX) as u128 & ATLAS_MASK) << ATLAS_SHIFT;
    let tag_bits = (tag as u128 & TAG_MASK) << TAG_SHIFT;
    layer_bits | order_bits | depth_field | translucent_bits | atlas_bits | tag_bits
}

/// Decode the layer field.
#[inline]
pub fn decode_layer(key: u128) -> SortLayer {
    SortLayer::new(((key >> LAYER_SHIFT) & LAYER_MASK) as u8)
}

/// Decode the translucency bit.
#[inline]
pub fn decode_translucent(key: u128) -> bool {
    ((key >> TRANSLUCENCY_SHIFT) & TRANSLUCENCY_MASK) != 0
}

/// Decode the order field.
#[inline]
pub fn decode_order(key: u128) -> SortOrder {
    let biased = ((key >> ORDER_SHIFT) & ORDER_MASK) as i32;
    SortOrder::new((biased - ORDER_BIAS) as i16)
}

/// Decode the depth field.
#[inline]
pub fn decode_depth(key: u128) -> f32 {
    let bits = ((key >> DEPTH_SHIFT) & DEPTH_MASK) as u32;
    if bits & SIGN_BIT != 0 {
        f32::from_bits(bits & !SIGN_BIT)
    } else {
        f32::from_bits(!bits)
    }
}

/// Decode the atlas index.
#[inline]
pub fn decode_atlas(key: u128) -> u32 {
    ((key >> ATLAS_SHIFT) & ATLAS_MASK) as u32
}

/// Decode the tag.
#[inline]
pub fn decode_tag(key: u128) -> u16 {
    ((key >> TAG_SHIFT) & TAG_MASK) as u16
}

#[cfg(test)]
#[path = "tests/sort_key/mod.rs"]
mod tests;
