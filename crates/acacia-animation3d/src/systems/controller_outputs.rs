// ---------------------------------------------------------------------------
// animation_evaluate system
// ---------------------------------------------------------------------------

/// Main animation evaluation system.
///
/// For each entity with [`SkeletonRef`], [`Animator3D`], [`PoseOutput`], and
/// [`SkinningData`], evaluate the animation graph and write results to
/// `PoseOutput` and `SkinningData`.
///
/// Scheduled in `Phase::PreRender` as `"AnimEvaluate"`.
#[allow(clippy::too_many_arguments)]
pub fn animation_evaluate(
    mut query: Query<AnimationEvaluateItem<'_>, IncludeInactive>,
    time: Res<Time>,
    server: Res<AssetServer>,
    physics_world: Option<Res<PhysicsWorld3D>>,
    motion_lod: Res<MotionMatchLodConfig>,
    motion_async_queries: Res<MotionMatchAsyncQueries>,
    mut tag_events: EventWriter<AnimationTagEvent>,
    mut mismatch_reports: ResMut<AnimationGraphSkeletonMismatchReports>,
    mut evaluation_cache: ResMut<AnimationEvaluationCache>,
) {
    let dt = time.delta_secs();
    let physics_world = physics_world.as_deref();
    let evaluation_frame = evaluation_cache.begin_frame();

    for (_, (
        entity,
        skeleton_ref,
        animator,
        pose_output,
        skinning,
        morph_weights,
        global,
        mut root_motion,
    )) in query.iter_mut()
    {
        if !animator.enabled {
            clear_root_motion(&mut root_motion);
            continue;
        }

        let skeleton_id = skeleton_ref.skeleton.id();
        if skeleton_ref.skeleton.get().is_none() && skeleton_id != AssetId::NIL {
            if let Some(handle) = server.get_handle::<Skeleton>(skeleton_id) {
                skeleton_ref.skeleton = handle;
            } else if skeleton_ref.skeleton.state() == HandleState::NotLoaded
                && server.has_catalog_entry(skeleton_id)
            {
                skeleton_ref.skeleton = server.load::<Skeleton>(skeleton_id);
            }
        }

        let Some(skeleton_arc) = skeleton_ref.skeleton.get() else {
            skinning.matrices.clear();
            if let Some(weights) = morph_weights {
                weights.weights.clear();
            }
            clear_root_motion(&mut root_motion);
            continue;
        };
        let skeleton: &Skeleton = &skeleton_arc;
        let scratch = evaluation_cache.get(entity, evaluation_frame);

        let Some(graph) = resolve_graph_asset(&server, animator) else {
            let pose_changed = write_rest_pose(skeleton, pose_output, skinning, scratch);
            scratch.finish_without_evaluation(skeleton, None, animator, pose_changed);
            if animator.graph_instance.graph_id() != AssetId::NIL
                && matches!(
                    animator.graph_instance.graph.state(),
                    HandleState::Missing | HandleState::Failed
                )
            {
                if let Some(weights) = morph_weights {
                    weights.weights.clear();
                }
            }
            clear_root_motion(&mut root_motion);
            continue;
        };

        if graph.skeleton_id != AssetId::NIL
            && skeleton_id != AssetId::NIL
            && graph.skeleton_id != skeleton_id
        {
            let pose_changed = write_rest_pose(skeleton, pose_output, skinning, scratch);
            scratch.finish_without_evaluation(skeleton, Some(&graph), animator, pose_changed);
            clear_root_motion(&mut root_motion);
            let graph_id = animator.graph_instance.graph_id();
            if mismatch_reports.should_report(graph_id, skeleton_id) {
                tracing::error!(
                    "animation graph asset {graph_id} was authored for skeleton {} but the entity uses skeleton {skeleton_id}; the graph will not be evaluated",
                    graph.skeleton_id
                );
            }
            continue;
        }

        if !scratch.needs_evaluation(skeleton, &graph, animator) {
            clear_root_motion(&mut root_motion);
            continue;
        }

        let lod_level = animator.lod_level;
        evaluate_single_entity_with_runtime(
            skeleton,
            &graph,
            animator,
            AnimationEvalTargets {
                pose_output,
                skinning,
                root_motion,
                morph_weights,
            },
            AnimationEvalOptions {
                dt,
                asset_server: Some(&server),
            },
            entity,
            AnimationRuntimeInputs {
                physics_world,
                entity_global: global.map(|transform| global_transform_to_mat4(*transform)),
                tag_events: Some(&mut tag_events),
                motion_match_lod_level: lod_level,
                motion_match_lod_config: Some(&motion_lod),
                motion_match_async_queries: Some(&motion_async_queries),
                scratch,
            },
        );
    }
    evaluation_cache.finish_frame(evaluation_frame);
}

