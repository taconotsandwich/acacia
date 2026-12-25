//! Load imported animation artifacts straight into a live `World`.
//!
//! An editor-time world has no built runtime catalog: a fresh project's
//! skeletons, skins, morph targets, clips and graphs exist only as artifacts in
//! its import store. These hydrators read them through a caller-supplied
//! `ArtifactReader`, hand back the ones that do not decode, and set the
//! handles loaded directly.

use std::collections::HashSet;

use acacia_core::AssetState;
use acacia_core::{Asset, AssetId, Resource};
use acacia_ecs::{IncludeInactive, World};
use acacia_loader::{ArtifactReader, AssetError, AssetLoader, AssetServer, Handle, LoadContext};

use crate::clip::AnimationClip3D;
use crate::components::{Animator3D, PoseOutput, SkeletonRef, SkinRef};
use crate::graph::descriptor::AnimationGraph3DLoader;
use crate::morph::{MorphTargetLoader, MorphTargetRef, MorphWeights};
use crate::skeleton::Skeleton3DLoader;
use crate::skinning::{Skin3DLoader, SkinningData};

#[derive(Default)]
struct ImportedAnimationClipCache {
    ids: HashSet<AssetId>,
}

impl Resource for ImportedAnimationClipCache {}

pub fn hydrate_animation_assets(world: &mut World, artifacts: &dyn ArtifactReader) -> usize {
    sync_animation_assets(world, None, artifacts)
}

pub fn refresh_animation_assets(
    world: &mut World,
    changed: &HashSet<AssetId>,
    removed: &HashSet<AssetId>,
    artifacts: &dyn ArtifactReader,
) -> usize {
    let affected: HashSet<AssetId> = changed.union(removed).copied().collect();
    if affected.is_empty() {
        return 0;
    }
    sync_animation_assets(world, Some(&affected), artifacts)
}

