use acacia_core::engine::{ToGlam, ToScript};
use std::collections::{HashMap, HashSet};

#[cfg(feature = "physics")]
use acacia_core::BodyType;
use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::transform3d::WorldTransform3D;
use acacia_ecs::{Active, IncludeInactive};
use glam::{Mat4, Vec3};

use crate::components::{Animator3D, PoseOutput, SkeletonRef};
use crate::graph::eval::PhysicsWorld3D;
use crate::skeleton::BoneTransform;
use crate::skinning::{SkinningData, compute_skinning_matrices_into};

use super::evaluation_cache::AnimationEvaluationCache;
use super::socket_attachments::global_transform_to_mat4;
use crate::ragdoll::{RagdollBodyTarget, RagdollControl, RagdollMapping3D, blend_physics_pose_into};
use acacia_physics3d::Rigidbody3D;
use glam::Quat;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct PhysicsPoseScratch {
    pub(super) animated: Vec<BoneTransform>,
    pub(super) targets: Vec<RagdollBodyTarget>,
    pub(super) model: Vec<Mat4>,
    pub(super) blended: Vec<BoneTransform>,
    pub(super) ready: bool,
}

#[derive(Default)]
pub(crate) struct AnimationPhysicsCache {
    pub(super) entries: HashMap<Entity, PhysicsPoseScratch>,
    body_types: HashMap<Entity, BodyType>,
    body_targets: BTreeMap<Entity, Option<(Vec3, Quat)>>,
    late_globals: HashMap<Entity, Mat4>,
    drive_reports: HashSet<(Entity, String)>,
    blend_reports: HashSet<(Entity, String)>,
    pub(super) control_reports: HashSet<(Entity, String)>,
    pub(super) controlled_ready: HashSet<Entity>,
}

impl acacia_core::Resource for AnimationPhysicsCache {}

type PhysicsControllerQuery<'w> = Query<
    'w,
    (
        Entity,
        &'static mut RagdollMapping3D,
        Option<&'static SkeletonRef>,
        Option<&'static PoseOutput>,
        Option<&'static WorldTransform3D>,
        Option<&'static RagdollControl>,
    ),
    IncludeInactive,
>;

/// Capture any unplaced ragdoll row whose body received its first world
/// transform after `AnimationRagdollPrepare` and before `PhysicsSync3D` in the
/// same tick, so `PhysicsStep3D` never moves a body before its authored offset
/// is recorded. Uses `Deref` unless a new placement is ready so steady-state
/// ticks never mark `RagdollMapping3D` changed.
fn place_late_bodies(
    controllers: &mut PhysicsControllerQuery<'_>,
    globals: &Query<(Entity, &WorldTransform3D), IncludeInactive>,
    late_globals: &mut HashMap<Entity, Mat4>,
) {
    let mut any_unplaced = false;
    for (_, (_, mapping, ..)) in controllers.iter_mut() {
        if !mapping.has_body_placements() {
            any_unplaced = true;
            break;
        }
    }
    if !any_unplaced {
        return;
    }
    late_globals.clear();
    late_globals.extend(
        globals
            .iter()
            .map(|(_, (entity, global))| (entity, global_transform_to_mat4(*global))),
    );
    for (_, (entity, mut mapping, ..)) in controllers.iter_mut() {
        if !mapping.has_placeable_body(|body| late_globals.contains_key(&body)) {
            continue;
        }
        let Some(&global) = late_globals.get(&entity) else {
            continue;
        };
        let _ = mapping.place_bodies(Some(global), |body| late_globals.get(&body).copied());
    }
}

