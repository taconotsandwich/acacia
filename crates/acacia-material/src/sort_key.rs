/// 64-bit sort key for draw command ordering.
///
/// Bitfield layout (MSB to LSB):
/// ```text
/// | sort_layer(8) | sort_order(16) | pass_value(16) | entity_index(24) |
/// |  bits 56-63   |  bits 40-55    |  bits 24-39    |   bits 0-23      |
/// ```
///
/// Natural `u64` ordering produces the desired sort: higher sort_layer values
/// sort after lower ones, then by sort_order, then a pass-specific value, and
/// finally entity_index as a stable tiebreaker. Opaque paths use the pass value
/// as an atlas/batching id; transparent paths use it as a quantized camera
/// distance and draw in reverse order for back-to-front composition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct SortKey(pub u64);

const ENTITY_INDEX_BITS: u32 = 24;
const PASS_VALUE_BITS: u32 = 16;
const SORT_ORDER_BITS: u32 = 16;

const ENTITY_INDEX_MASK: u64 = (1 << ENTITY_INDEX_BITS) - 1;
const PASS_VALUE_MASK: u64 = (1 << PASS_VALUE_BITS) - 1;
const SORT_ORDER_MASK: u64 = (1 << SORT_ORDER_BITS) - 1;

const PASS_VALUE_SHIFT: u32 = ENTITY_INDEX_BITS;
const SORT_ORDER_SHIFT: u32 = PASS_VALUE_SHIFT + PASS_VALUE_BITS;
const SORT_LAYER_SHIFT: u32 = SORT_ORDER_SHIFT + SORT_ORDER_BITS;

impl SortKey {
    /// Encode fields into a 64-bit sort key.
    ///
    /// `entity_index` is masked to 24 bits (max 16,777,215).
    pub fn encode(sort_layer: u8, sort_order: u16, pass_value: u16, entity_index: u32) -> Self {
        let key = ((sort_layer as u64) << SORT_LAYER_SHIFT)
            | ((sort_order as u64) << SORT_ORDER_SHIFT)
            | ((pass_value as u64) << PASS_VALUE_SHIFT)
            | ((entity_index as u64) & ENTITY_INDEX_MASK);
        Self(key)
    }

    /// Encode a transparent sort key with quantized camera distance.
    ///
    /// The returned key sorts near-to-far with normal ordering. Transparent
    /// passes iterate the sorted list in reverse so farther draws are submitted
    /// first.
    pub fn encode_transparent(
        sort_layer: u8,
        sort_order: u16,
        camera_distance: f32,
        entity_index: u32,
    ) -> Self {
        let distance = if camera_distance.is_finite() {
            camera_distance.max(0.0)
        } else {
            0.0
        };
        let quantized = distance.min(u16::MAX as f32).round() as u16;
        Self::encode(sort_layer, sort_order, quantized, entity_index)
    }

    /// Decode the sort key back into its constituent fields.
    pub fn decode(self) -> (u8, u16, u16, u32) {
        let sort_layer = (self.0 >> SORT_LAYER_SHIFT) as u8;
        let sort_order = ((self.0 >> SORT_ORDER_SHIFT) & SORT_ORDER_MASK) as u16;
        let atlas_id = ((self.0 >> PASS_VALUE_SHIFT) & PASS_VALUE_MASK) as u16;
        let entity_index = (self.0 & ENTITY_INDEX_MASK) as u32;
        (sort_layer, sort_order, atlas_id, entity_index)
    }

    /// The sort layer (bits 56-63).
    pub fn sort_layer(self) -> u8 {
        (self.0 >> SORT_LAYER_SHIFT) as u8
    }

    /// The sort order within the layer (bits 40-55).
    pub fn sort_order(self) -> u16 {
        ((self.0 >> SORT_ORDER_SHIFT) & SORT_ORDER_MASK) as u16
    }

    /// The texture atlas id for batching (bits 24-39).
    pub fn atlas_id(self) -> u16 {
        ((self.0 >> PASS_VALUE_SHIFT) & PASS_VALUE_MASK) as u16
    }

    /// The entity index (bits 0-23, max 16,777,215).
    pub fn entity_index(self) -> u32 {
        (self.0 & ENTITY_INDEX_MASK) as u32
    }
}

#[cfg(test)]
#[path = "tests/sort_key/mod.rs"]
mod tests;
