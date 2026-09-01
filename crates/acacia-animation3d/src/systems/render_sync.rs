/// Copy evaluated animation skinning into render-visible skinned mesh data.
///
/// `SkinningData` is produced by animation evaluation; `SkinRef` supplies the
/// per-vertex influences imported with the mesh. The render pipeline consumes
/// the resulting `SkinnedMeshRenderer3D` when building draw lists.
pub fn sync_skinned_mesh_renderers(
    mut query: Query<SkinnedMeshSyncItem<'_>>,
    server: Res<AssetServer>,
) {
    for (skin_ref, skinning, renderer) in query.iter_mut() {
        let skin_id = skin_ref.skin.id();
        if skin_id == AssetId::NIL {
            renderer.clear_skinning();
            continue;
        }

        if skin_ref.skin.get().is_none() {
            if let Some(handle) = server.get_handle::<Skin>(skin_id) {
                skin_ref.skin = handle;
            } else if skin_ref.skin.state() == HandleState::NotLoaded
                && server.has_catalog_entry(skin_id)
            {
                skin_ref.skin = server.load::<Skin>(skin_id);
            }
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
        let corrected = skin.bind_correction.len() == skinning.matrices.len();
        let matrices_changed = if corrected {
            renderer.skin_matrices().len() != skinning.matrices.len()
                || renderer
                    .skin_matrices()
                    .iter()
                    .zip(skinning.matrices.iter().zip(&skin.bind_correction))
                    .any(|(current, (matrix, correction))| *current != *matrix * *correction)
        } else {
            renderer.skin_matrices() != skinning.matrices.as_slice()
        };
        if matrices_changed {
            let skin_matrices = if corrected {
                skinning
                    .matrices
                    .iter()
                    .zip(skin.bind_correction.iter())
                    .map(|(matrix, correction)| *matrix * *correction)
                    .collect()
            } else {
                skinning.matrices.clone()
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
    mut query: Query<MorphTargetSyncItem<'_>>,
    server: Res<AssetServer>,
    mut sync_cache: ResMut<SkinnedMorphSyncCache>,
    gpu: Option<Res<GpuDevice>>,
    mut buffers: Option<ResMut<BufferStore>>,
    mut vertex_overrides: Option<ResMut<MeshVertexOverrideStore>>,
) {
    sync_cache.seen.clear();
    for (entity, morph_ref, weights, mesh_filter, mut skinned_renderer) in query.iter_mut() {
        if skinned_renderer.is_some() {
            sync_cache.seen.insert(entity);
        } else {
            sync_cache.entries.remove(&entity);
        }
        let morph_id = morph_ref.morphs.id();
        if morph_id == AssetId::NIL || weights.is_empty() {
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
            if let Some(handle) = server.get_handle::<MorphTargetData>(morph_id) {
                morph_ref.morphs = handle;
            } else if morph_ref.morphs.state() == HandleState::NotLoaded
                && server.has_catalog_entry(morph_id)
            {
                morph_ref.morphs = server.load::<MorphTargetData>(morph_id);
            }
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
            let unchanged = sync_cache.entries.get(&entity).is_some_and(|state| {
                state.morph_identity == morph_identity
                    && state.weights.as_slice() == weights.weights.as_slice()
                    && state.output_revision == renderer.morph_revision()
            });
            if unchanged {
                continue;
            }

            let deltas = accumulate_morph_deltas(&morphs, weights, vertex_count);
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
                    output_revision: renderer.morph_revision(),
                },
            );
            continue;
        }

        let Some((position_deltas, normal_deltas)) =
            accumulate_morph_deltas(&morphs, weights, vertex_count)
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
            if let Some(handle) = server.get_handle::<Mesh>(mesh_id) {
                mesh_filter.mesh = handle;
            } else if mesh_filter.mesh.state() == HandleState::NotLoaded
                && server.has_catalog_entry(mesh_id)
            {
                mesh_filter.mesh = server.load::<Mesh>(mesh_id);
            }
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

fn accumulate_morph_deltas(
    morphs: &MorphTargetData,
    weights: &MorphWeights,
    vertex_count: usize,
) -> Option<MorphDeltas> {
    let mut position_deltas = vec![[0.0, 0.0, 0.0]; vertex_count];
    let mut normal_deltas = vec![[0.0, 0.0, 0.0]; vertex_count];
    let mut any_weight = false;
    for (target_name, weight) in &weights.weights {
        if !weight.is_finite() || weight.abs() <= f32::EPSILON {
            continue;
        }
        let Some(target) = morphs
            .targets
            .iter()
            .find(|target| target.name == *target_name)
        else {
            continue;
        };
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
                *weight,
            );
            if let Some(delta) = target.normal_deltas.get(index) {
                add_weighted_delta(&mut normal_deltas[index], *delta, *weight);
            }
        }
    }
    any_weight.then_some((position_deltas, normal_deltas))
}

fn add_weighted_delta(out: &mut [f32; 3], delta: [f32; 3], weight: f32) {
    out[0] += delta[0] * weight;
    out[1] += delta[1] * weight;
    out[2] += delta[2] * weight;
}
