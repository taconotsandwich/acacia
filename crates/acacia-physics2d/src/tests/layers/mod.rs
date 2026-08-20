use super::*;

#[test]
fn layers_default_is_layer_zero() {
    assert_eq!(Layers2D::default().bits, 1);
}

#[test]
fn layers_single_constructor() {
    let l = Layers2D::single(3);
    assert!(l.contains(3));
    assert!(!l.contains(2));
    assert!(!l.contains(0));
}

#[test]
fn matrix_default_allows_all() {
    let m = CollisionMatrix2D::default();
    assert!(m.can_collide(0, 0));
    assert!(m.can_collide(5, 31));
    assert!(m.can_collide(0, 31));
}

#[test]
fn matrix_disable_blocks_pair() {
    let mut m = CollisionMatrix2D::default();
    m.disable(1, 2);
    assert!(!m.can_collide(1, 2));
    assert!(!m.can_collide(2, 1));
    assert!(m.can_collide(1, 1)); // not affected
    assert!(m.can_collide(2, 2));
}

#[test]
fn matrix_enable_after_disable() {
    let mut m = CollisionMatrix2D::none();
    m.enable(1, 2);
    assert!(m.can_collide(1, 2));
    assert!(m.can_collide(2, 1));
    assert!(!m.can_collide(1, 3));
}

#[test]
fn matrix_compute_filter_mask() {
    let mut m = CollisionMatrix2D::none();
    m.enable(1, 2); // masks[1] |= 4, masks[2] |= 2
                    // entity on layer 1: filter mask = masks[1] = 0b100 (layer 2)
    assert_eq!(m.compute_filter_mask(0b010), 0b100);
    // entity on layer 2: filter mask = masks[2] = 0b010 (layer 1)
    assert_eq!(m.compute_filter_mask(0b100), 0b010);
    // entity on layers 1+2: filter mask = masks[1] | masks[2]
    assert_eq!(m.compute_filter_mask(0b110), 0b110);
}

#[test]
fn layers_serde_round_trip() {
    let l = Layers2D::from_bits(42);
    let s = serde_json::to_string(&l).unwrap();
    let back: Layers2D = serde_json::from_str(&s).unwrap();
    assert_eq!(back, l);
}
