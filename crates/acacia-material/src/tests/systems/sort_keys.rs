use acacia_app::{SortLayer, SortOrder};

use super::*;

/// The material key `renderer` sorts its draws by, at entity index 0.
fn key(layer: u8, order: i16) -> SortKey {
    let renderer = MeshRenderer::default()
        .with_sort_layer(SortLayer::new(layer))
        .with_sort_order(SortOrder::new(order));
    let meta = DrawMeta::from(&renderer);
    encode_sort_key(meta.sort_layer, meta.sort_order, 0)
}

#[test]
fn a_mesh_renderer_layer_sorts_before_its_order() {
    assert!(key(0, i16::MAX) < key(1, i16::MIN));
    assert!(key(1, i16::MAX) < key(2, 0));
}

#[test]
fn a_mesh_renderer_order_sorts_within_its_layer() {
    assert!(key(1, i16::MIN) < key(1, -1));
    assert!(key(1, -1) < key(1, 0));
    assert!(key(1, 0) < key(1, 1));
    assert!(key(1, 1) < key(1, i16::MAX));
}

#[test]
fn a_mesh_renderer_layer_and_order_fill_the_key_bits() {
    let packed = key(0xA5, -2);
    assert_eq!(packed.sort_layer(), 0xA5);
    assert_eq!(packed.sort_order(), 0x7FFE);
    assert_eq!(key(0, 0).sort_order(), 0x8000);
}
