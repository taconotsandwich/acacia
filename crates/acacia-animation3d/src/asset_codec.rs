//! The single on-disk encoding for every baked animation asset.
//!
//! `.acaciadata` is the envelope and extension for skeletons, clips, skins,
//! morph targets, montage and graph descriptors, and motion-matching databases.
//! Producers (`acacia-import`, `acacia-model-import`) and the asset loaders in
//! this crate both go through here so stable declared type names and the typed
//! payload envelope are shared by every producer and consumer.

use acacia_binary::{typed_payload, BinaryError};
use serde::de::DeserializeOwned;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

/// Associates a baked animation payload with its stable on-disk type name.
pub trait BakedAnimationAsset {
    const TYPE_NAME: &'static str;
}

#[cfg(feature = "runtime")]
mod runtime_assets {
    use super::BakedAnimationAsset;

    impl BakedAnimationAsset for crate::skeleton::Skeleton {
        const TYPE_NAME: &'static str = "Skeleton";
    }

    impl BakedAnimationAsset for crate::clip::AnimationClip3D {
        const TYPE_NAME: &'static str = "AnimationClip3D";
    }

    impl BakedAnimationAsset for crate::skinning::Skin {
        const TYPE_NAME: &'static str = "Skin";
    }

    impl BakedAnimationAsset for crate::morph::MorphTargetData {
        const TYPE_NAME: &'static str = "MorphTargetData";
    }

    impl BakedAnimationAsset for crate::pose::BoneMask {
        const TYPE_NAME: &'static str = "BoneMask";
    }

    impl BakedAnimationAsset for crate::montage::Montage {
        const TYPE_NAME: &'static str = "Montage";
    }

    impl BakedAnimationAsset for crate::graph::node::MirrorMapping {
        const TYPE_NAME: &'static str = "MirrorMapping";
    }

    impl BakedAnimationAsset for crate::motion_matching::database::MotionDatabase {
        const TYPE_NAME: &'static str = "MotionDatabase";
    }
}

/// Encode a baked animation asset.
#[cfg(any(feature = "authoring", test))]
pub fn encode<T: BakedAnimationAsset + Serialize>(value: &T) -> Result<Vec<u8>, BinaryError> {
    Ok(typed_payload::encode(T::TYPE_NAME, value))
}

/// Decode a baked animation asset.
pub fn decode<T: BakedAnimationAsset + DeserializeOwned>(bytes: &[u8]) -> Result<T, BinaryError> {
    typed_payload::decode(T::TYPE_NAME, bytes)
}
