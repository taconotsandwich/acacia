use super::*;

#[test]
fn default_layer_is_bit_0() {
    let layers = Layers::default();
    assert_eq!(layers.0, 1);
    assert!(layers.contains(0));
}

#[test]
fn layer_names_default_layer() {
    let names = LayerNames::default();
    assert_eq!(names.get(0), Some("Default"));
    assert_eq!(names.index_of("Default"), Some(0));
    assert_eq!(names.index_of("Missing"), None);
}

#[test]
fn layer_names_can_set_and_clear_names() {
    let mut names = LayerNames::default();
    names.set(3, "Gameplay");
    assert_eq!(names.get(3), Some("Gameplay"));
    assert_eq!(names.index_of("Gameplay"), Some(3));
    names.set(3, "");
    assert_eq!(names.get(3), None);
    assert_eq!(names.index_of("Gameplay"), None);
}

#[test]
fn layer_names_parse_csv() {
    let names = LayerNames::from_csv("Default,Gameplay,,UI");
    assert_eq!(names.get(0), Some("Default"));
    assert_eq!(names.get(1), Some("Gameplay"));
    assert_eq!(names.get(2), None);
    assert_eq!(names.get(3), Some("UI"));
}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
#[test]
fn collision_matrix_storage_matches_selected_dimensions() {
    let matrices = CollisionMatrices::default();
    let selected_matrix_count =
        usize::from(cfg!(feature = "dimension-2d")) + usize::from(cfg!(feature = "dimension-3d"));
    assert_eq!(
        core::mem::size_of::<CollisionMatrices>(),
        selected_matrix_count * core::mem::size_of::<[u32; 32]>()
    );
    #[cfg(feature = "dimension-2d")]
    assert_eq!(matrices.matrix_2d, [u32::MAX; 32]);
    #[cfg(feature = "dimension-3d")]
    assert_eq!(matrices.matrix_3d, [u32::MAX; 32]);
}

#[test]
fn add_and_contains() {
    let mut layers = Layers(0);
    layers.add(0);
    layers.add(5);
    layers.add(31);
    assert!(layers.contains(0));
    assert!(layers.contains(5));
    assert!(layers.contains(31));
    assert!(!layers.contains(1));
    assert!(!layers.contains(30));
}

#[test]
fn remove_clears_bit() {
    let mut layers = Layers::default();
    layers.add(3);
    assert!(layers.contains(3));
    layers.remove(3);
    assert!(!layers.contains(3));
    assert!(layers.contains(0));
}

#[test]
fn intersects_with_mask() {
    let layers = Layers(0b0000_1010);
    assert!(layers.intersects(0b0000_0010));
    assert!(layers.intersects(0b0000_1000));
    assert!(layers.intersects(0b1111_1111));
    assert!(!layers.intersects(0b0000_0001));
    assert!(!layers.intersects(0b1111_0000));
}

#[test]
#[should_panic(expected = "layer must be 0..=31")]
fn contains_out_of_range_panics() {
    let layers = Layers::default();
    layers.contains(32);
}

#[test]
#[should_panic(expected = "layer must be 0..=31")]
fn add_out_of_range_panics() {
    let mut layers = Layers::default();
    layers.add(32);
}

#[test]
#[should_panic(expected = "layer must be 0..=31")]
fn remove_out_of_range_panics() {
    let mut layers = Layers::default();
    layers.remove(32);
}