fn sync_animation_assets(
    world: &mut World,
    affected: Option<&HashSet<AssetId>>,
    artifacts: &dyn ArtifactReader,
) -> usize {
    let mut loaded = 0;

    let mut skeletons = Vec::new();
    world.for_each_instance::<SkeletonRef>(IncludeInactive, |entity, reference| {
        let id = reference.skeleton.id();
        if should_sync(id, affected) {
            skeletons.push((entity, id));
        }
    });
    for (entity, id) in skeletons {
        let Some(skeleton) = decode_asset(id, &Skeleton3DLoader, artifacts) else {
            if let Some(reference) = world.get_component_mut::<SkeletonRef>(entity) {
                acacia_loader::engine::handle_set_missing(&reference.skeleton);
            }
            if let Some(mut pose) = world.get_component_mut::<PoseOutput>(entity) {
                pose.local_transforms.clear();
            }
            if let Some(mut skinning) = world.get_component_mut::<SkinningData>(entity) {
                skinning.matrices.clear();
            }
            continue;
        };
        let rest_pose = skeleton.rest_pose.clone();
        if let Some(mut reference) = world.get_component_mut::<SkeletonRef>(entity)
            && replace_asset_handle(&mut reference.skeleton, id, skeleton)
        {
            loaded += 1;
        }
        if let Some(mut pose) = world.get_component_mut::<PoseOutput>(entity) {
            pose.local_transforms = rest_pose;
        }
        if let Some(mut skinning) = world.get_component_mut::<SkinningData>(entity) {
            skinning.matrices.clear();
        }
    }

    let mut skins = Vec::new();
    world.for_each_instance::<SkinRef>(IncludeInactive, |entity, reference| {
        let id = reference.skin.id();
        if should_sync(id, affected) {
            skins.push((entity, id));
        }
    });
    for (entity, id) in skins {
        let Some(skin) = decode_asset(id, &Skin3DLoader, artifacts) else {
            if let Some(reference) = world.get_component_mut::<SkinRef>(entity) {
                acacia_loader::engine::handle_set_missing(&reference.skin);
            }
            if let Some(mut skinning) = world.get_component_mut::<SkinningData>(entity) {
                skinning.matrices.clear();
            }
            continue;
        };
        if let Some(mut reference) = world.get_component_mut::<SkinRef>(entity)
            && replace_asset_handle(&mut reference.skin, id, skin)
        {
            loaded += 1;
        }
    }

    let mut morphs = Vec::new();
    world.for_each_instance::<MorphTargetRef>(IncludeInactive, |entity, reference| {
        let id = reference.morphs.id();
        if should_sync(id, affected) {
            morphs.push((entity, id));
        }
    });
    for (entity, id) in morphs {
        let Some(morph) = decode_asset(id, &MorphTargetLoader, artifacts) else {
            if let Some(reference) = world.get_component_mut::<MorphTargetRef>(entity) {
                acacia_loader::engine::handle_set_missing(&reference.morphs);
            }
            if let Some(mut weights) = world.get_component_mut::<MorphWeights>(entity) {
                weights.weights.clear();
            }
            continue;
        };
        if let Some(mut reference) = world.get_component_mut::<MorphTargetRef>(entity)
            && replace_asset_handle(&mut reference.morphs, id, morph)
        {
            loaded += 1;
        }
    }

    let mut clip_ids = HashSet::new();

    let mut graphs = Vec::new();
    world.for_each_instance::<Animator3D>(IncludeInactive, |entity, animator| {
        let id = animator.graph_instance.graph_id();
        if should_sync(id, affected) {
            graphs.push((entity, id));
        }
    });
    for (entity, id) in graphs {
        let Some(graph) = decode_asset(id, &AnimationGraph3DLoader, artifacts) else {
            if let Some(mut animator) = world.get_component_mut::<Animator3D>(entity) {
                acacia_loader::engine::handle_set_missing(&animator.graph_instance.graph);
                if affected.is_some() {
                    animator.graph_instance.state.clear();
                    animator.graph_instance.runtime.clear();
                }
            }
            if affected.is_some()
                && let Some(mut weights) = world.get_component_mut::<MorphWeights>(entity)
            {
                weights.weights.clear();
            }
            continue;
        };
        clip_ids.extend(graph.clip_references.iter().copied());
        if let Some(mut animator) = world.get_component_mut::<Animator3D>(entity) {
            let mut handle = animator.graph_instance.graph.clone();
            if replace_asset_handle(&mut handle, id, graph.clone()) {
                loaded += 1;
            }
            let synced_graph = handle.get().expect("replaced animation graph handle should be loaded");
            animator.set_graph_handle(handle);
            if affected.is_some() {
                animator.reset_graph_state();
            }
            animator.sync_to_graph(&synced_graph);
        }
        if affected.is_some()
            && let Some(mut weights) = world.get_component_mut::<MorphWeights>(entity)
        {
            weights.weights.clear();
        }
    }

    let mut referenced_clip_ids = HashSet::new();
    world.for_each_instance::<Animator3D>(IncludeInactive, |_, animator| {
        if let Some(graph) = animator.graph_instance.graph.get() {
            referenced_clip_ids.extend(graph.clip_references.iter().copied());
        }
    });
    if let Some(affected) = affected {
        clip_ids.extend(referenced_clip_ids.iter().copied().filter(|id| affected.contains(id)));
    } else {
        clip_ids.extend(referenced_clip_ids.iter().copied());
    }

    let mut seeded_clips = world
        .remove_resource::<ImportedAnimationClipCache>()
        .unwrap_or_default();
    let Some(server) = world.get_resource::<AssetServer>() else {
        world.insert_resource(seeded_clips);
        return loaded;
    };
    let stale: Vec<AssetId> = seeded_clips.ids.difference(&referenced_clip_ids).copied().collect();
    for id in stale {
        server.release(id);
        seeded_clips.ids.remove(&id);
    }
    for id in clip_ids {
        let Some(bytes) = artifacts.read(id) else {
            if seeded_clips.ids.contains(&id) {
                server.release(id);
            } else if server.get_handle::<AnimationClip3D>(id).is_none() {
                seeded_clips.ids.insert(id);
            }
            continue;
        };
        let was_seeded = seeded_clips.ids.contains(&id);
        let handle = match server.get_handle::<AnimationClip3D>(id) {
            Some(existing) => {
                if was_seeded {
                    server.release(id);
                    seeded_clips.ids.insert(id);
                    server.load_from_bytes::<AnimationClip3D>(id, &bytes)
                } else if existing.state() == AssetState::Loaded {
                    if let Err(error) = server.perform_reload(id, &bytes) {
                        report_undecodable(artifacts, id, &error);
                        continue;
                    }
                    existing
                } else {
                    continue;
                }
            }
            _ => {
                seeded_clips.ids.insert(id);
                server.load_from_bytes::<AnimationClip3D>(id, &bytes)
            }
        };
        if handle.state() == AssetState::Loaded {
            loaded += 1;
        } else if let Some(error) = acacia_loader::engine::handle_error(&handle) {
            report_undecodable(artifacts, id, &error);
        }
    }

    drop(server);
    world.insert_resource(seeded_clips);

    loaded
}

fn should_sync(id: AssetId, affected: Option<&HashSet<AssetId>>) -> bool {
    id != AssetId::NIL && affected.is_none_or(|affected| affected.contains(&id))
}

fn decode_asset<L: AssetLoader>(id: AssetId, loader: &L, artifacts: &dyn ArtifactReader) -> Option<L::Asset> {
    let bytes = artifacts.read(id)?;
    let mut context = LoadContext::new(id);
    match loader.load(&bytes, &mut context) {
        Ok(asset) => Some(asset),
        Err(error) => {
            tracing::debug!(asset = %id, %error, "editor viewport: animation asset decode failed");
            artifacts.undecodable(id, error.to_string());
            None
        }
    }
}

/// Hand a clip the server failed to load back to `artifacts` when its bytes
/// do not decode.
fn report_undecodable(artifacts: &dyn ArtifactReader, id: AssetId, error: &AssetError) {
    if matches!(error, AssetError::Deserialize(_)) {
        artifacts.undecodable(id, error.to_string());
    }
}

fn replace_asset_handle<T: Asset + Clone>(handle: &mut Handle<T>, id: AssetId, asset: T) -> bool {
    if handle.id() == id && acacia_loader::engine::handle_reload_with(handle, asset.clone()) {
        return true;
    }
    let replacement = Handle::new(id);
    acacia_loader::engine::handle_set_loading(&replacement);
    let loaded = acacia_loader::engine::handle_set_loaded(&replacement, asset);
    *handle = replacement;
    loaded
}

#[cfg(test)]
#[path = "tests/hydrate/mod.rs"]
mod tests;
