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
mod tests {
    use super::*;

    #[test]
    fn round_trip_zeros() {
        let key = SortKey::encode(0, 0, 0, 0);
        assert_eq!(key.0, 0);
        assert_eq!(key.decode(), (0, 0, 0, 0));
    }

    #[test]
    fn round_trip_max_values() {
        let key = SortKey::encode(u8::MAX, u16::MAX, u16::MAX, (1 << 24) - 1);
        let (layer, order, atlas, entity) = key.decode();
        assert_eq!(layer, u8::MAX);
        assert_eq!(order, u16::MAX);
        assert_eq!(atlas, u16::MAX);
        assert_eq!(entity, (1 << 24) - 1);
    }

    #[test]
    fn round_trip_individual_fields() {
        // Only sort_layer set
        let key = SortKey::encode(42, 0, 0, 0);
        assert_eq!(key.sort_layer(), 42);
        assert_eq!(key.sort_order(), 0);
        assert_eq!(key.atlas_id(), 0);
        assert_eq!(key.entity_index(), 0);

        // Only sort_order set
        let key = SortKey::encode(0, 1000, 0, 0);
        assert_eq!(key.sort_layer(), 0);
        assert_eq!(key.sort_order(), 1000);
        assert_eq!(key.atlas_id(), 0);
        assert_eq!(key.entity_index(), 0);

        // Only atlas_id set
        let key = SortKey::encode(0, 0, 500, 0);
        assert_eq!(key.sort_layer(), 0);
        assert_eq!(key.sort_order(), 0);
        assert_eq!(key.atlas_id(), 500);
        assert_eq!(key.entity_index(), 0);

        // Only entity_index set
        let key = SortKey::encode(0, 0, 0, 123456);
        assert_eq!(key.sort_layer(), 0);
        assert_eq!(key.sort_order(), 0);
        assert_eq!(key.atlas_id(), 0);
        assert_eq!(key.entity_index(), 123456);
    }

    #[test]
    fn round_trip_mixed_values() {
        let key = SortKey::encode(5, 300, 42, 999_999);
        let (layer, order, atlas, entity) = key.decode();
        assert_eq!(layer, 5);
        assert_eq!(order, 300);
        assert_eq!(atlas, 42);
        assert_eq!(entity, 999_999);
    }

    #[test]
    fn entity_index_masked_to_24_bits() {
        // Values above 24 bits should be truncated
        let overflow = (1u32 << 24) + 7; // 16,777,223
        let key = SortKey::encode(0, 0, 0, overflow);
        assert_eq!(key.entity_index(), 7);
    }

    #[test]
    fn ordering_by_sort_layer() {
        let a = SortKey::encode(0, 0, 0, 0);
        let b = SortKey::encode(1, 0, 0, 0);
        let c = SortKey::encode(255, 0, 0, 0);
        assert!(a < b);
        assert!(b < c);
    }

    #[test]
    fn ordering_by_sort_order_within_same_layer() {
        let a = SortKey::encode(5, 0, 0, 0);
        let b = SortKey::encode(5, 100, 0, 0);
        let c = SortKey::encode(5, 65535, 0, 0);
        assert!(a < b);
        assert!(b < c);
    }

    #[test]
    fn ordering_by_atlas_id_within_same_layer_and_order() {
        let a = SortKey::encode(5, 100, 0, 0);
        let b = SortKey::encode(5, 100, 1, 0);
        let c = SortKey::encode(5, 100, 65535, 0);
        assert!(a < b);
        assert!(b < c);
    }

    #[test]
    fn ordering_by_entity_index_as_tiebreaker() {
        let a = SortKey::encode(5, 100, 42, 0);
        let b = SortKey::encode(5, 100, 42, 1);
        let c = SortKey::encode(5, 100, 42, (1 << 24) - 1);
        assert!(a < b);
        assert!(b < c);
    }

    #[test]
    fn sort_layer_dominates_all_other_fields() {
        // Lower layer with max other fields should sort before higher layer with zero fields
        let lower = SortKey::encode(0, u16::MAX, u16::MAX, (1 << 24) - 1);
        let higher = SortKey::encode(1, 0, 0, 0);
        assert!(lower < higher);
    }

    #[test]
    fn sort_order_dominates_atlas_and_entity() {
        let lower = SortKey::encode(5, 0, u16::MAX, (1 << 24) - 1);
        let higher = SortKey::encode(5, 1, 0, 0);
        assert!(lower < higher);
    }

    #[test]
    fn default_is_zero() {
        assert_eq!(SortKey::default(), SortKey(0));
        assert_eq!(SortKey::default().decode(), (0, 0, 0, 0));
    }

    #[test]
    fn accessors_match_decode() {
        let key = SortKey::encode(10, 2000, 300, 40_000);
        let (layer, order, atlas, entity) = key.decode();
        assert_eq!(key.sort_layer(), layer);
        assert_eq!(key.sort_order(), order);
        assert_eq!(key.atlas_id(), atlas);
        assert_eq!(key.entity_index(), entity);
    }
}
