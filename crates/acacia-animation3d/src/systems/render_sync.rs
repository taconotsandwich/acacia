use acacia_core::engine::{ToGlam, ToScript};
use std::collections::HashMap;
use std::sync::Arc;
#[cfg(feature = "runtime-render")]
use std::sync::Weak;

use acacia_core::{AssetId, AssetState};
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, MutRef};
use acacia_loader::AssetServer;
#[cfg(feature = "runtime-render")]
use acacia_mesh::Mesh;
#[cfg(feature = "runtime-render")]
use acacia_render3d::{MorphTargetSet, MorphTargetSource, MorphWeight, SkinnedMeshRenderer};

use crate::morph::{MorphTargetData, MorphWeights};
#[cfg(feature = "runtime-render")]
use crate::skinning::Skin3D;

use super::evaluation::{
    AnimationControllerOutputCache, MorphRenderResources, MorphTargetSyncItem, SkinnedMeshSyncItem,
    SkinnedMorphSyncCache, SkinnedMorphSyncState,
};

fn clear_skinning(renderer: &mut MutRef<'_, SkinnedMeshRenderer>) {
    if !renderer.skin_matrices().is_empty() || renderer.skin_influences().vertex_count() != 0 {
        renderer.clear_skinning();
    }
}

fn clear_morphs(renderer: &mut MutRef<'_, SkinnedMeshRenderer>) {
    if acacia_render3d::engine::skinned_mesh_morph_targets(renderer).is_some() {
        renderer.clear_morphs();
    }
}

/// Copy evaluated animation skinning into render-visible skinned mesh data.
///
/// `SkinningData` is produced by animation evaluation; `SkinRef` supplies the
/// per-vertex influences imported with the mesh. The render pipeline consumes
/// the resulting `SkinnedMeshRenderer` when building draw lists.
pub fn sync_skinned_mesh_renderers(
    mut query: Query<SkinnedMeshSyncItem<'_>, Active>,
    server: Res<AssetServer>,
    controllers: Option<Res<AnimationControllerOutputCache>>,
) {
    for (entity, mut skin_ref, skinning, mut renderer) in query.iter_mut() {
        let matrices = controllers
            .as_deref()
            .and_then(|cache| cache.controllers.get(&entity))
            .and_then(|controller| controller.skinning_matrices.as_deref())
            .unwrap_or(&skinning.matrices);
        let skin_id = skin_ref.skin.id();
        if skin_id == AssetId::NIL {
            clear_skinning(&mut renderer);
            continue;
        }

        if skin_ref.skin.get().is_none() {
            match server.get_handle::<Skin3D>(skin_id) {
                Some(handle) => {
                    skin_ref.skin = handle;
                }
                _ => {
                    if skin_ref.skin.state() == AssetState::NotLoaded && server.has_catalog_entry(skin_id) {
                        skin_ref.skin = server.load::<Skin3D>(skin_id);
                    }
                }
            }
        }

        let Some(skin) = skin_ref.skin.get() else {
            clear_skinning(&mut renderer);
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
                    .any(|(current, (matrix, correction))| current.to_glam() != (*matrix * *correction))
        } else {
            !renderer
                .skin_matrices()
                .iter()
                .copied()
                .eq(matrices.iter().map(|matrix| matrix.to_script()))
        };
        if matrices_changed {
            let skin_matrices = if corrected {
                matrices
                    .iter()
                    .zip(skin.bind_correction.iter())
                    .map(|(matrix, correction)| (*matrix * *correction).to_script())
                    .collect()
            } else {
                matrices.iter().map(|matrix| matrix.to_script()).collect()
            };
            renderer.set_skin_matrices(skin_matrices);
        }

        if renderer.skin_influences() != &skin.influences {
            renderer.set_skin_influences(skin.influences.clone());
        }
    }
}

