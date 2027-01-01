use acacia_core::Entity;
#[cfg(feature = "runtime-render")]
use acacia_core::engine::{ToGlam, ToScript};
#[cfg(feature = "runtime-render")]
use acacia_ecs::MutRef;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, FixedTimestep};
#[cfg(feature = "runtime-render")]
use glam::{Mat4, Vec3};

use crate::components::{Animator3D, PoseOutput, SkeletonRef};
use crate::morph::MorphWeights;
#[cfg(feature = "runtime-render")]
use crate::morph::{MorphTargetData, parse_scoped_morph_target_name};
use crate::skinning::{SkinningData, compute_skinning_matrices_into};
use acacia_animation_core::AnimationUpdateMode;

use super::evaluation::{
    AnimationControllerItem, AnimationControllerOutputCache, AnimationControllerSnapshot,
    AnimationLocalTransformLookupItem, AnimationParentItem, AnimationTargetLookupItem,
};
#[cfg(feature = "runtime-render")]
use super::evaluation::{MorphAnimationConsumerItem, SkinningAnimationConsumerItem, TransformAnimationTargetApplyItem};
use super::evaluation_cache::{AnimationEntityEvaluationScratch, AnimationEvaluationCache};
#[cfg(feature = "runtime-render")]
use super::socket_attachments::local_transform_to_mat4;
use acacia_ecs::engine::interpolation_alpha;

pub(crate) fn collect_animation_controller_outputs(
    (controllers, boundaries): (
        Query<AnimationControllerItem<'_>, Active>,
        Query<Entity, acacia_ecs::IncludeInactive, acacia_ecs::With<Animator3D>>,
    ),
    parents: Query<AnimationParentItem<'_>, Active>,
    targets: Query<AnimationTargetLookupItem<'_>, Active>,
    local_transforms: Query<AnimationLocalTransformLookupItem<'_>, Active>,
    mut cache: ResMut<AnimationControllerOutputCache>,
    evaluation_cache: Option<Res<AnimationEvaluationCache>>,
    fixed: Option<Res<FixedTimestep>>,
) {
    cache.seen_controllers.clear();
    cache.controller_boundaries.clear();
    cache
        .controller_boundaries
        .extend(boundaries.iter().map(|(_, entity)| entity));
    cache.unready_controller_boundaries.clear();
    cache.parents.clear();
    cache.targets.clear();
    cache.local_transforms.clear();
    for (entity, parent) in parents.iter() {
        cache.parents.insert(entity, parent.0);
    }
    for (entity, target) in targets.iter() {
        cache.targets.insert(entity, *target);
    }
    for (entity, local) in local_transforms.iter() {
        cache.local_transforms.insert(entity, *local);
    }
    for (entity, skeleton_ref, animator, pose, morph_weights, skinning) in controllers.iter() {
        if skeleton_ref.skeleton.get().is_none() {
            cache.unready_controller_boundaries.insert(entity);
            cache.controllers.remove(&entity);
            continue;
        }
        cache.seen_controllers.insert(entity);
        let snapshot = cache
            .controllers
            .entry(entity)
            .or_insert_with(|| AnimationControllerSnapshot {
                pose: Vec::new(),
                morph_weights: None,
                skinning_matrices: None,
                import_scale: 1.0,
                model_space: Vec::new(),
            });
        update_controller_snapshot(snapshot, pose, morph_weights, skinning);
        if animator.update_mode == AnimationUpdateMode::Fixed {
            let scratch = evaluation_cache.as_deref().and_then(|cache| cache.entries.get(&entity));
            if let Some(skeleton) = skeleton_ref.skeleton.get() {
                let alpha = interpolation_alpha(fixed.as_deref());
                // A restore leaves a history to draw before its first tick.
                if let Some(scratch) =
                    scratch.filter(|scratch| scratch.has_evaluated || scratch.pose_history.initialized)
                {
                    scratch.pose_history.present(pose, alpha, &mut snapshot.pose);
                    if let (Some(morphs), Some(output)) = (morph_weights, snapshot.morph_weights.as_mut()) {
                        scratch.pose_history.present_morphs(morphs, alpha, &mut output.weights);
                    }
                } else if evaluation_cache.is_some() {
                    // A fixed animator may be drawn before its first simulation tick.
                    snapshot.pose.clone_from(&skeleton.rest_pose);
                }
                if let Some(matrices) = snapshot.skinning_matrices.as_mut() {
                    compute_skinning_matrices_into(&skeleton, &snapshot.pose, &mut snapshot.model_space, matrices);
                }
            }
        } else if let Some(scratch) = evaluation_cache.as_deref().and_then(|cache| cache.entries.get(&entity)) {
            present_cadenced(snapshot, scratch, skeleton_ref, pose, morph_weights);
        }
    }

    let seen_controllers = std::mem::take(&mut cache.seen_controllers);
    cache.controllers.retain(|entity, _| seen_controllers.contains(entity));
    cache.seen_controllers = seen_controllers;
    for snapshot in cache.controllers.values_mut() {
        snapshot.import_scale = 1.0;
    }

    let mut controller_import_scales = std::mem::take(&mut cache.controller_import_scales);
    controller_import_scales.clear();
    controller_import_scales.extend(
        cache
            .targets
            .iter()
            .filter(|(_, target)| (target.import_scale - 1.0).abs() > f32::EPSILON)
            .filter_map(|(&entity, target)| {
                nearest_animation_controller_entity(entity, &cache).map(|controller| (controller, target.import_scale))
            }),
    );
    for &(controller, import_scale) in &controller_import_scales {
        if let Some(snapshot) = cache.controllers.get_mut(&controller)
            && snapshot.import_scale.to_bits() != import_scale.to_bits()
        {
            snapshot.import_scale = import_scale;
        }
    }
    cache.controller_import_scales = controller_import_scales;
}

