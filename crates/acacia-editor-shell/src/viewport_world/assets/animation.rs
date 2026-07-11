use std::collections::HashSet;

use acacia_animation::clip::AnimationClip3D;
use acacia_animation::components::{Animator3D, PoseOutput, SkeletonRef, SkinRef};
use acacia_animation::graph::descriptor::AnimationGraphLoader;
use acacia_animation::morph::{MorphTargetLoader, MorphTargetRef, MorphWeights};
use acacia_animation::skeleton::SkeletonLoader;
use acacia_animation::skinning::{SkinLoader, SkinningData};
use acacia_core::{Asset, AssetId, Entity, Resource};
use acacia_ecs::World;
use acacia_loader::{AssetLoader, AssetServer, Handle, HandleState, LoadContext};

#[derive(Default)]
struct ImportedAnimationClipCache {
    ids: HashSet<AssetId>,
}

impl Resource for ImportedAnimationClipCache {}

pub fn hydrate_animation_assets(
    world: &mut World,
    resolve: impl Fn(AssetId) -> Option<Vec<u8>>,
) -> usize {
    sync_animation_assets(world, None, &resolve)
}

pub fn refresh_animation_assets(
    world: &mut World,
    changed: &HashSet<AssetId>,
    removed: &HashSet<AssetId>,
    resolve: impl Fn(AssetId) -> Option<Vec<u8>>,
) -> usize {
    let affected: HashSet<AssetId> = changed.union(removed).copied().collect();
    if affected.is_empty() {
        return 0;
    }
    sync_animation_assets(world, Some(&affected), &resolve)
}

