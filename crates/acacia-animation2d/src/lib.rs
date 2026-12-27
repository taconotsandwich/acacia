//! The 2D animation domain: the authored sprite-animation clip, its loader,
//! the `SpriteAnimator` playback component, 2D skeletal `Animator2D`,
//! `SkeletonRenderer`, `SkeletonShadowCaster`, `SocketAttachment2D`,
//! `TransformAnimationTarget2D`, `SkeletonCollider`, `RagdollMapping2D`, and
//! the plugins that register them.
//!
//! Clip frames are `Handle<acacia_render2d::sprite_asset::Sprite>` values, so
//! this crate sits *above* `acacia-render2d` rather than beside it. The 2D
//! collect step reaches the animator's resolved frame through the
//! `acacia_render2d::effective_sprite` registry, which keeps the dependency
//! one-directional.

#![forbid(unsafe_code)]

#[cfg(feature = "render")]
pub mod animator;
pub mod clip;
pub mod engine;
mod engine_graph;
mod engine_skeletal;
pub mod graph;
#[cfg(feature = "render")]
pub mod inspection;
#[cfg(feature = "render")]
pub mod loader;
pub mod montage;
#[cfg(feature = "render")]
pub mod node_descriptors;
#[cfg(feature = "render")]
pub mod physics_sync;
#[cfg(feature = "render")]
pub mod plugin;
#[cfg(feature = "render")]
pub mod renderer;
pub mod shaders;
#[cfg(feature = "render")]
pub mod skeletal_animator;
pub mod skeleton;
#[cfg(feature = "render")]
pub mod sockets;
pub mod tracks;
#[cfg(feature = "render")]
pub mod transform_target;

#[cfg(feature = "render")]
pub use animator::{
    SpriteAnimator, SpriteAnimatorFinishedEvent, SpritePlayError, SpritePlayOptions, SpriteReplacement,
    sprite_animator_tick_system,
};
pub use clip::{SpriteAnimationClip, StoredSpriteAnimationClip};
pub use graph::{ANIMATION_GRAPH_2D_DOMAIN_KEY, AnimationGraph2D, AnimationGraph2DLoader};
#[cfg(feature = "render")]
pub use loader::SpriteAnimationClipLoader;
pub use montage::{Montage2D, Montage2DLoader};
#[cfg(feature = "render")]
pub use node_descriptors::{
    register_animation_2d_node_descriptors, register_animator_2d_descriptor, register_ragdoll_mapping_2d_descriptor,
    register_skeleton_collider_descriptor, register_skeleton_renderer_descriptor,
    register_skeleton_shadow_caster_descriptor, register_socket_attachment_2d_descriptor,
    register_sprite_animator_descriptor, register_transform_animation_target_2d_descriptor,
};
#[cfg(feature = "render")]
pub use physics_sync::{
    RagdollBoneEntry2D, RagdollControl2D, RagdollError2D, RagdollMapping2D, RagdollMode2D,
    SKELETON_COLLIDER_SYNC_2D_SET, SkeletonCollider,
};
#[cfg(feature = "render")]
pub use plugin::{
    AnimationPlugin2D, SPRITE_ANIMATOR_OVERRIDE_ID, register_animation_2d_loaders,
    register_sprite_animator_effective_sprite, sprite_animator_effective_sprite,
};
#[cfg(feature = "render")]
pub use renderer::{
    SKELETON2D_DRAW_CONTRIBUTOR, SKELETON2D_DRAW_CONTRIBUTOR_ID, SkeletonDrawCall2D, SkeletonPipelineKey2D,
    SkeletonPreparedFrame2D, SkeletonRenderPlugin2D, SkeletonRenderResources2D, SkeletonRenderer,
    SkeletonRendererError, SkeletonShadowCaster, SkeletonVertex2D, SlotTintOverride2D,
};
#[cfg(feature = "shader-authoring")]
pub use shaders::{
    SKELETON2D_DISPLAY_SHADER_VARIANTS, SKELETON2D_LIT_SHADER_VARIANTS, SKELETON2D_SHADER_SRC,
    SKELETON2D_SHADER_VARIANTS,
};
pub use shaders::{SKELETON2D_LIT_SHADER_NAME, SKELETON2D_SHADER_NAME};
#[cfg(feature = "render")]
pub use skeletal_animator::{
    ANIM_EVALUATE_2D_SET, Animator2D, Animator2DError, AnimatorSnapshot2D, CHECKPOINT_DOMAIN_2D,
    animator_2d_evaluate_system,
};
#[cfg(feature = "render")]
pub use sockets::{
    SOCKET_ATTACHMENT_SOURCES_2D_SET, SOCKET_ATTACHMENTS_2D_SET, SOCKET_CHILD_TRANSFORMS_2D_SET, SocketAttachment2D,
    SocketAttachmentCache2D,
};
#[cfg(feature = "render")]
pub use transform_target::{
    TRANSFORM_ANIMATION_TARGET_SOURCES_2D_SET, TRANSFORM_ANIMATION_TARGETS_2D_SET, TransformAnimationTarget2D,
    TransformAnimationTargetCache2D,
};

pub mod script;

#[cfg(all(test, feature = "render"))]
#[path = "tests/sockets_physics/mod.rs"]
mod sockets_physics_tests;
