use acacia_core::engine::ToGlam;
use std::collections::HashSet;

use acacia_core::{AssetId, Entity};
use acacia_ecs::World;
use acacia_ecs::transform3d::{Transform3D, WorldTransform3D};
use serde::{Deserialize, Serialize};

use crate::components::{AnimationStateError, Animator3D, AnimatorState, PoseOutput, SkeletonRef};
use crate::morph::MorphWeights;
use crate::motion_matching::async_query::MotionMatchAsyncQueries;
use crate::ragdoll::{RagdollControl, RagdollMapping3D};
use crate::root_motion::RootMotionDelta;
use crate::skeleton::{BoneTransform, Skeleton3D};
use crate::skinning::{SkinningData, compute_skinning_matrices_into};

use super::evaluation_cache::{AnimationEntityEvaluationScratch, AnimationEvaluationCache};
#[cfg(feature = "physics")]
use super::physics_coupling::{AnimationPhysicsCache, PhysicsPoseScratch};
use super::presentation::AnimationPoseHistory;

#[path = "rollback/assets.rs"]
mod assets;
use assets::SnapshotAssets;

const ANIMATION_SNAPSHOT_VERSION: u16 = 0;

/// Animation-owned state at a completed simulation boundary. Restore the rest
/// of the world (including parents and the physics backend) to the same tick
/// before applying this snapshot. Entity identities and bound assets must match.
/// All reachable clips must already be loaded, and so must their streamed pose
/// segments when the pose feeds simulation (a `RagdollMapping3D` or a
/// motion-matching node). Keep this snapshot alive during replay to retain
/// their residency pins.
///
/// A replayed tick emits its [`AnimationTagEvent`]s again: the snapshot holds
/// no event queues. [`TransformAnimationTarget3D`] children and the
/// frame-clock [`AnimationEvaluationCadence`] are presentation and restart
/// from the restored pose. Managed script state is not part of the snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimationSnapshot {
    version: u16,
    entity: Entity,
    animator: AnimatorState,
    animator_enabled: bool,
    skeleton_id: AssetId,
    skeleton_identity: u128,
    local: Option<Transform3D>,
    global: Option<WorldTransform3D>,
    pose: Vec<BoneTransform>,
    root_motion: Option<RootMotionDelta>,
    morphs: Option<MorphWeights>,
    presentation: AnimationPoseHistory,
    ragdoll: Option<RagdollControl>,
    mapping_identity: Option<u128>,
    /// Where the mapping's bodies were placed against the controller. Not
    /// part of its identity: a snapshot from before the first prepare holds
    /// none and still restores.
    body_placements: Vec<Option<glam::Mat4>>,
    physics_pose: Option<Vec<BoneTransform>>,
    physics_ready: bool,
    assets: SnapshotAssets,
}

impl AnimationSnapshot {
    const TYPE_NAME: &'static str = "acacia.animation.snapshot";