fn sync_animation_assets(
    world: &mut World,
    affected: Option<&HashSet<AssetId>>,
    resolve: &impl Fn(AssetId) -> Option<Vec<u8>>,
) -> usize {
    let mut loaded = 0;

    let skeletons: Vec<(Entity, AssetId)> = world
        .iter_all_instances::<SkeletonRef>()
        .iter()
        .map(|(entity, reference)| (*entity, reference.skeleton.id()))
        .filter(|(_, id)| should_sync(*id, affected))
        .collect();
    for (entity, id) in skeletons {
        let Some(skeleton) = decode_asset(id, &SkeletonLoader, resolve) else {
            if let Some(reference) = world.get_component_mut::<SkeletonRef>(entity) {
                reference.skeleton.set_missing();
            }
            if let Some(pose) = world.get_component_mut::<PoseOutput>(entity) {
                pose.local_transforms.clear();
            }
            if let Some(skinning) = world.get_component_mut::<SkinningData>(entity) {
                skinning.matrices.clear();
            }
            continue;
        };
        let rest_pose = skeleton.rest_pose.clone();
        if let Some(reference) = world.get_component_mut::<SkeletonRef>(entity) {
            if replace_asset_handle(&mut reference.skeleton, id, skeleton) {
                loaded += 1;
            }
        }
        if let Some(pose) = world.get_component_mut::<PoseOutput>(entity) {
            pose.local_transforms = rest_pose;
        }
        if let Some(skinning) = world.get_component_mut::<SkinningData>(entity) {
            skinning.matrices.clear();
        }
    }

    let skins: Vec<(Entity, AssetId)> = world
        .iter_all_instances::<SkinRef>()
        .iter()
        .map(|(entity, reference)| (*entity, reference.skin.id()))
        .filter(|(_, id)| should_sync(*id, affected))
        .collect();
    for (entity, id) in skins {
        let Some(skin) = decode_asset(id, &SkinLoader, resolve) else {
            if let Some(reference) = world.get_component_mut::<SkinRef>(entity) {
                reference.skin.set_missing();
            }
            if let Some(skinning) = world.get_component_mut::<SkinningData>(entity) {
                skinning.matrices.clear();
            }
            continue;
        };
        if let Some(reference) = world.get_component_mut::<SkinRef>(entity) {
            if replace_asset_handle(&mut reference.skin, id, skin) {
                loaded += 1;
            }
        }
    }

    let morphs: Vec<(Entity, AssetId)> = world
        .iter_all_instances::<MorphTargetRef>()
        .iter()
        .map(|(entity, reference)| (*entity, reference.morphs.id()))
        .filter(|(_, id)| should_sync(*id, affected))
        .collect();
    for (entity, id) in morphs {
        let Some(morph) = decode_asset(id, &MorphTargetLoader, resolve) else {
            if let Some(reference) = world.get_component_mut::<MorphTargetRef>(entity) {
                reference.morphs.set_missing();
            }
            if let Some(weights) = world.get_component_mut::<MorphWeights>(entity) {
                weights.weights.clear();
            }
            continue;
        };
        if let Some(reference) = world.get_component_mut::<MorphTargetRef>(entity) {
            if replace_asset_handle(&mut reference.morphs, id, morph) {
                loaded += 1;
            }
        }
    }

    let mut clip_ids = HashSet::new();

    let graphs: Vec<(Entity, AssetId)> = world
        .iter_all_instances::<Animator3D>()
        .iter()
        .map(|(entity, animator)| (*entity, animator.graph_instance.graph_id()))
        .filter(|(_, id)| should_sync(*id, affected))
        .collect();
    for (entity, id) in graphs {
        let Some(graph) = decode_asset(id, &AnimationGraphLoader, resolve) else {
            if let Some(animator) = world.get_component_mut::<Animator3D>(entity) {
                animator.graph_instance.graph.set_missing();
                if affected.is_some() {
                    animator.graph_instance.state.clear();
                    animator.graph_instance.runtime.clear();
                }
            }
            if affected.is_some() {
                if let Some(weights) = world.get_component_mut::<MorphWeights>(entity) {
                    weights.weights.clear();
                }
            }
            continue;
        };
        clip_ids.extend(graph.clip_references.iter().copied());
        if let Some(animator) = world.get_component_mut::<Animator3D>(entity) {
            let mut handle = animator.graph_instance.graph.clone();
            if replace_asset_handle(&mut handle, id, graph.clone()) {
                loaded += 1;
            }
            animator.set_graph_handle(handle);
            if affected.is_some() {
                animator.graph_instance.state.clear();
                animator.graph_instance.runtime.clear();
            }
            animator.sync_to_graph(&graph);
        }
        if affected.is_some() {
            if let Some(weights) = world.get_component_mut::<MorphWeights>(entity) {
                weights.weights.clear();
            }
        }
    }

    let mut referenced_clip_ids = HashSet::new();
    for (_, animator) in world.iter_all_instances::<Animator3D>() {
        let Some(graph) = animator.graph_instance.graph.get() else {
            continue;
        };
        referenced_clip_ids.extend(graph.clip_references.iter().copied());
    }
    if let Some(affected) = affected {
        clip_ids.extend(
            referenced_clip_ids
                .iter()
                .copied()
                .filter(|id| affected.contains(id)),
        );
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
    let stale: Vec<AssetId> = seeded_clips
        .ids
        .difference(&referenced_clip_ids)
        .copied()
        .collect();
    for id in stale {
        server.release(id);
        seeded_clips.ids.remove(&id);
    }
    for id in clip_ids {
        let Some(bytes) = resolve(id) else {
            if seeded_clips.ids.contains(&id) {
                server.release(id);
            } else if server.get_handle::<AnimationClip3D>(id).is_none() {
                seeded_clips.ids.insert(id);
            }
            continue;
        };
        let was_seeded = seeded_clips.ids.contains(&id);
        let handle = if let Some(existing) = server.get_handle::<AnimationClip3D>(id) {
            if was_seeded {
                server.release(id);
                seeded_clips.ids.insert(id);
                server.load_from_bytes::<AnimationClip3D>(id, &bytes)
            } else if existing.state() == HandleState::Loaded {
                if server.perform_reload(id, &bytes).is_err() {
                    continue;
                }
                existing
            } else {
                continue;
            }
        } else {
            seeded_clips.ids.insert(id);
            server.load_from_bytes::<AnimationClip3D>(id, &bytes)
        };
        if handle.state() == HandleState::Loaded {
            loaded += 1;
        }
    }

    world.insert_resource(seeded_clips);

    loaded
}

fn should_sync(id: AssetId, affected: Option<&HashSet<AssetId>>) -> bool {
    id != AssetId::NIL && affected.map_or(true, |affected| affected.contains(&id))
}

fn decode_asset<L: AssetLoader>(
    id: AssetId,
    loader: &L,
    resolve: &impl Fn(AssetId) -> Option<Vec<u8>>,
) -> Option<L::Asset> {
    let bytes = resolve(id)?;
    let mut context = LoadContext::new(id);
    match loader.load(&bytes, &mut context) {
        Ok(asset) => Some(asset),
        Err(error) => {
            tracing::debug!(asset = %id, %error, "editor viewport: animation asset decode failed");
            None
        }
    }
}

fn replace_asset_handle<T: Asset + Clone>(handle: &mut Handle<T>, id: AssetId, asset: T) -> bool {
    if handle.id() == id && handle.reload_with(asset.clone()) {
        return true;
    }
    let replacement = Handle::new(id);
    replacement.set_loading();
    let loaded = replacement.set_loaded(asset);
    *handle = replacement;
    loaded
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_animation::clip::AnimationClip3DLoader;
    use acacia_animation::graph::descriptor::encode_clip_graph_descriptor;
    use acacia_animation::graph::parameter::ParameterLayout;
    use acacia_animation::morph::{MorphTarget, MorphTargetData};
    use acacia_animation::skeleton::{BoneTransform, Skeleton};
    use acacia_animation::skinning::{Skin, SkinInfluence};
    use glam::Mat4;
    use std::cell::RefCell;
    use std::collections::HashMap;

    fn skeleton(names: &[&str]) -> Skeleton {
        Skeleton::new(
            names.iter().map(|name| (*name).to_string()).collect(),
            (0..names.len())
                .map(|index| if index == 0 { -1 } else { (index - 1) as i16 })
                .collect(),
            vec![BoneTransform::IDENTITY; names.len()],
            vec![Mat4::IDENTITY; names.len()],
        )
    }

    #[test]
    fn hydrates_and_reloads_imported_animation_assets_without_a_catalog() {
        let skeleton_id = AssetId::new();
        let skin_id = AssetId::new();
        let morph_id = AssetId::new();
        let clip_id = AssetId::new();
        let graph_id = AssetId::new();

        let first_skeleton = skeleton(&["root"]);
        let skin = Skin {
            skeleton_id,
            influences: vec![SkinInfluence::default()],
        };
        let morph = MorphTargetData {
            vertex_count: 1,
            targets: vec![MorphTarget {
                name: "Smile".to_string(),
                position_deltas: vec![[0.0, 0.0, 0.0]],
                normal_deltas: vec![[0.0, 0.0, 0.0]],
            }],
        };
        let first_clip = AnimationClip3D::new(skeleton_id, 1.0, 30.0);
        let cache = RefCell::new(HashMap::from([
            (skeleton_id, bincode::serialize(&first_skeleton).unwrap()),
            (skin_id, bincode::serialize(&skin).unwrap()),
            (morph_id, bincode::serialize(&morph).unwrap()),
            (clip_id, bincode::serialize(&first_clip).unwrap()),
            (graph_id, encode_clip_graph_descriptor(skeleton_id, clip_id)),
        ]));

        let mut server = AssetServer::new();
        server.register_loader(AnimationClip3DLoader);
        let runtime_clip_id = AssetId::new();
        let runtime_clip = AnimationClip3D::new(skeleton_id, 3.0, 30.0);
        assert_eq!(
            server
                .load_from_bytes::<AnimationClip3D>(
                    runtime_clip_id,
                    &bincode::serialize(&runtime_clip).unwrap(),
                )
                .state(),
            HandleState::Loaded
        );
        let mut world = World::new();
        world.insert_resource(server);
        world.register_component::<SkeletonRef>("SkeletonRef");
        world.register_component::<PoseOutput>("PoseOutput");
        world.register_component::<SkinningData>("SkinningData");
        world.register_component::<Animator3D>("Animator3D");
        world.register_component::<SkinRef>("SkinRef");
        world.register_component::<MorphTargetRef>("MorphTargetRef");
        world.register_component::<MorphWeights>("MorphWeights");

        let controller = world.spawn();
        world.add_component(
            controller,
            SkeletonRef {
                skeleton: Handle::new(skeleton_id),
            },
        );
        world.add_component(controller, PoseOutput::new(0));
        world.add_component(
            controller,
            SkinningData {
                matrices: Vec::new(),
            },
        );
        world.add_component(
            controller,
            Animator3D::new(graph_id, 0, &ParameterLayout::default()),
        );

        let mesh = world.spawn();
        world.add_component(
            mesh,
            SkinRef {
                skin: Handle::new(skin_id),
            },
        );
        world.add_component(
            mesh,
            MorphTargetRef {
                morphs: Handle::new(morph_id),
            },
        );
        world.add_component(
            mesh,
            SkinningData {
                matrices: vec![Mat4::IDENTITY],
            },
        );
        world.add_component(
            mesh,
            MorphWeights {
                weights: vec![("Smile".to_string(), 1.0)],
            },
        );

        hydrate_animation_assets(&mut world, |id| cache.borrow().get(&id).cloned());

        assert_eq!(
            world
                .get_component::<SkeletonRef>(controller)
                .unwrap()
                .skeleton
                .get()
                .unwrap()
                .bone_count,
            1
        );
        assert_eq!(
            world
                .get_component::<PoseOutput>(controller)
                .unwrap()
                .local_transforms
                .len(),
            1
        );
        assert!(world
            .get_component::<Animator3D>(controller)
            .unwrap()
            .graph_instance
            .graph
            .get()
            .is_some());
        assert!(world
            .get_resource::<AssetServer>()
            .unwrap()
            .get_handle::<AnimationClip3D>(clip_id)
            .unwrap()
            .get()
            .is_some());
        assert!(world
            .get_component::<SkinRef>(mesh)
            .unwrap()
            .skin
            .get()
            .is_some());
        assert!(world
            .get_component::<MorphTargetRef>(mesh)
            .unwrap()
            .morphs
            .get()
            .is_some());

        world
            .get_component_mut::<PoseOutput>(controller)
            .unwrap()
            .local_transforms
            .clear();
        let animator = world.get_component_mut::<Animator3D>(controller).unwrap();
        animator.graph_instance.state.fill(7);
        let state_before_unrelated_refresh = animator.graph_instance.state.clone();
        refresh_animation_assets(
            &mut world,
            &HashSet::from([AssetId::new()]),
            &HashSet::new(),
            |id| cache.borrow().get(&id).cloned(),
        );
        assert!(world
            .get_component::<PoseOutput>(controller)
            .unwrap()
            .local_transforms
            .is_empty());
        assert_eq!(
            world
                .get_component::<Animator3D>(controller)
                .unwrap()
                .graph_instance
                .state,
            state_before_unrelated_refresh
        );

        let second_skeleton = skeleton(&["root", "child"]);
        let second_clip = AnimationClip3D::new(skeleton_id, 2.0, 30.0);
        cache
            .borrow_mut()
            .insert(skeleton_id, bincode::serialize(&second_skeleton).unwrap());
        cache
            .borrow_mut()
            .insert(clip_id, bincode::serialize(&second_clip).unwrap());

        refresh_animation_assets(
            &mut world,
            &HashSet::from([skeleton_id, clip_id, graph_id]),
            &HashSet::new(),
            |id| cache.borrow().get(&id).cloned(),
        );

        assert_eq!(
            world
                .get_component::<PoseOutput>(controller)
                .unwrap()
                .local_transforms
                .len(),
            2
        );
        assert_eq!(
            world
                .get_resource::<AssetServer>()
                .unwrap()
                .get_handle::<AnimationClip3D>(clip_id)
                .unwrap()
                .get()
                .unwrap()
                .duration,
            2.0
        );
        assert!(world
            .get_component::<Animator3D>(controller)
            .unwrap()
            .graph_instance
            .state
            .iter()
            .all(|byte| *byte == 0));

        let replacement_clip_id = AssetId::new();
        let replacement_clip = AnimationClip3D::new(skeleton_id, 4.0, 30.0);
        cache.borrow_mut().insert(
            replacement_clip_id,
            bincode::serialize(&replacement_clip).unwrap(),
        );
        cache.borrow_mut().insert(
            graph_id,
            encode_clip_graph_descriptor(skeleton_id, replacement_clip_id),
        );
        refresh_animation_assets(
            &mut world,
            &HashSet::from([graph_id]),
            &HashSet::new(),
            |id| cache.borrow().get(&id).cloned(),
        );
        let server = world.get_resource::<AssetServer>().unwrap();
        assert!(server.get_handle::<AnimationClip3D>(clip_id).is_none());
        assert_eq!(
            server
                .get_handle::<AnimationClip3D>(replacement_clip_id)
                .unwrap()
                .get()
                .unwrap()
                .duration,
            4.0
        );
        assert_eq!(
            world
                .get_resource::<ImportedAnimationClipCache>()
                .unwrap()
                .ids,
            HashSet::from([replacement_clip_id])
        );

        world
            .get_component_mut::<SkinningData>(mesh)
            .unwrap()
            .matrices = vec![Mat4::IDENTITY];
        world
            .get_component_mut::<MorphWeights>(mesh)
            .unwrap()
            .weights = vec![("Smile".to_string(), 1.0)];
        cache.borrow_mut().remove(&skin_id);
        cache.borrow_mut().remove(&morph_id);
        refresh_animation_assets(
            &mut world,
            &HashSet::new(),
            &HashSet::from([skin_id, morph_id]),
            |id| cache.borrow().get(&id).cloned(),
        );
        assert!(world
            .get_component::<SkinningData>(mesh)
            .unwrap()
            .matrices
            .is_empty());
        assert!(world
            .get_component::<MorphWeights>(mesh)
            .unwrap()
            .weights
            .is_empty());
        assert_eq!(
            world.get_component::<SkinRef>(mesh).unwrap().skin.state(),
            HandleState::Missing
        );
        assert_eq!(
            world
                .get_component::<MorphTargetRef>(mesh)
                .unwrap()
                .morphs
                .state(),
            HandleState::Missing
        );

        assert!(world.despawn(controller));
        hydrate_animation_assets(&mut world, |id| cache.borrow().get(&id).cloned());
        let server = world.get_resource::<AssetServer>().unwrap();
        assert!(server.get_handle::<AnimationClip3D>(clip_id).is_none());
        assert!(server
            .get_handle::<AnimationClip3D>(replacement_clip_id)
            .is_none());
        assert!(server
            .get_handle::<AnimationClip3D>(runtime_clip_id)
            .is_some());
        assert!(world
            .get_resource::<ImportedAnimationClipCache>()
            .unwrap()
            .ids
            .is_empty());
    }

    #[test]
    fn failed_seeded_clip_recovers_and_referenced_missing_clip_stays_owned() {
        let skeleton_id = AssetId::new();
        let clip_id = AssetId::new();
        let graph_id = AssetId::new();
        let valid_clip = AnimationClip3D::new(skeleton_id, 2.0, 30.0);
        let cache = RefCell::new(HashMap::from([
            (clip_id, b"not an animation clip".to_vec()),
            (graph_id, encode_clip_graph_descriptor(skeleton_id, clip_id)),
        ]));

        let mut server = AssetServer::new();
        server.register_loader(AnimationClip3DLoader);
        let mut world = World::new();
        world.insert_resource(server);
        world.register_component::<Animator3D>("Animator3D");
        let controller = world.spawn();
        world.add_component(
            controller,
            Animator3D::new(graph_id, 0, &ParameterLayout::default()),
        );

        hydrate_animation_assets(&mut world, |id| cache.borrow().get(&id).cloned());
        assert_eq!(
            world
                .get_resource::<AssetServer>()
                .unwrap()
                .get_handle::<AnimationClip3D>(clip_id)
                .unwrap()
                .state(),
            HandleState::Failed
        );
        assert!(world
            .get_resource::<ImportedAnimationClipCache>()
            .unwrap()
            .ids
            .contains(&clip_id));

        cache
            .borrow_mut()
            .insert(clip_id, bincode::serialize(&valid_clip).unwrap());
        hydrate_animation_assets(&mut world, |id| cache.borrow().get(&id).cloned());
        assert_eq!(
            world
                .get_resource::<AssetServer>()
                .unwrap()
                .get_handle::<AnimationClip3D>(clip_id)
                .unwrap()
                .state(),
            HandleState::Loaded
        );

        cache.borrow_mut().remove(&clip_id);
        refresh_animation_assets(
            &mut world,
            &HashSet::new(),
            &HashSet::from([clip_id]),
            |id| cache.borrow().get(&id).cloned(),
        );
        assert!(world
            .get_resource::<AssetServer>()
            .unwrap()
            .get_handle::<AnimationClip3D>(clip_id)
            .is_none());
        assert!(world
            .get_resource::<ImportedAnimationClipCache>()
            .unwrap()
            .ids
            .contains(&clip_id));

        cache
            .borrow_mut()
            .insert(clip_id, bincode::serialize(&valid_clip).unwrap());
        refresh_animation_assets(
            &mut world,
            &HashSet::from([clip_id]),
            &HashSet::new(),
            |id| cache.borrow().get(&id).cloned(),
        );
        assert_eq!(
            world
                .get_resource::<AssetServer>()
                .unwrap()
                .get_handle::<AnimationClip3D>(clip_id)
                .unwrap()
                .state(),
            HandleState::Loaded
        );
    }

    #[test]
    fn direct_cache_does_not_seize_a_failed_external_clip_handle() {
        let skeleton_id = AssetId::new();
        let clip_id = AssetId::new();
        let graph_id = AssetId::new();
        let cache = HashMap::from([
            (
                clip_id,
                bincode::serialize(&AnimationClip3D::new(skeleton_id, 2.0, 30.0)).unwrap(),
            ),
            (graph_id, encode_clip_graph_descriptor(skeleton_id, clip_id)),
        ]);

        let mut server = AssetServer::new();
        server.register_loader(AnimationClip3DLoader);
        assert_eq!(
            server
                .load_from_bytes::<AnimationClip3D>(clip_id, b"invalid external clip")
                .state(),
            HandleState::Failed
        );
        let mut world = World::new();
        world.insert_resource(server);
        world.register_component::<Animator3D>("Animator3D");
        let controller = world.spawn();
        world.add_component(
            controller,
            Animator3D::new(graph_id, 0, &ParameterLayout::default()),
        );

        hydrate_animation_assets(&mut world, |id| cache.get(&id).cloned());

        assert_eq!(
            world
                .get_resource::<AssetServer>()
                .unwrap()
                .get_handle::<AnimationClip3D>(clip_id)
                .unwrap()
                .state(),
            HandleState::Failed
        );
        assert!(!world
            .get_resource::<ImportedAnimationClipCache>()
            .unwrap()
            .ids
            .contains(&clip_id));
    }
}
