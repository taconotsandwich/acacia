use super::*;
use crate::layers::{NamedLayers, RenderLayers};

#[test]
fn default_layer_is_bit_0() {
    let layers = RenderLayers::default();
    assert_eq!(layers.0, 1);
    assert!(layers.contains(0));
}

#[test]
fn layer_names_default_layer() {
    let names = NamedLayers::default();
    assert_eq!(names.get(0), Some("Default"));
    assert_eq!(names.index_of("Default"), Some(0));
    assert_eq!(names.index_of("Missing"), None);
}

#[test]
fn layer_names_can_set_and_clear_names() {
    let mut names = NamedLayers::default();
    names.set(3, "Gameplay");
    assert_eq!(names.get(3), Some("Gameplay"));
    assert_eq!(names.index_of("Gameplay"), Some(3));
    names.set(3, "");
    assert_eq!(names.get(3), None);
    assert_eq!(names.index_of("Gameplay"), None);
}

#[test]
fn add_and_contains() {
    let mut layers = RenderLayers(0);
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
    let mut layers = RenderLayers::default();
    layers.add(3);
    assert!(layers.contains(3));
    layers.remove(3);
    assert!(!layers.contains(3));
    assert!(layers.contains(0));
}

#[test]
fn intersects_with_mask() {
    let layers = RenderLayers(0b0000_1010);
    assert!(layers.intersects(0b0000_0010));
    assert!(layers.intersects(0b0000_1000));
    assert!(layers.intersects(0b1111_1111));
    assert!(!layers.intersects(0b0000_0001));
    assert!(!layers.intersects(0b1111_0000));
}

#[test]
#[should_panic(expected = "layer must be 0..=31")]
fn contains_out_of_range_panics() {
    let layers = RenderLayers::default();
    layers.contains(32);
}

#[test]
#[should_panic(expected = "layer must be 0..=31")]
fn add_out_of_range_panics() {
    let mut layers = RenderLayers::default();
    layers.add(32);
}

#[test]
#[should_panic(expected = "layer must be 0..=31")]
fn remove_out_of_range_panics() {
    let mut layers = RenderLayers::default();
    layers.remove(32);
}