    #[expect(
        clippy::disallowed_methods,
        reason = "a rollback snapshot saves the enable bit it restores"
    )]
    pub fn capture(world: &World, entity: Entity) -> Result<Self, AnimationStateError> {
        let controller = component::<Animator3D>(world, entity)?;
        if !world.component_is_enableable(acacia_core::ComponentTypeId::of::<Animator3D>()) {
            return invalid("Animator3D must be registered as enableable");
        }
        let animator = controller.capture_state()?;
        let reference = component::<SkeletonRef>(world, entity)?;
        let skeleton = reference
            .skeleton
            .get()
            .ok_or(AnimationStateError::Invalid("skeleton is not loaded".into()))?;
        let pose = component::<PoseOutput>(world, entity)?.local_transforms.clone();
        drop(component::<SkinningData>(world, entity)?);
        let presentation = world
            .get_resource::<AnimationEvaluationCache>()
            .and_then(|cache| cache.entries.get(&entity).map(|scratch| scratch.pose_history.clone()))
            .unwrap_or_default();
        #[cfg(feature = "physics")]
        let (physics_pose, physics_ready) = world
            .get_resource::<AnimationPhysicsCache>()
            .map(|cache| {
                (
                    cache.entries.get(&entity).map(|scratch| scratch.animated.clone()),
                    cache.entries.get(&entity).is_some_and(|scratch| scratch.ready),
                )
            })
            .unwrap_or_default();
        #[cfg(not(feature = "physics"))]
        let (physics_pose, physics_ready) = (None, false);
        let graph = controller
            .graph_instance
            .graph
            .get()
            .ok_or(AnimationStateError::GraphNotReady)?;
        let assets = SnapshotAssets::capture(world, entity, &controller, &graph)?;
        let result = Self {
            version: ANIMATION_SNAPSHOT_VERSION,
            entity,
            animator,
            animator_enabled: world.is_component_enabled::<Animator3D>(entity),
            skeleton_id: reference.skeleton.id(),
            skeleton_identity: crate::state_codec::identity(&*skeleton)?,
            local: world.get_component::<Transform3D>(entity).map(|value| *value),
            global: world.get_component::<WorldTransform3D>(entity).map(|value| *value),
            pose,
            root_motion: world.get_component::<RootMotionDelta>(entity).map(|value| *value),
            morphs: world.get_component::<MorphWeights>(entity).map(|value| value.clone()),
            presentation,
            ragdoll: world.get_component::<RagdollControl>(entity).map(|value| value.clone()),
            mapping_identity: world
                .get_component::<RagdollMapping3D>(entity)
                .map(|value| crate::state_codec::identity(&*value))
                .transpose()?,
            body_placements: world
                .get_component::<RagdollMapping3D>(entity)
                .map(|value| value.body_placements().to_vec())
                .unwrap_or_default(),
            physics_pose,
            physics_ready,
            assets,
        };
        result.animator.validate_skeleton(&graph, skeleton.bone_count)?;
        result.validate(&skeleton)?;
        Ok(result)
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, AnimationStateError> {
        acacia_binary::typed_payload::encode(Self::TYPE_NAME, self)
            .map_err(|error| AnimationStateError::Invalid(error.to_string()))
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, AnimationStateError> {
        let snapshot: Self = acacia_binary::typed_payload::decode(Self::TYPE_NAME, bytes)
            .map_err(|error| AnimationStateError::Invalid(error.to_string()))?;
        if snapshot.version != ANIMATION_SNAPSHOT_VERSION {
            return invalid("unsupported animation snapshot version");
        }
        Ok(snapshot)
    }

    /// Validate everything before changing any component or cache. This does not
    /// evaluate the graph, emit events, or consume wall-clock time.
    pub fn restore(&mut self, world: &mut World) -> Result<(), AnimationStateError> {
        let entity = self.entity;
        let mut animator = component::<Animator3D>(world, entity)?.clone();
        animator.restore_state(&self.animator)?;
        let reference = component::<SkeletonRef>(world, entity)?;
        let skeleton = reference
            .skeleton
            .get()
            .ok_or(AnimationStateError::Invalid("skeleton is not loaded".into()))?;
        if reference.skeleton.id() != self.skeleton_id
            || crate::state_codec::identity(&*skeleton)? != self.skeleton_identity
        {
            return invalid("animation snapshot skeleton changed");
        }
        drop(reference);
        drop(component::<PoseOutput>(world, entity)?);
        drop(component::<SkinningData>(world, entity)?);
        let graph = animator
            .graph_instance
            .graph
            .get()
            .ok_or(AnimationStateError::GraphNotReady)?;
        self.animator.validate_skeleton(&graph, skeleton.bone_count)?;
        self.validate(&skeleton)?;
        let assets = SnapshotAssets::capture(world, entity, &animator, &graph)?;
        if !self.assets.matches(&assets) {
            return invalid("animation snapshot dependency revisions changed");
        }
        if world
            .get_component::<RagdollMapping3D>(entity)
            .map(|value| crate::state_codec::identity(&*value))
            .transpose()?
            != self.mapping_identity
            || (!self.body_placements.is_empty()
                && world
                    .get_component::<RagdollMapping3D>(entity)
                    .is_none_or(|value| value.bones().len() != self.body_placements.len()))
            || world.get_component::<RagdollControl>(entity).is_some() != self.ragdoll.is_some()
            || world.get_component::<Transform3D>(entity).is_some() != self.local.is_some()
            || world.get_component::<WorldTransform3D>(entity).is_some() != self.global.is_some()
            || world.get_component::<RootMotionDelta>(entity).is_some() != self.root_motion.is_some()
            || world.get_component::<MorphWeights>(entity).is_some() != self.morphs.is_some()
        {
            return invalid("animation snapshot component bindings changed");
        }
        let mut model = Vec::new();
        let mut matrices = Vec::new();
        compute_skinning_matrices_into(&skeleton, &self.pose, &mut model, &mut matrices);
        if !world.set_component_enabled::<Animator3D>(entity, self.animator_enabled) {
            return invalid("Animator3D must be registered as enableable");
        }
        self.assets = assets;
        world.insert(entity, animator);
        world.insert(
            entity,
            PoseOutput {
                local_transforms: self.pose.clone(),
            },
        );
        world.insert(entity, SkinningData { matrices });
        if let Some(value) = self.local {
            world.insert(entity, value);
        }
        if let Some(value) = self.global {
            world.insert(entity, value);
        }
        if let Some(value) = self.root_motion {
            world.insert(entity, value);
        }
        if let Some(value) = &self.morphs {
            world.insert(entity, value.clone());
        }
        if let Some(value) = &self.ragdoll {
            world.insert(entity, value.clone());
        }
        if let Some(mut mapping) = world.get_component_mut::<RagdollMapping3D>(entity) {
            mapping.restore_body_placements(self.body_placements.clone());
        }
        if let Some(mut cache) = world.get_resource_mut::<AnimationEvaluationCache>() {
            let scratch = cache.entries.entry(entity).or_default();
            // Held poses stand in only for pose segments still loading, and the
            // snapshot pins every segment whose pose feeds simulation.
            let clip_sampling = std::mem::take(&mut scratch.clip_sampling).held_poses_only();
            *scratch = AnimationEntityEvaluationScratch {
                clip_sampling,
                pose_history: self.presentation.clone(),
                // Keep interpolation valid on the first render-only frame after restore.
                skeleton_identity: std::ptr::from_ref(&*skeleton).addr(),
                ..Default::default()
            };
        }
        #[cfg(feature = "physics")]
        if let Some(mut cache) = world.get_resource_mut::<AnimationPhysicsCache>() {
            cache.entries.remove(&entity);
            cache.controlled_ready.remove(&entity);
            if let Some(pose) = &self.physics_pose {
                cache.entries.insert(
                    entity,
                    PhysicsPoseScratch {
                        animated: pose.clone(),
                        ready: self.physics_ready,
                        ..Default::default()
                    },
                );
            }
        }
        if let Some(queries) = world.get_resource::<MotionMatchAsyncQueries>() {
            queries.cancel_entity(entity);
        }
        Ok(())
    }

    fn validate(&self, skeleton: &Skeleton3D) -> Result<(), AnimationStateError> {
        let count = skeleton.bone_count as usize;
        let valid_pose = |pose: &[BoneTransform]| pose.len() == count && pose.iter().all(valid_bone);
        if self.version != ANIMATION_SNAPSHOT_VERSION
            || !valid_pose(&self.pose)
            || self.physics_pose.as_deref().is_some_and(|pose| !valid_pose(pose))
            || (self.presentation.initialized
                && (!valid_pose(&self.presentation.current) || !valid_pose(&self.presentation.previous)))
            || self.ragdoll.as_ref().is_some_and(|control| !control.valid_state())
            || self
                .body_placements
                .iter()
                .flatten()
                .any(|placement| !placement.is_finite())
            || self
                .root_motion
                .is_some_and(|delta| !delta.translation.is_finite() || !unit_rotation(delta.rotation))
            || self
                .morphs
                .as_ref()
                .is_some_and(|morphs| !valid_weights(&morphs.weights))
            || !valid_weights(&self.presentation.current_morphs)
            || !valid_weights(&self.presentation.previous_morphs)
        {
            return invalid("invalid animation pose, morph, root motion or ragdoll state");
        }
        for transform in self.local.map(|local| local.to_world()).into_iter().chain(self.global) {
            if !transform.position().is_finite()
                || !transform.scale().is_finite()
                || !unit_rotation(transform.rotation().to_glam())
            {
                return invalid("invalid animation node transform");
            }
        }
        Ok(())
    }
}

fn component<T: acacia_ecs::Component>(
    world: &World,
    entity: Entity,
) -> Result<acacia_ecs::Borrow<'_, T>, AnimationStateError> {
    world.get_component::<T>(entity).ok_or_else(|| {
        AnimationStateError::Invalid(format!(
            "animation entity {entity:?} is missing {}",
            std::any::type_name::<T>()
        ))
    })
}

fn invalid<T>(message: &str) -> Result<T, AnimationStateError> {
    Err(AnimationStateError::Invalid(message.into()))
}

fn unit_rotation(rotation: glam::Quat) -> bool {
    rotation.is_finite() && (rotation.length_squared() - 1.0).abs() < 0.001
}

fn valid_bone(bone: &BoneTransform) -> bool {
    bone.translation.is_finite() && bone.scale.is_finite() && unit_rotation(bone.rotation)
}

fn valid_weights(weights: &[(String, f32)]) -> bool {
    let mut names = HashSet::new();
    weights
        .iter()
        .all(|(name, weight)| weight.is_finite() && names.insert(name))
}