/// Resolve morph target weights into the active targets the renderer draws.
///
/// Each morph asset becomes one shared `MorphTargetSet` whose deltas upload
/// once; a frame hands over only the active (target, weight) list. Skinned
/// meshes keep it on `SkinnedMeshRenderer`, which morphs before skinning.
/// Static meshes deform into a persistent vertex buffer, published once as
/// the entity's vertex override.
pub fn sync_morph_targets_to_render(
    mut query: Query<MorphTargetSyncItem<'_>, Active>,
    server: Res<AssetServer>,
    mut sync_cache: ResMut<SkinnedMorphSyncCache>,
    controllers: Option<Res<AnimationControllerOutputCache>>,
    render: MorphRenderResources<'_>,
) {
    let (gpu, mut buffers, mut uploads, mut overrides, mut deformed) = render;
    let cache = &mut *sync_cache;
    cache.seen.clear();
    cache.static_seen.clear();
    for (entity, mut morph_ref, weights, scripted, mut mesh_filter, skinned_renderer) in query.iter_mut() {
        let weights = controllers
            .as_deref()
            .and_then(|cache| cache.controllers.get(&entity))
            .and_then(|controller| controller.morph_weights.as_ref())
            .unwrap_or(weights);
        cache.seen.insert(entity);
        let scripted_weights = scripted.map_or(&[][..], |scripted| scripted.weights.as_slice());
        let morph_id = morph_ref.morphs.id();
        if morph_id == AssetId::NIL || (weights.is_empty() && scripted_weights.is_empty()) {
            if let Some(mut renderer) = skinned_renderer {
                clear_morphs(&mut renderer);
            }
            cache.entries.remove(&entity);
            continue;
        }

        if morph_ref.morphs.get().is_none() {
            match server.get_handle::<MorphTargetData>(morph_id) {
                Some(handle) => {
                    morph_ref.morphs = handle;
                }
                _ => {
                    if morph_ref.morphs.state() == AssetState::NotLoaded && server.has_catalog_entry(morph_id) {
                        morph_ref.morphs = server.load::<MorphTargetData>(morph_id);
                    }
                }
            }
        }
        let Some(morphs) = morph_ref.morphs.get() else {
            if let Some(mut renderer) = skinned_renderer {
                clear_morphs(&mut renderer);
            }
            cache.entries.remove(&entity);
            continue;
        };

        let morph_identity = Arc::as_ptr(&morphs) as usize;
        let cached = cache.entries.get(&entity);
        let unchanged = cached.is_some_and(|state| {
            state.morph_identity == morph_identity
                && state.weights.as_slice() == weights.weights.as_slice()
                && state.scripted_weights.as_slice() == scripted_weights
        });
        if !unchanged {
            // Only the frames where the scripted set actually moved are worth a
            // diagnostic; the cache is what tells them apart from the steady
            // state this system otherwise runs in every frame.
            let scripted_changed = cached.is_none_or(|state| state.scripted_weights.as_slice() != scripted_weights);
            if scripted_changed {
                warn_unknown_scripted_targets(&morphs, scripted_weights);
            }
            let targets = shared_target_set(&mut cache.sets, &morphs);
            let resolved = resolve_target_weights(&morphs, weights, scripted_weights);
            let active = active_target_weights(&targets, &resolved);
            cache.entries.insert(
                entity,
                SkinnedMorphSyncState {
                    morph_identity,
                    weights: weights.weights.clone(),
                    scripted_weights: scripted_weights.to_vec(),
                    targets,
                    active,
                    output_revision: 0,
                },
            );
        }
        let state = cache
            .entries
            .get_mut(&entity)
            .expect("morph sync state was just cached");

        if let Some(mut renderer) = skinned_renderer {
            if !unchanged || state.output_revision != acacia_render3d::engine::skinned_mesh_morph_revision(&renderer) {
                acacia_render3d::engine::skinned_mesh_set_morphs(
                    &mut renderer,
                    Arc::clone(&state.targets),
                    state.active.clone(),
                );
                state.output_revision = acacia_render3d::engine::skinned_mesh_morph_revision(&renderer);
            }
            continue;
        }
        if state.active.is_empty() {
            continue;
        }

        if acacia_render3d::engine::mesh_filter_runtime_handle(&mesh_filter).is_none()
            && acacia_render3d::engine::mesh_filter_handle(&mesh_filter)
                .get()
                .is_none()
        {
            let mesh_id = acacia_render3d::engine::mesh_filter_handle(&mesh_filter).id();
            match server.get_handle::<Mesh>(mesh_id) {
                Some(handle) => {
                    acacia_render3d::engine::mesh_filter_set_handle(&mut mesh_filter, handle);
                }
                _ => {
                    if acacia_render3d::engine::mesh_filter_handle(&mesh_filter).state() == AssetState::NotLoaded
                        && server.has_catalog_entry(mesh_id)
                    {
                        acacia_render3d::engine::mesh_filter_set_handle(&mut mesh_filter, server.load::<Mesh>(mesh_id));
                    }
                }
            }
        }
        let Some(mesh) = acacia_render3d::engine::mesh_filter_handle(&mesh_filter).get() else {
            continue;
        };
        let (Some(gpu), Some(buffers), Some(uploads), Some(overrides), Some(deformed)) = (
            gpu.as_deref(),
            buffers.as_deref_mut(),
            uploads.as_deref_mut(),
            overrides.as_deref_mut(),
            deformed.as_deref_mut(),
        ) else {
            continue;
        };
        let previous = deformed.static_morph(entity);
        let output = deformed.prepare_static_morph(entity, mesh, &state.targets, &state.active, gpu, buffers, uploads);
        match output {
            Some(output) => {
                cache.static_seen.insert(entity);
                if overrides.get(entity) != Some(output) {
                    overrides.insert(entity, output);
                }
            }
            None => {
                if previous.is_some() && overrides.get(entity) == previous {
                    overrides.remove(entity);
                }
            }
        }
    }

    let seen = &cache.seen;
    cache.entries.retain(|entity, _| seen.contains(entity));
    cache.sets.retain(|_, set| set.strong_count() > 0);
    // Static outputs not published this frame are released, and unpublished
    // where they are still the entity's override.
    if let (Some(buffers), Some(deformed)) = (buffers.as_deref_mut(), deformed.as_deref_mut()) {
        let mut overrides = overrides.as_deref_mut();
        deformed.retain_static_morphs(buffers, |entity, output| {
            let keep = cache.static_seen.contains(&entity);
            if !keep
                && let Some(overrides) = overrides.as_deref_mut()
                && overrides.get(entity) == Some(output)
            {
                overrides.remove(entity);
            }
            keep
        });
    }
}