/// Draw a frame-clock animator between cadenced evaluations. Alpha 1 draws
/// the evaluated pose as copied.
fn present_cadenced(
    snapshot: &mut AnimationControllerSnapshot,
    scratch: &AnimationEntityEvaluationScratch,
    skeleton_ref: &SkeletonRef,
    pose: &PoseOutput,
    morph_weights: Option<&MorphWeights>,
) {
    let Some(alpha) = scratch.cadence_alpha().filter(|&alpha| alpha < 1.0) else {
        return;
    };
    let Some(skeleton) = skeleton_ref.skeleton.get() else {
        return;
    };
    scratch.pose_history.present(pose, alpha, &mut snapshot.pose);
    if let (Some(morphs), Some(output)) = (morph_weights, snapshot.morph_weights.as_mut()) {
        scratch.pose_history.present_morphs(morphs, alpha, &mut output.weights);
    }
    if let Some(matrices) = snapshot.skinning_matrices.as_mut() {
        compute_skinning_matrices_into(&skeleton, &snapshot.pose, &mut snapshot.model_space, matrices);
    }
}

fn update_controller_snapshot(
    snapshot: &mut AnimationControllerSnapshot,
    pose: &PoseOutput,
    morph_weights: Option<&MorphWeights>,
    skinning: Option<&SkinningData>,
) {
    if snapshot.pose.as_slice() != pose.local_transforms.as_slice() {
        snapshot.pose.clone_from(&pose.local_transforms);
    }
    match (&mut snapshot.morph_weights, morph_weights) {
        (Some(current), Some(source)) => {
            if current.weights != source.weights {
                current.weights.clone_from(&source.weights);
            }
        }
        (current, source) => *current = source.cloned(),
    }
    update_optional_vec(
        &mut snapshot.skinning_matrices,
        skinning.map(|data| data.matrices.as_slice()),
    );
}

fn update_optional_vec<T: Clone + PartialEq>(current: &mut Option<Vec<T>>, source: Option<&[T]>) {
    match (current.as_mut(), source) {
        (Some(current), Some(source)) if current.as_slice() != source => {
            current.clear();
            current.extend_from_slice(source);
        }
        (None, Some(source)) => {
            *current = Some(source.to_vec());
        }
        (Some(_), None) => {
            *current = None;
        }
        _ => {}
    }
}

