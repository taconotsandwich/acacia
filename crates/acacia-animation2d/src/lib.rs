//! The 2D animation domain: the authored sprite-animation clip, its loader,
//! the `SpriteAnimator` playback component, and the plugin that registers them.
//!
//! Shipped here:
//! - Asset types: [`SpriteAnimationClip`] and its stored form [`StoredSpriteAnimationClip`]
//! - Component: [`SpriteAnimator`] + [`sprite_animator_tick_system`]
//! - [`SpriteAnimationClipLoader`] for baked `.acaciadata` records
//! - [`AnimationPlugin2D`] — data-only registration (no GPU dependency)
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
#[cfg(feature = "render")]
pub mod inspection;
#[cfg(feature = "render")]
pub mod loader;
#[cfg(feature = "render")]
pub mod node_descriptors;
#[cfg(feature = "render")]
pub mod plugin;
#[cfg(feature = "render")]
pub mod renderer;
pub mod shaders;
#[cfg(feature = "render")]
pub mod skeletal_animator;
pub mod skeleton;
pub mod tracks;

#[cfg(feature = "render")]
pub use animator::{
    SpriteAnimator, SpriteAnimatorFinishedEvent, SpritePlayError, SpritePlayOptions, SpriteReplacement,
    sprite_animator_tick_system,
};
pub use clip::{SpriteAnimationClip, StoredSpriteAnimationClip};
#[cfg(feature = "render")]
pub use loader::SpriteAnimationClipLoader;
#[cfg(feature = "render")]
pub use node_descriptors::{
    register_animator_2d_descriptor, register_skeleton_renderer_descriptor, register_skeleton_shadow_caster_descriptor,
    register_sprite_animator_descriptor,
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
    ANIM_EVALUATE_2D_SET, Animator2D, AnimatorSnapshot2D, CHECKPOINT_DOMAIN_2D, animator_2d_evaluate_system,
};

pub mod script;
