/// Copy evaluated animation skinning into render-visible skinned mesh data.
///
/// `SkinningData` is produced by animation evaluation; `SkinRef` supplies the
/// per-vertex influences imported with the mesh. The render pipeline consumes
/// the resulting `SkinnedMeshRenderer3D` when building draw lists.
pub fn sync_skinned_mesh_renderers(
    mut query: Query<SkinnedMeshSyncItem<'_>, Active>,
    server: Res<AssetServer>,
    controllers: Option<Res<AnimationControllerOutputCache>>,
) {
    for (entity, skin_ref, skinning, renderer) in query.iter_mut() {
        let matrices = controllers
            .as_deref()
            .and_then(|cache| cache.controllers.get(&entity))
            .and_then(|controller| controller.skinning_matrices.as_deref())
            .unwrap_or(&skinning.matrices);
        let skin_id = skin_ref.skin.id();
        if skin_id == AssetId::NIL {
            renderer.clear_skinning();
            continue;
        }

        if skin_ref.skin.get().is_none() {
            match server.get_handle::<Skin>(skin_id) { Some(handle) => {
                skin_ref.skin = handle;
            } _ => if skin_ref.skin.state() == HandleState::NotLoaded
                && server.has_catalog_entry(skin_id)
            {
                skin_ref.skin = server.load::<Skin>(skin_id);
            }}
        }

        let Some(skin) = skin_ref.skin.get() else {
            renderer.clear_skinning();
            continue;
        };
        // A mesh bound at a different pose than the skeleton carries a
        // per-bone correction; right-multiplying it recovers this mesh's own
        // bind pose from the shared palette. The animation consumer has already
        // rebased that palette into the mesh entity's local space, so the draw
        // collector's model matrix supplies the node transform exactly once.
        // The length guard keeps meshes that bind like the skeleton -- and
        // assets baked before corrections existed -- on the untouched matrices.
        let corrected = skin.bind_correction.len() == matrices.len();
        let matrices_changed = if corrected {
            renderer.skin_matrices().len() != matrices.len()
                || renderer
                    .skin_matrices()
                    .iter()
                    .zip(matrices.iter().zip(&skin.bind_correction))
                    .any(|(current, (matrix, correction))| *current != *matrix * *correction)
        } else {
            renderer.skin_matrices() != matrices
        };
        if matrices_changed {
            let skin_matrices = if corrected {
                matrices
                    .iter()
                    .zip(skin.bind_correction.iter())
                    .map(|(matrix, correction)| *matrix * *correction)
                    .collect()
            } else {
                matrices.to_vec()
            };
            renderer.set_skin_matrices(skin_matrices);
        }

        let influences_changed = renderer.influences().len() != skin.influences.len()
            || renderer
                .influences()
                .iter()
                .zip(&skin.influences)
                .any(|(current, source)| {
                    current.joints != source.joints || current.weights != source.weights
                });
        if influences_changed {
            renderer.set_influences(
                skin.influences
                    .iter()
                    .map(|influence| RenderSkinInfluence {
                        joints: influence.joints,
                        weights: influence.weights,
                    })
                    .collect(),
            );
        }
    }
}

