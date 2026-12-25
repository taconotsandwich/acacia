use crate::bone::{BoneIndex, BoneMask};
use crate::engine::{bone_mask_from_weights, bone_mask_new_empty, bone_mask_weights_mut};

#[test]
fn test_bone_mask_defaults() {
    let full = BoneMask::new(4);
    assert_eq!(full.weights().len(), 4);
    assert!(full.weights().iter().all(|&w| w == 1.0));

    let empty = BoneMask::new_empty(4);
    assert_eq!(empty.weights().len(), 4);
    assert!(empty.weights().iter().all(|&w| w == 0.0));
}

#[test]
fn bone_mask_initializes_uniform_and_custom_weights() {
    let full = BoneMask::new(3);
    assert_eq!(full.weights(), &[1.0, 1.0, 1.0]);

    let mut empty = bone_mask_new_empty(2);
    assert_eq!(empty.weights(), &[0.0, 0.0]);
    bone_mask_weights_mut(&mut empty)[1] = 0.5;

    let custom = bone_mask_from_weights(vec![0.0, 0.5]);
    assert_eq!(empty, custom);
    assert_eq!(BoneIndex { value: 1 }.value, 1);
}
