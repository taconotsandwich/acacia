use super::*;

#[test]
fn all_matrix_everything_collides() {
    let matrix = CollisionMatrix3D::all();
    for a in 0..32 {
        for b in 0..32 {
            assert!(matrix.can_collide(a, b));
        }
    }
}

#[test]
fn none_matrix_nothing_collides() {
    let matrix = CollisionMatrix3D::none();
    for a in 0..32 {
        for b in 0..32 {
            assert!(!matrix.can_collide(a, b));
        }
    }
}

#[test]
fn enable_is_symmetric() {
    let mut matrix = CollisionMatrix3D::none();
    matrix.enable(0, 5);
    assert!(matrix.can_collide(0, 5));
    assert!(matrix.can_collide(5, 0));
}

#[test]
fn disable_is_symmetric() {
    let mut matrix = CollisionMatrix3D::all();
    matrix.disable(1, 3);
    assert!(!matrix.can_collide(1, 3));
    assert!(!matrix.can_collide(3, 1));
}

#[test]
fn compute_filter_mask() {
    let mut matrix = CollisionMatrix3D::none();
    matrix.enable(0, 1);
    matrix.enable(0, 2);
    matrix.enable(1, 3);

    let filter = matrix.compute_filter_mask(1 << 0);
    assert_eq!(filter & (1 << 1), 1 << 1);
    assert_eq!(filter & (1 << 2), 1 << 2);
    assert_eq!(filter & (1 << 3), 0);
}

#[test]
fn compute_filter_mask_multi_layer() {
    let mut matrix = CollisionMatrix3D::none();
    matrix.enable(0, 5);
    matrix.enable(1, 6);

    let entity_layers = (1 << 0) | (1 << 1);
    let filter = matrix.compute_filter_mask(entity_layers);
    assert!(filter & (1 << 5) != 0);
    assert!(filter & (1 << 6) != 0);
}

#[test]
fn collision_matrix_serde_round_trip() {
    let mut matrix = CollisionMatrix3D::none();
    matrix.enable(0, 1);
    matrix.enable(2, 3);
    let json = serde_json::to_string(&matrix).unwrap();
    let deserialized: CollisionMatrix3D = serde_json::from_str(&json).unwrap();
    assert_eq!(matrix, deserialized);
}

#[test]
fn default_matrix_is_all() {
    let matrix = CollisionMatrix3D::default();
    assert!(matrix.can_collide(0, 31));
}

#[test]
fn set_mask_updates_single_layer() {
    let mut matrix = CollisionMatrix3D::all();
    matrix.set_mask(5, 0b1010);
    assert_eq!(matrix.get_mask(5), 0b1010);
    // Other layers unchanged
    assert_eq!(matrix.get_mask(0), u32::MAX);
    assert_eq!(matrix.get_mask(4), u32::MAX);
}

#[test]
fn get_mask_default_is_all_ones() {
    let matrix = CollisionMatrix3D::all();
    for i in 0..32 {
        assert_eq!(matrix.get_mask(i), u32::MAX);
    }
}

#[test]
fn set_mask_to_zero_disables_all_collisions() {
    let mut matrix = CollisionMatrix3D::all();
    matrix.set_mask(0, 0);
    assert!(!matrix.can_collide(0, 1));
    // But 1->0 still collides (asymmetric set_mask)
    assert!(matrix.can_collide(1, 0));
}