/// Runs after PhysicsSync3D has created/updated bodies, before PhysicsStep3D.
/// Captures any unplaced body that received its first world transform before
/// the step, then drives the controllers `animation_prepare_ragdolls` planned
/// this tick using next-kinematic targets to preserve solver velocity/contact
/// semantics.
pub(crate) fn animation_drive_physics(
    mut controllers: PhysicsControllerQuery<'_>,
    globals: Query<(Entity, &WorldTransform3D), IncludeInactive>,
    bodies: Query<(Entity, &Rigidbody3D), Active>,
    mut physics: Option<ResMut<PhysicsWorld3D>>,
    mut cache: ResMut<AnimationPhysicsCache>,
) {
    let Some(physics) = physics.as_deref_mut() else {
        cache.entries.clear();
        cache.body_types.clear();
        cache.body_targets.clear();
        cache.late_globals.clear();
        cache.drive_reports.clear();
        cache.blend_reports.clear();
        return;
    };
    place_late_bodies(&mut controllers, &globals, &mut cache.late_globals);
    cache.body_types.clear();
    cache
        .body_types
        .extend(bodies.iter().map(|(entity, body)| (entity, body.body_type())));
    cache.body_targets.clear();
    let mut seen = HashSet::new();
    let mut reports = HashSet::new();
    for (activity, (entity, mapping, skeleton_ref, pose, global, control)) in controllers.iter_mut() {
        if !activity.is_active() || !cache.controlled_ready.contains(&entity) {
            continue;
        }
        let (Some(skeleton_ref), Some(pose), Some(global), Some(control)) = (skeleton_ref, pose, global, control)
        else {
            continue;
        };
        let Some(skeleton) = skeleton_ref.skeleton.get() else {
            continue;
        };
        if let Some(binding) = mapping
            .bones()
            .iter()
            .find(|binding| !cache.body_types.contains_key(&binding.body))
        {
            reports.insert((
                entity,
                format!(
                    "ragdoll bone {} references {:?} without an active Rigidbody3D",
                    binding.bone_index, binding.body
                ),
            ));
            continue;
        }
        seen.insert(entity);
        let AnimationPhysicsCache {
            entries, body_targets, ..
        } = &mut *cache;
        let scratch = entries.entry(entity).or_default();
        scratch.ready = false;
        if let Err(error) = mapping.body_targets_into(
            &skeleton,
            &pose.local_transforms,
            global_transform_to_mat4(*global),
            &mut scratch.model,
            &mut scratch.targets,
        ) {
            reports.insert((entity, error.to_string()));
            continue;
        }
        scratch.animated.clone_from(&pose.local_transforms);
        for target in &mut scratch.targets {
            target.binding.physics_weight *= control.weight();
        }
        scratch.ready = true;
        // Publish after validation, never partially drive an invalid mapping.
        for target in &scratch.targets {
            let body = target.binding.body;
            let pose = (target.world_from_body.translation, target.world_from_body.rotation);
            match body_targets.entry(body) {
                std::collections::btree_map::Entry::Vacant(entry) => {
                    entry.insert(Some(pose));
                }
                std::collections::btree_map::Entry::Occupied(mut entry) => {
                    entry.insert(None);
                    reports.insert((body, "rigid body belongs to multiple ragdoll controllers".into()));
                }
            }
        }
    }
    cache.entries.retain(|entity, _| seen.contains(entity));
    for (&body, target) in &cache.body_targets {
        if cache.body_types.get(&body) == Some(&BodyType::Kinematic)
            && let Some((position, rotation)) = target
        {
            physics.move_position(body, position.to_script());
            physics.move_rotation(body, rotation.to_script());
        }
    }
    for (entity, message) in &reports {
        if !cache.drive_reports.contains(&(*entity, message.clone())) {
            tracing::error!(?entity, "animation physics: {message}");
        }
    }
    cache.drive_reports = reports;
}

/// Physics owns mapped dynamic bones after this point. Graph procedural nodes
/// run once before physics; skinning, sockets and interpolation see this result.
pub(crate) fn animation_blend_physics(
    mut controllers: Query<
        (
            Entity,
            &SkeletonRef,
            &mut PoseOutput,
            &mut SkinningData,
            &WorldTransform3D,
            &mut Animator3D,
        ),
        Active,
    >,
    physics: Option<Res<PhysicsWorld3D>>,
    mut cache: ResMut<AnimationPhysicsCache>,
    mut evaluation: ResMut<AnimationEvaluationCache>,
) {
    let Some(physics) = physics.as_deref() else {
        return;
    };
    let mut reports = HashSet::new();
    for (entity, skeleton_ref, mut pose, mut skinning, global, mut animator) in controllers.iter_mut() {
        let Some(skeleton) = skeleton_ref.skeleton.get() else {
            continue;
        };
        let AnimationPhysicsCache {
            entries,
            body_types,
            body_targets,
            blend_reports,
            ..
        } = &mut *cache;
        let Some(scratch) = entries.get_mut(&entity).filter(|scratch| scratch.ready) else {
            continue;
        };
        let result = blend_physics_pose_into(
            &skeleton,
            &scratch.animated,
            global_transform_to_mat4(*global),
            &scratch.targets,
            |body| {
                (body_types.get(&body) == Some(&BodyType::Dynamic)
                    && body_targets.get(&body).is_some_and(Option::is_some))
                .then(|| physics.body_pose(body))
                .flatten()
                .to_glam()
            },
            &mut scratch.blended,
            &mut scratch.model,
        );
        if let Err(error) = result {
            let message = error.to_string();
            if !blend_reports.contains(&(entity, message.clone())) {
                tracing::error!(?entity, "animation physics: {message}");
            }
            reports.insert((entity, message));
            continue;
        }
        if pose.local_transforms != scratch.blended {
            pose.local_transforms.clone_from(&scratch.blended);
            compute_skinning_matrices_into(
                &skeleton,
                &pose.local_transforms,
                &mut scratch.model,
                &mut skinning.matrices,
            );
        }
        if let Some(scratch) = evaluation.entries.get_mut(&entity) {
            // Animation already advanced the history once this fixed tick.
            // Replace only its current endpoint, not its previous endpoint.
            scratch.pose_history.current.clone_from(&pose.local_transforms);
        }
        let runtime = &mut animator.graph_instance.runtime;
        if let (Some(previous), Some(bones)) = (&mut runtime.previous_output_pose, &runtime.pose_bones) {
            for (transform, &bone) in previous.transforms.iter_mut().zip(bones) {
                *transform = pose.local_transforms[bone as usize];
            }
        }
    }
    cache.blend_reports = reports;
}