#[cfg(feature = "runtime-render")]
pub(crate) fn apply_transform_animation_targets(
    mut transforms: Query<TransformAnimationTargetApplyItem<'_>, Active>,
    mut morph_consumers: Query<MorphAnimationConsumerItem<'_>, Active>,
    mut skinning_consumers: Query<SkinningAnimationConsumerItem<'_>, Active>,
    cache: Res<AnimationControllerOutputCache>,
) {
    for (entity, target, mut local) in transforms.iter_mut() {
        let Some(controller) = nearest_animation_controller(entity, &cache) else {
            continue;
        };
        let Some(transform) = controller.pose.get(target.bone_index as usize) else {
            continue;
        };
        let position = transform.translation * target.import_scale;
        let scale = transform.scale * target.import_scale;
        if local.local_position().to_glam() != position
            || local.local_rotation().to_glam() != transform.rotation
            || local.local_scale().to_glam() != scale
        {
            local.set_local_position(position.to_script());
            local.set_local_rotation(transform.rotation.to_script());
            local.set_local_scale(scale.to_script());
        }
    }

    for (entity, mut weights, morph_ref) in morph_consumers.iter_mut() {
        let Some(controller) = nearest_animation_controller(entity, &cache) else {
            if !weights.weights.is_empty() && has_unready_animation_controller_boundary(entity, &cache) {
                weights.weights.clear();
            }
            continue;
        };
        let Some(controller_weights) = controller.morph_weights.as_ref() else {
            if !weights.weights.is_empty() {
                weights.weights.clear();
            }
            continue;
        };
        let target_bone = nearest_animation_target_bone(entity, &cache);
        let morphs = morph_ref.morphs.get();
        let resolved = resolve_morph_weights(morphs.as_deref(), &controller_weights.weights, target_bone);
        if weights.weights != resolved {
            weights.weights = resolved;
        }
    }

    for (entity, mut data, _skin_ref) in skinning_consumers.iter_mut() {
        let Some((controller_entity, controller)) = nearest_animation_controller_entry(entity, &cache) else {
            if !data.matrices.is_empty() && has_unready_animation_controller_boundary(entity, &cache) {
                data.matrices.clear();
            }
            continue;
        };
        let Some(controller_matrices) = controller.skinning_matrices.as_ref() else {
            if !data.matrices.is_empty() {
                data.matrices.clear();
            }
            continue;
        };
        let Some(mesh_model) = controller_relative_model_matrix(entity, controller_entity, controller, &cache) else {
            clone_matrices_if_changed(&mut data, controller_matrices);
            continue;
        };
        let determinant = mesh_model.determinant();
        if !determinant.is_finite() || determinant.abs() <= f32::EPSILON {
            clone_matrices_if_changed(&mut data, controller_matrices);
            continue;
        }
        let import_conversion = Mat4::from_scale(Vec3::splat(controller.import_scale));
        let mesh_rebase = mesh_model.inverse() * import_conversion;
        if data.matrices.len() != controller_matrices.len()
            || data
                .matrices
                .iter()
                .zip(controller_matrices)
                .any(|(current, matrix)| *current != mesh_rebase * *matrix)
        {
            data.matrices.clear();
            data.matrices
                .extend(controller_matrices.iter().map(|matrix| mesh_rebase * *matrix));
        }
    }
}

#[cfg(feature = "runtime-render")]
fn clone_matrices_if_changed(data: &mut MutRef<'_, SkinningData>, source: &[Mat4]) {
    if data.matrices.as_slice() != source {
        data.matrices.clear();
        data.matrices.extend_from_slice(source);
    }
}

#[cfg(feature = "runtime-render")]
fn controller_relative_model_matrix(
    entity: Entity,
    controller_entity: Entity,
    controller: &AnimationControllerSnapshot,
    cache: &AnimationControllerOutputCache,
) -> Option<Mat4> {
    let mut chain = Vec::new();
    let mut current = entity;
    let mut depth = 0usize;
    while current != controller_entity {
        chain.push(current);
        current = *cache.parents.get(&current)?;
        depth += 1;
        if depth > cache.parents.len() {
            return None;
        }
    }

    let mut model = Mat4::IDENTITY;
    for entity in chain.into_iter().rev() {
        let local = if let Some(target) = cache.targets.get(&entity) {
            let pose = controller.pose.get(target.bone_index as usize)?;
            Mat4::from_scale_rotation_translation(
                pose.scale * target.import_scale,
                pose.rotation,
                pose.translation * target.import_scale,
            )
        } else {
            local_transform_to_mat4(*cache.local_transforms.get(&entity)?)
        };
        model *= local;
    }
    Some(model)
}