/// Resolve morph target weights into render-visible vertex data.
///
/// Skinned meshes keep the accumulated morph deltas on `SkinnedMeshRenderer3D`
/// so skinning can apply them before bone matrices. Static meshes publish a
/// per-entity vertex-buffer override for the render collector.
pub fn sync_morph_targets_to_render(
    mut query: Query<MorphTargetSyncItem<'_>, Active>,
    server: Res<AssetServer>,
    mut sync_cache: ResMut<SkinnedMorphSyncCache>,
    gpu: Option<Res<GpuDevice>>,
    mut buffers: Option<ResMut<BufferStore>>,
    mut vertex_overrides: Option<ResMut<MeshVertexOverrideStore>>,
    controllers: Option<Res<AnimationControllerOutputCache>>,
) {
    sync_cache.seen.clear();
    for (entity, morph_ref, weights, scripted, mesh_filter, mut skinned_renderer) in
        query.iter_mut()
    {
        let weights = controllers
            .as_deref()
            .and_then(|cache| cache.controllers.get(&entity))
            .and_then(|controller| controller.morph_weights.as_ref())
            .unwrap_or(weights);
        if skinned_renderer.is_some() {
            sync_cache.seen.insert(entity);
        } else {
            sync_cache.entries.remove(&entity);
        }
        let scripted_weights = scripted.map_or(&[][..], |scripted| scripted.weights.as_slice());
        let morph_id = morph_ref.morphs.id();
        if morph_id == AssetId::NIL || (weights.is_empty() && scripted_weights.is_empty()) {
            clear_morph_output(
                entity,
                skinned_renderer,
                vertex_overrides.as_deref_mut(),
                buffers.as_deref_mut(),
            );
            sync_cache.entries.remove(&entity);
            continue;
        }

        if morph_ref.morphs.get().is_none() {
            match server.get_handle::<MorphTargetData>(morph_id) { Some(handle) => {
                morph_ref.morphs = handle;
            } _ => if morph_ref.morphs.state() == HandleState::NotLoaded
                && server.has_catalog_entry(morph_id)
            {
                morph_ref.morphs = server.load::<MorphTargetData>(morph_id);
            }}
        }
        let Some(morphs) = morph_ref.morphs.get() else {
            clear_morph_output(
                entity,
                skinned_renderer,
                vertex_overrides.as_deref_mut(),
                buffers.as_deref_mut(),
            );
            sync_cache.entries.remove(&entity);
            continue;
        };

        let vertex_count = morphs.vertex_count as usize;
        if let Some(renderer) = skinned_renderer.as_deref_mut() {
            let morph_identity = Arc::as_ptr(&morphs) as usize;
            let cached = sync_cache.entries.get(&entity);
            let unchanged = cached.is_some_and(|state| {
                state.morph_identity == morph_identity
                    && state.weights.as_slice() == weights.weights.as_slice()
                    && state.scripted_weights.as_slice() == scripted_weights
                    && state.output_revision == renderer.morph_revision()
            });
            if unchanged {
                continue;
            }
            // Only the frames where the scripted set actually moved are worth a
            // diagnostic; the cache is what tells them apart from the steady
            // state this system otherwise runs in every frame.
            let scripted_changed =
                cached.is_none_or(|state| state.scripted_weights.as_slice() != scripted_weights);
            if scripted_changed {
                warn_unknown_scripted_targets(&morphs, scripted_weights);
            }

            let deltas = accumulate_morph_deltas(&morphs, weights, scripted_weights, vertex_count);
            destroy_morph_vertex_override(
                entity,
                vertex_overrides.as_deref_mut(),
                buffers.as_deref_mut(),
            );
            if let Some((position_deltas, normal_deltas)) = deltas {
                renderer.set_morph_deltas(position_deltas, normal_deltas);
            } else {
                renderer.clear_morph_deltas();
            }
            sync_cache.entries.insert(
                entity,
                SkinnedMorphSyncState {
                    morph_identity,
                    weights: weights.weights.clone(),
                    scripted_weights: scripted_weights.to_vec(),
                    output_revision: renderer.morph_revision(),
                },
            );
            continue;
        }

        let Some((position_deltas, normal_deltas)) =
            accumulate_morph_deltas(&morphs, weights, scripted_weights, vertex_count)
        else {
            clear_morph_output(
                entity,
                skinned_renderer,
                vertex_overrides.as_deref_mut(),
                buffers.as_deref_mut(),
            );
            continue;
        };

        if mesh_filter.mesh.get().is_none() {
            let mesh_id = mesh_filter.mesh.id();
            match server.get_handle::<Mesh>(mesh_id) { Some(handle) => {
                mesh_filter.mesh = handle;
            } _ => if mesh_filter.mesh.state() == HandleState::NotLoaded
                && server.has_catalog_entry(mesh_id)
            {
                mesh_filter.mesh = server.load::<Mesh>(mesh_id);
            }}
        }
        let Some(mesh) = mesh_filter.mesh.get() else {
            destroy_morph_vertex_override(
                entity,
                vertex_overrides.as_deref_mut(),
                buffers.as_deref_mut(),
            );
            continue;
        };
        let Some(vertex_bytes) =
            build_morphed_vertex_bytes(&mesh, &position_deltas, &normal_deltas)
        else {
            destroy_morph_vertex_override(
                entity,
                vertex_overrides.as_deref_mut(),
                buffers.as_deref_mut(),
            );
            continue;
        };
        if gpu.is_none() || buffers.is_none() || vertex_overrides.is_none() {
            destroy_morph_vertex_override(
                entity,
                vertex_overrides.as_deref_mut(),
                buffers.as_deref_mut(),
            );
            continue;
        }
        let gpu = gpu.as_deref().expect("GPU checked above");
        let buffers = buffers.as_deref_mut().expect("buffer store checked above");
        let overrides = vertex_overrides
            .as_deref_mut()
            .expect("vertex overrides checked above");
        if let Some(previous) = overrides.remove(entity) {
            let _ = buffers.destroy(previous);
        }
        let handle = buffers.create_init(
            gpu,
            "morphed_mesh_vertices",
            &vertex_bytes,
            BufferUsages::VERTEX,
        );
        overrides.insert(entity, handle);
    }
    let seen = std::mem::take(&mut sync_cache.seen);
    sync_cache
        .entries
        .retain(|entity, _| seen.contains(entity));
    sync_cache.seen = seen;
}