/// The shared target set of `morphs`, built for its first entity.
fn shared_target_set(
    sets: &mut HashMap<usize, Weak<MorphTargetSet>>,
    morphs: &Arc<MorphTargetData>,
) -> Arc<MorphTargetSet> {
    let key = Arc::as_ptr(morphs) as usize;
    if let Some(set) = sets.get(&key).and_then(Weak::upgrade) {
        return set;
    }
    let source: Arc<dyn MorphTargetSource> = Arc::<MorphTargetData>::clone(morphs);
    let set = Arc::new(MorphTargetSet::new(source));
    sets.insert(key, Arc::downgrade(&set));
    set
}

/// Resolve the weight each target ends up rendering with.
///
/// Animation lays down its evaluated weights first and the scripted layer
/// overrides them by name, so a script that poses a target keeps that pose for
/// as long as it holds the entry. Names neither list shares with the asset have
/// nothing to displace and drop out here.
pub(super) fn resolve_target_weights(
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

/// The targets that render, in target order: every finite resolved weight
/// above `f32::EPSILON`. Empty, so the base mesh draws, when none is or when
/// an active target lacks a delta for some vertex.
pub(super) fn active_target_weights(targets: &MorphTargetSet, resolved: &[Option<f32>]) -> Vec<MorphWeight> {
    let mut active = Vec::new();
    for (index, weight) in resolved.iter().enumerate() {
        let Some(weight) = *weight else {
            continue;
        };
        if !weight.is_finite() || weight.abs() <= f32::EPSILON {
            continue;
        }
        if !targets.is_complete(index) {
            return Vec::new();
        }
        active.push(MorphWeight {
            target: index as u32,
            weight,
        });
    }
    active
}

/// Report scripted weights the mesh has no target for.
///
/// The FFI rejects unknown names once the morph asset is loaded, so what
/// reaches here is a name that was buffered before the asset resolved, or one
/// left behind when the mesh was reimported without it. Either way it silently
/// renders as nothing, which is worth saying once per change.
fn warn_unknown_scripted_targets(morphs: &MorphTargetData, scripted_weights: &[(String, f32)]) {
    for (target_name, _) in scripted_weights {
        if !morphs.targets.iter().any(|target| target.name == *target_name) {
            tracing::warn!(
                target_name = target_name.as_str(),
                "scripted morph weight names no target on this mesh; it will not render"
            );
        }
    }
}
