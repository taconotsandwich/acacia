//! Hierarchy-relative 2D transform animation target (`TransformAnimationTarget2D`).
//!
//! Mirrors `TransformAnimationTarget3D` in `acacia-animation3d`: binds an
//! ordinary 2D child node's [`Transform2D`] to one bone of the nearest ancestor
//! [`Animator2D`]'s evaluated [`crate::skeleton::SkeletonPose2D`].

use acacia_core::engine::ToGlam;
use std::collections::{HashMap, HashSet};

use acacia_core::{Entity, Resource};
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, Component, IncludeInactive, Parent, Transform2D, With};

use crate::skeletal_animator::Animator2D;
use crate::skeleton::BonePose2D;

/// Schedule set name for collecting ancestor 2D controller poses for transform targets.
pub const TRANSFORM_ANIMATION_TARGET_SOURCES_2D_SET: &str = "TransformAnimationTargetSources2D";

/// Schedule set name for applying 2D transform animation targets to child [`Transform2D`]s.
pub const TRANSFORM_ANIMATION_TARGETS_2D_SET: &str = "TransformAnimationTargets2D";

const MAX_ANCESTOR_WALK: usize = 64;

/// Binds an ordinary 2D node [`Transform2D`] to one bone in the nearest ancestor
/// [`Animator2D`]'s evaluated [`crate::skeleton::SkeletonPose2D`].
///
/// Controller lookup is hierarchy-relative instead of storing a runtime entity
/// id, so instantiating the same prefab more than once binds every target to
/// the controller in its own instance.
#[derive(Debug, Clone, Copy, PartialEq, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.animation.TransformAnimationTarget2D",
    icon = acacia_node::EditorIcons::ARROWS_POINTING_OUT,
    display = "Transform Animation Target 2D",
    category = Animation,
    classification = hidden_serializable,
    dimension = Requires2D
)]
#[component(enableable)]
pub struct TransformAnimationTarget2D {
    #[node_component(rename = "BoneIndex")]
    bone_index: u16,
    #[node_component(
        rename = "ImportScale",
        group = crate::node_descriptors::ImportScaleKey
    )]
    import_scale: f32,
}

impl Default for TransformAnimationTarget2D {
    fn default() -> Self {
        Self {
            bone_index: 0,
            import_scale: 1.0,
        }
    }
}

impl TransformAnimationTarget2D {
    #[cfg(test)]
    pub(crate) const fn new(bone_index: u16, import_scale: f32) -> Self {
        Self {
            bone_index,
            import_scale,
        }
    }

    pub const fn bone_index(&self) -> u16 {
        self.bone_index
    }

    pub fn set_bone_index(&mut self, bone_index: u16) {
        self.bone_index = bone_index;
    }

    #[must_use]
    pub const fn with_bone_index(mut self, bone_index: u16) -> Self {
        self.bone_index = bone_index;
        self
    }

    pub const fn import_scale(&self) -> f32 {
        self.import_scale
    }

    pub fn set_import_scale(&mut self, import_scale: f32) {
        if import_scale.is_finite() {
            self.import_scale = import_scale;
        }
    }

    #[must_use]
    pub fn with_import_scale(mut self, import_scale: f32) -> Self {
        self.set_import_scale(import_scale);
        self
    }
}

/// Reusable snapshot cache for hierarchy-relative [`TransformAnimationTarget2D`] lookup.
#[derive(Default)]
pub struct TransformAnimationTargetCache2D {
    parents: HashMap<Entity, Entity>,
    controller_boundaries: HashSet<Entity>,
    controller_poses: HashMap<Entity, Vec<BonePose2D>>,
    has_targets: bool,
}

impl Resource for TransformAnimationTargetCache2D {}

/// Snapshots ancestor relationships and active [`Animator2D`] local bone poses
/// when at least one active [`TransformAnimationTarget2D`] exists.
pub fn collect_transform_animation_target_2d_sources(
    targets: Query<'_, Entity, Active, With<TransformAnimationTarget2D>>,
    parents: Query<'_, (Entity, &'static Parent), Active>,
    animators: Query<'_, (Entity, &'static Animator2D), Active>,
    boundaries: Query<'_, Entity, IncludeInactive, With<Animator2D>>,
    mut cache: ResMut<'_, TransformAnimationTargetCache2D>,
) {
    if targets.iter().next().is_none() {
        if cache.has_targets {
            let c = &mut *cache;
            c.has_targets = false;
            c.parents.clear();
            c.controller_boundaries.clear();
            c.controller_poses.clear();
        }
        return;
    }

    let c = &mut *cache;
    c.has_targets = true;
    c.parents.clear();
    c.controller_boundaries.clear();
    c.controller_poses.clear();

    for (entity, parent) in parents.iter() {
        c.parents.insert(entity, parent.0);
    }
    for (_, entity) in boundaries.iter() {
        c.controller_boundaries.insert(entity);
    }
    for (entity, animator) in animators.iter() {
        let local_poses = animator.pose().local_poses();
        if local_poses.is_empty() {
            continue;
        }
        c.controller_poses.insert(entity, local_poses.to_vec());
    }
}

/// Writes the nearest ancestor [`Animator2D`]'s bone local pose onto each
/// active [`TransformAnimationTarget2D`]'s [`Transform2D`], leaving unchanged
/// transforms unmarked.
pub fn apply_transform_animation_targets_2d(
    mut targets: Query<'_, (Entity, &'static TransformAnimationTarget2D, &'static mut Transform2D), Active>,
    cache: Res<'_, TransformAnimationTargetCache2D>,
) {
    if !cache.has_targets {
        return;
    }

    for (entity, target, mut local) in targets.iter_mut() {
        if !target.import_scale.is_finite() {
            continue;
        }
        let Some(poses) = nearest_controller_poses(entity, &cache) else {
            continue;
        };
        let Some(&bone_pose) = poses.get(usize::from(target.bone_index)) else {
            continue;
        };
        let position = bone_pose.trs.position * target.import_scale;
        let rotation = bone_pose.trs.rotation;
        let scale = bone_pose.trs.scale * target.import_scale;
        if !position.is_finite() || !rotation.is_finite() || !scale.is_finite() {
            continue;
        }
        if local.local_position().to_glam() != position.to_glam()
            || local.local_rotation() != rotation
            || local.local_scale().to_glam() != scale.to_glam()
        {
            local.set_local_position(position);
            local.set_local_rotation(rotation);
            local.set_local_scale(scale);
        }
    }
}

fn nearest_controller_poses(entity: Entity, cache: &TransformAnimationTargetCache2D) -> Option<&[BonePose2D]> {
    let mut current = cache.parents.get(&entity).copied();
    for _ in 0..MAX_ANCESTOR_WALK {
        let ancestor = current?;
        if let Some(poses) = cache.controller_poses.get(&ancestor) {
            return Some(poses.as_slice());
        }
        if cache.controller_boundaries.contains(&ancestor) {
            return None;
        }
        current = cache.parents.get(&ancestor).copied();
    }
    None
}
