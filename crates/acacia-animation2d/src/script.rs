//! Script-facing API re-exports for `acacia::animation2d`
//! (`Acacia.Engine.Animation2D`).

pub use crate::clip::SpriteAnimationClip;
pub use crate::graph::AnimationGraph2D;
pub use crate::montage::Montage2D;
pub use crate::skeleton::{
    BonePose2D, IKConstraintIndex, PathConstraintIndex, PhysicsConstraintIndex, RuntimeSkin2D, RuntimeSkin2DError,
    Skeleton2D, Skin2D, SlotIndex, TransformConstraintIndex,
};
pub use crate::tracks::{AnimationClip2D, TrackMixBlend, TrackPlayOptions};

#[cfg(feature = "render")]
pub use crate::animator::{
    SpriteAnimator, SpriteAnimatorFinishedEvent, SpritePlayError, SpritePlayOptions, SpriteReplacement,
};
#[cfg(feature = "render")]
pub use crate::physics_sync::{RagdollBoneEntry2D, RagdollMapping2D, RagdollMode2D, SkeletonCollider};
#[cfg(feature = "render")]
pub use crate::renderer::{SkeletonRenderer, SkeletonRendererError, SkeletonShadowCaster, SlotTintOverride2D};
#[cfg(feature = "render")]
pub use crate::skeletal_animator::{Animator2D, Animator2DError};
#[cfg(feature = "render")]
pub use crate::sockets::SocketAttachment2D;
#[cfg(feature = "render")]
pub use crate::transform_target::TransformAnimationTarget2D;