pub fn collect_animation_controller_outputs(
    controllers: Query<AnimationControllerItem<'_>, IncludeInactive>,
    parents: Query<AnimationParentItem<'_>, IncludeInactive>,
    targets: Query<AnimationTargetLookupItem<'_>, IncludeInactive>,
    local_transforms: Query<AnimationLocalTransformLookupItem<'_>, IncludeInactive>,
    mut cache: ResMut<AnimationControllerOutputCache>,
) {
    cache.seen_controllers.clear();
    cache.controller_boundaries.clear();
    cache.unready_controller_boundaries.clear();
    cache.parents.clear();
    cache.targets.clear();
    cache.local_transforms.clear();
    for (_, (entity, parent)) in parents.iter() {
        cache.parents.insert(entity, parent.0);
    }
    for (_, (entity, target)) in targets.iter() {
        cache.targets.insert(entity, *target);
    }
    for (_, (entity, local)) in local_transforms.iter() {
        cache.local_transforms.insert(entity, *local);
    }
    for (_, (entity, skeleton_ref, animator, pose, morph_weights, skinning)) in controllers.iter() {
        cache.controller_boundaries.insert(entity);
        if !animator.enabled {
            cache.controllers.remove(&entity);
            continue;
        }
        if skeleton_ref.skeleton.get().is_none() {
            cache.unready_controller_boundaries.insert(entity);
            cache.controllers.remove(&entity);
            continue;
        }
        cache.seen_controllers.insert(entity);
        if let Some(snapshot) = cache.controllers.get_mut(&entity) {
            update_controller_snapshot(snapshot, pose, morph_weights, skinning);
        } else {
            cache.controllers.insert(
                entity,
                AnimationControllerSnapshot {
                pose: pose.local_transforms.clone(),
                    morph_weights: morph_weights.map(|weights| weights.weights.clone()),
                    skinning_matrices: skinning.map(|data| data.matrices.clone()),
                    import_scale: 1.0,
                },
            );
        }
    }

    let seen_controllers = std::mem::take(&mut cache.seen_controllers);
    cache
        .controllers
        .retain(|entity, _| seen_controllers.contains(entity));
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
                nearest_animation_controller_entity(entity, &cache)
                    .map(|controller| (controller, target.import_scale))
            }),
    );
    for &(controller, import_scale) in &controller_import_scales {
        if let Some(snapshot) = cache.controllers.get_mut(&controller) {
            if snapshot.import_scale.to_bits() != import_scale.to_bits() {
                snapshot.import_scale = import_scale;
            }
        }
    }
    cache.controller_import_scales = controller_import_scales;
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
    update_optional_vec(
        &mut snapshot.morph_weights,
        morph_weights.map(|weights| weights.weights.as_slice()),
    );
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

