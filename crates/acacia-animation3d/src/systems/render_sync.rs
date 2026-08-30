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
            renderer.influences.clear();
            renderer.skin_matrices.clear();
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
            renderer.influences.clear();
            renderer.skin_matrices.clear();
            continue;
        };
        // A mesh bound at a different pose than the skeleton carries a
        // per-bone correction; right-multiplying it recovers this mesh's own
        // bind pose from the shared palette. The length guard keeps meshes that
        // bind like the skeleton -- and assets baked before corrections existed
        // -- on the untouched matrices.
        //
        // `node_bind_inverse` then comes off the left of both branches: the
        // inverse bind matrices are geometry-to-bone, so the palette carries the
        // mesh node's own transform, which the draw collector applies a second
        // time as the entity's model matrix.
        let node_bind_inverse = skin.node_bind_inverse;
        renderer.skin_matrices = if skin.bind_correction.len() == skinning.matrices.len() {
            skinning
                .matrices
                .iter()
                .zip(skin.bind_correction.iter())
                .map(|(matrix, correction)| node_bind_inverse * *matrix * *correction)
                .collect()
        } else {
            skinning
                .matrices
                .iter()
                .map(|matrix| node_bind_inverse * *matrix)
                .collect()
        };
        renderer.influences = skin
            .influences
            .iter()
            .map(|influence| RenderSkinInfluence {
                joints: influence.joints,
                weights: influence.weights,
            })
            .collect();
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
    gpu: Option<Res<GpuDevice>>,
    mut buffers: Option<ResMut<BufferStore>>,
    mut vertex_overrides: Option<ResMut<MeshVertexOverrideStore>>,
) {
    for (entity, morph_ref, weights, mesh_filter, skinned_renderer) in query.iter_mut() {
        let morph_id = morph_ref.morphs.id();
        if morph_id == AssetId::NIL || weights.is_empty() {
            clear_morph_output(
                entity,
                skinned_renderer,
                vertex_overrides.as_deref_mut(),
                buffers.as_deref_mut(),
            );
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
            continue;
        };

        let vertex_count = morphs.vertex_count as usize;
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

        if let Some(renderer) = skinned_renderer {
            destroy_morph_vertex_override(
                entity,
                vertex_overrides.as_deref_mut(),
                buffers.as_deref_mut(),
            );
            renderer.morph_position_deltas = position_deltas;
            renderer.morph_normal_deltas = normal_deltas;
            continue;
        }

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
}

fn clear_morph_output(
    entity: Entity,
    renderer: Option<&mut SkinnedMeshRenderer3D>,
    overrides: Option<&mut MeshVertexOverrideStore>,
    buffers: Option<&mut BufferStore>,
) {
    if let Some(renderer) = renderer {
        renderer.morph_position_deltas.clear();
        renderer.morph_normal_deltas.clear();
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
