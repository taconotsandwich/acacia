//! 3D checkpoint domain key registered by [`crate::AnimationRuntimePlugin`].

/// Domain identifier for 3D skeletal animation checkpoints in
/// [`acacia_animation_core::CheckpointDomains`].
pub const CHECKPOINT_DOMAIN_3D: u64 = u64::from_be_bytes(*b"ANIM3DCK");