pub fn apply_transform_animation_targets(
    mut transforms: Query<TransformAnimationTargetApplyItem<'_>, IncludeInactive>,
    mut morph_consumers: Query<MorphAnimationConsumerItem<'_>, IncludeInactive>,
    mut skinning_consumers: Query<SkinningAnimationConsumerItem<'_>, IncludeInactive>,
    cache: Res<AnimationControllerOutputCache>,
) {
    for (_, (entity, target, local)) in transforms.iter_mut() {
        let Some(controller) = nearest_animation_controller(entity, &cache) else {
            continue;
        };
        let Some(transform) = controller.pose.get(target.bone_index as usize) else {
            continue;
        };
        let position = transform.translation * target.import_scale;
        let scale = transform.scale * target.import_scale;
        if local.position != position || local.rotation != transform.rotation || local.scale != scale
        {
            local.position = position;
            local.rotation = transform.rotation;
            local.scale = scale;
        }
    }

    for (_, (entity, weights, morph_ref)) in morph_consumers.iter_mut() {
        let Some(controller) = nearest_animation_controller(entity, &cache) else {
            if has_unready_animation_controller_boundary(entity, &cache) {
                weights.weights.clear();
            }
            continue;
        };
        let Some(controller_weights) = controller.morph_weights.as_ref() else {
            weights.weights.clear();
            continue;
        };
        let target_bone = nearest_animation_target_bone(entity, &cache);
        let morphs = morph_ref.morphs.get();
        let resolved = resolve_morph_weights(
            morphs.as_deref(),
            controller_weights,
            target_bone,
        );
        if weights.weights != resolved {
            weights.weights = resolved;
        }
    }

    for (_, (entity, data, _skin_ref)) in skinning_consumers.iter_mut() {
        let Some((controller_entity, controller)) =
            nearest_animation_controller_entry(entity, &cache)
        else {
            if has_unready_animation_controller_boundary(entity, &cache) {
                data.matrices.clear();
            }
            continue;
        };
        let Some(controller_matrices) = controller.skinning_matrices.as_ref() else {
            data.matrices.clear();
            continue;
        };
        let Some(mesh_model) =
            controller_relative_model_matrix(entity, controller_entity, controller, &cache)
        else {
            clone_matrices_if_changed(&mut data.matrices, controller_matrices);
            continue;
        };
        let determinant = mesh_model.determinant();
        if !determinant.is_finite() || determinant.abs() <= f32::EPSILON {
            clone_matrices_if_changed(&mut data.matrices, controller_matrices);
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
            data.matrices.extend(
                controller_matrices
                    .iter()
                    .map(|matrix| mesh_rebase * *matrix),
            );
        }
    }
}

fn clone_matrices_if_changed(current: &mut Vec<Mat4>, source: &[Mat4]) {
    if current.as_slice() != source {
        current.clear();
        current.extend_from_slice(source);
    }
}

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

fn morph_weights_for_target(
    controller_weights: &[(String, f32)],
    target_bone: Option<u16>,
) -> Vec<(String, f32)> {
    controller_weights
        .iter()
        .filter_map(
            |(name, weight)| match parse_scoped_morph_target_name(name) {
                Some((bone, name)) if Some(bone) == target_bone => {
                    Some((name.to_string(), *weight))
                }
                Some(_) => None,
                None => Some((name.clone(), *weight)),
            },
        )
        .collect()
}

fn resolve_morph_weights(
    morphs: Option<&MorphTargetData>,
    controller_weights: &[(String, f32)],
    target_bone: Option<u16>,
) -> Vec<(String, f32)> {
    let mut resolved: Vec<(String, f32)> = morphs
        .into_iter()
        .flat_map(|morphs| morphs.targets.iter())
        .filter(|target| {
            target.default_weight.is_finite() && target.default_weight.abs() > f32::EPSILON
        })
        .map(|target| (target.name.clone(), target.default_weight))
        .collect();

    for (name, weight) in morph_weights_for_target(controller_weights, target_bone) {
        if !weight.is_finite() {
            continue;
        }
        if weight.abs() <= f32::EPSILON {
            resolved.retain(|(existing, _)| existing != &name);
        } else if let Some((_, existing)) = resolved
            .iter_mut()
            .find(|(existing, _)| existing == &name)
        {
            *existing = weight;
        } else {
            resolved.push((name, weight));
        }
    }

    resolved
}

fn nearest_animation_target_bone(
    entity: Entity,
    cache: &AnimationControllerOutputCache,
) -> Option<u16> {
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

fn nearest_animation_controller(
    entity: Entity,
    cache: &AnimationControllerOutputCache,
) -> Option<&AnimationControllerSnapshot> {
    nearest_animation_controller_entry(entity, cache).map(|(_, controller)| controller)
}

fn nearest_animation_controller_entity(
    entity: Entity,
    cache: &AnimationControllerOutputCache,
) -> Option<Entity> {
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

fn has_unready_animation_controller_boundary(
    entity: Entity,
    cache: &AnimationControllerOutputCache,
) -> bool {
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
