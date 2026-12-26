//! 2D skeletal physics integration: [`SkeletonCollider`] polygon collider sync
//! and [`RagdollMapping2D`] kinematic/dynamic ragdoll coupling.
//!
//! Both components and their `.node` descriptors are registered unconditionally
//! under `render` so headless builds and `acacia-editor-manifest` harvest them
//! without requiring `acacia-physics2d`. The physics synchronization and
//! ragdoll handoff systems compile when the `physics-2d` feature is enabled.

pub mod collider;
pub mod ragdoll;
#[cfg(feature = "physics-2d")]
pub mod ragdoll_systems;

pub use collider::{SKELETON_COLLIDER_SYNC_2D_SET, SkeletonCollider};
#[cfg(feature = "physics-2d")]
pub use collider::{SkeletonColliderSyncCache, skeleton_collider_sync_system};

pub use ragdoll::{RagdollBoneEntry2D, RagdollControl2D, RagdollError2D, RagdollMapping2D, RagdollMode2D};
#[cfg(feature = "physics-2d")]
pub use ragdoll_systems::{
    ANIM_PHYSICS_BLEND_2D_SET, ANIM_PHYSICS_DRIVE_2D_SET, ANIM_RAGDOLL_PREPARE_2D_SET, AnimationPhysicsCache2D,
    animation_blend_physics_2d, animation_drive_physics_2d, animation_prepare_ragdolls_2d,
};
