use acacia_binary::{Value, typed_payload};
use acacia_core::{Asset, AssetId};
use acacia_loader::{AssetLoader, LoadContext};
use acacia_node::DescriptorField;

use crate::LoopMode;
use crate::bone::{BoneIndex, BoneMask, BoneMaskLoader};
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

#[test]
fn bone_mask_loader_round_trips_valid_payload_and_rejects_corrupt_bytes() {
    let mask = bone_mask_from_weights(vec![1.0, 0.25, 0.0]);
    let bytes = typed_payload::encode(BoneMask::TYPE_NAME, &mask).expect("encode BoneMask");
    let loader = BoneMaskLoader;
    assert_eq!(loader.extensions(), &["acaciadata"]);

    let mut ctx = LoadContext::new(AssetId::new());
    let loaded = loader.load(&bytes, &mut ctx).expect("decode BoneMask");
    assert_eq!(loaded, mask);
    assert!(ctx.dependencies.is_empty());

    assert!(loader.load(b"corrupt", &mut ctx).is_err());
}

#[test]
fn loop_mode_descriptor_field_round_trips_all_variants_and_rejects_unknown() {
    assert_eq!(LoopMode::descriptor_default(), LoopMode::Once);
    for mode in [LoopMode::Once, LoopMode::Loop, LoopMode::PingPong] {
        let encoded = mode.encode_field();
        let decoded = LoopMode::decode_field("Animator2D", "LoopMode", &encoded).expect("decode LoopMode");
        assert_eq!(decoded, mode);
    }
    assert!(LoopMode::decode_field("Animator2D", "LoopMode", &Value::String("Bounce".into())).is_err());
}