#[cfg(feature = "runtime-render")]
pub(super) fn morph_weights_for_target(
    controller_weights: &[(String, f32)],
    target_bone: Option<u16>,
) -> Vec<(String, f32)> {
    controller_weights
        .iter()
        .filter_map(|(name, weight)| match parse_scoped_morph_target_name(name) {
            Some((bone, name)) if Some(bone) == target_bone => Some((name.to_string(), *weight)),
            Some(_) => None,
            None => Some((name.clone(), *weight)),
        })
        .collect()
}

#[cfg(feature = "runtime-render")]
pub(super) fn resolve_morph_weights(
    morphs: Option<&MorphTargetData>,
    controller_weights: &[(String, f32)],
    target_bone: Option<u16>,
) -> Vec<(String, f32)> {
    let mut resolved: Vec<(String, f32)> = morphs
        .into_iter()
        .flat_map(|morphs| morphs.targets.iter())
        .filter(|target| target.default_weight.is_finite() && target.default_weight.abs() > f32::EPSILON)
        .map(|target| (target.name.clone(), target.default_weight))
        .collect();

    for (name, weight) in morph_weights_for_target(controller_weights, target_bone) {
        if !weight.is_finite() {
            continue;
        }
        if weight.abs() <= f32::EPSILON {
            resolved.retain(|(existing, _)| existing != &name);
        } else if let Some((_, existing)) = resolved.iter_mut().find(|(existing, _)| existing == &name) {
            *existing = weight;
        } else {
            resolved.push((name, weight));
        }
    }

    resolved
}

#[cfg(feature = "runtime-render")]
fn nearest_animation_target_bone(entity: Entity, cache: &AnimationControllerOutputCache) -> Option<u16> {
    let mut current = Some(entity);
    let mut depth = 0usize;
    while let Some(candidate) = current {
        if let Some(target) = cache.targets.get(&candidate) {
            return Some(target.bone_index);
        }
        if cache.controller_boundaries.contains(&candidate) {
            return None;
        }
        current = cache.parents.get(&candidate).copied();
        depth += 1;
        if depth > cache.parents.len() {
            return None;
        }
    }
    None
}

#[cfg(feature = "runtime-render")]
fn nearest_animation_controller(
    entity: Entity,
    cache: &AnimationControllerOutputCache,
) -> Option<&AnimationControllerSnapshot> {
    nearest_animation_controller_entry(entity, cache).map(|(_, controller)| controller)
}

fn nearest_animation_controller_entity(entity: Entity, cache: &AnimationControllerOutputCache) -> Option<Entity> {
    nearest_animation_controller_entry(entity, cache).map(|(entity, _)| entity)
}

fn nearest_animation_controller_entry(
    entity: Entity,
    cache: &AnimationControllerOutputCache,
) -> Option<(Entity, &AnimationControllerSnapshot)> {
    let mut current = cache.parents.get(&entity).copied();
    let mut depth = 0usize;
    while let Some(ancestor) = current {
        if let Some(controller) = cache.controllers.get(&ancestor) {
            return Some((ancestor, controller));
        }
        if cache.controller_boundaries.contains(&ancestor) {
            return None;
        }
        current = cache.parents.get(&ancestor).copied();
        depth += 1;
        if depth > cache.parents.len() {
            return None;
        }
    }
    None
}

#[cfg(feature = "runtime-render")]
fn has_unready_animation_controller_boundary(entity: Entity, cache: &AnimationControllerOutputCache) -> bool {
    let mut current = cache.parents.get(&entity).copied();
    let mut depth = 0usize;
    while let Some(ancestor) = current {
        if cache.controller_boundaries.contains(&ancestor) {
            return cache.unready_controller_boundaries.contains(&ancestor);
        }
        current = cache.parents.get(&ancestor).copied();
        depth += 1;
        if depth > cache.parents.len() {
            return false;
        }
    }
    false
}