fn clear_morph_output(
    entity: Entity,
    renderer: Option<&mut SkinnedMeshRenderer3D>,
    overrides: Option<&mut MeshVertexOverrideStore>,
    buffers: Option<&mut BufferStore>,
) {
    if let Some(renderer) = renderer {
        renderer.clear_morph_deltas();
    }
    destroy_morph_vertex_override(entity, overrides, buffers);
}

fn destroy_morph_vertex_override(
    entity: Entity,
    overrides: Option<&mut MeshVertexOverrideStore>,
    buffers: Option<&mut BufferStore>,
) {
    let Some(handle) = overrides.and_then(|overrides| overrides.remove(entity)) else {
        return;
    };
    if let Some(buffers) = buffers {
        let _ = buffers.destroy(handle);
    }
}

type MorphDeltas = (Vec<[f32; 3]>, Vec<[f32; 3]>);

/// Resolve the weight each target ends up rendering with.
///
/// Animation lays down its evaluated weights first and the scripted layer
/// overrides them by name, so a script that poses a target keeps that pose for
/// as long as it holds the entry. Names neither list shares with the asset have
/// nothing to displace and drop out here.
fn resolve_target_weights(
    morphs: &MorphTargetData,
    weights: &MorphWeights,
    scripted_weights: &[(String, f32)],
) -> Vec<Option<f32>> {
    let indices: HashMap<&str, usize> = morphs
        .targets
        .iter()
        .enumerate()
        .map(|(index, target)| (target.name.as_str(), index))
        .collect();
    let mut resolved = vec![None; morphs.targets.len()];
    for (target_name, weight) in weights.weights.iter().chain(scripted_weights) {
        if let Some(index) = indices.get(target_name.as_str()) {
            resolved[*index] = Some(*weight);
        }
    }
    resolved
}

fn accumulate_morph_deltas(
    morphs: &MorphTargetData,
    weights: &MorphWeights,
    scripted_weights: &[(String, f32)],
    vertex_count: usize,
) -> Option<MorphDeltas> {
    let resolved = resolve_target_weights(morphs, weights, scripted_weights);
    let mut position_deltas = vec![[0.0, 0.0, 0.0]; vertex_count];
    let mut normal_deltas = vec![[0.0, 0.0, 0.0]; vertex_count];
    let mut any_weight = false;
    for (target, weight) in morphs.targets.iter().zip(resolved) {
        let Some(weight) = weight else {
            continue;
        };
        if !weight.is_finite() || weight.abs() <= f32::EPSILON {
            continue;
        }
        if target.position_deltas.len() != vertex_count
            || (!target.normal_deltas.is_empty() && target.normal_deltas.len() != vertex_count)
        {
            return None;
        }
        any_weight = true;
        for index in 0..vertex_count {
            add_weighted_delta(
                &mut position_deltas[index],
                target.position_deltas[index],
                weight,
            );
            if let Some(delta) = target.normal_deltas.get(index) {
                add_weighted_delta(&mut normal_deltas[index], *delta, weight);
            }
        }
    }
    any_weight.then_some((position_deltas, normal_deltas))
}

/// Report scripted weights the mesh has no target for.
///
/// The FFI rejects unknown names once the morph asset is loaded, so what
/// reaches here is a name that was buffered before the asset resolved, or one
/// left behind when the mesh was reimported without it. Either way it silently
/// renders as nothing, which is worth saying once per change.
fn warn_unknown_scripted_targets(morphs: &MorphTargetData, scripted_weights: &[(String, f32)]) {
    for (target_name, _) in scripted_weights {
        if !morphs
            .targets
            .iter()
            .any(|target| target.name == *target_name)
        {
            tracing::warn!(
                target_name = target_name.as_str(),
                "scripted morph weight names no target on this mesh; it will not render"
            );
        }
    }
}

fn add_weighted_delta(out: &mut [f32; 3], delta: [f32; 3], weight: f32) {
    out[0] += delta[0] * weight;
    out[1] += delta[1] * weight;
    out[2] += delta[2] * weight;
}
