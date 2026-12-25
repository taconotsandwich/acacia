use super::*;
use crate::clip::AnimationClip3DLoader;
use crate::graph::descriptor::encode_clip_graph_descriptor;
use crate::graph::parameter::ParameterLayout;
use crate::morph::{MorphTarget, MorphTargetData};
use crate::skeleton::{BoneTransform, Skeleton3D};
use crate::skinning::Skin3D;
use acacia_binary::{BinaryError, typed_payload};
use acacia_core::{SkinInfluence, SkinInfluences};
use glam::Mat4;
use serde::Serialize;
use std::cell::RefCell;
use std::collections::HashMap;

/// An `ArtifactReader` over a closure, recording the ids it hears do not
/// decode.
struct Artifacts<F> {
    read: F,
    undecodable: RefCell<Vec<AssetId>>,
}

impl<F: Fn(AssetId) -> Option<Vec<u8>>> Artifacts<F> {
    fn new(read: F) -> Self {
        Self {
            read,
            undecodable: RefCell::new(Vec::new()),
        }
    }

    fn undecodable(&self) -> Vec<AssetId> {
        self.undecodable.borrow().clone()
    }
}

impl<F: Fn(AssetId) -> Option<Vec<u8>>> ArtifactReader for Artifacts<F> {
    fn read(&self, id: AssetId) -> Option<Vec<u8>> {
        (self.read)(id)
    }

    fn undecodable(&self, id: AssetId, message: String) {
        assert!(!message.is_empty(), "an undecodable artifact names its error");
        self.undecodable.borrow_mut().push(id);
    }
}

/// Bake an animation asset as the importers do: the typed payload envelope
/// under the asset's declared type name, which the loaders here decode.
fn encode<T: Asset + Serialize>(value: &T) -> Result<Vec<u8>, BinaryError> {
    typed_payload::encode(T::TYPE_NAME, value)
}

fn skeleton(names: &[&str]) -> Skeleton3D {
    Skeleton3D::new(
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
    let skin = Skin3D {
        skeleton_id,
        influences: SkinInfluences::new(vec![1], vec![SkinInfluence::default()]).unwrap(),
        bind_correction: Vec::new(),
    };
    let morph = MorphTargetData {
        vertex_count: 1,
        targets: vec![MorphTarget {
            name: "Smile".to_string(),
            default_weight: 0.0,
            position_deltas: vec![[0.0, 0.0, 0.0]],
            normal_deltas: vec![[0.0, 0.0, 0.0]],
        }],
    };
    let first_clip = AnimationClip3D::new(skeleton_id, 1.0, 30.0);
    let cache = RefCell::new(HashMap::from([
        (skeleton_id, encode(&first_skeleton).unwrap()),
        (skin_id, encode(&skin).unwrap()),
        (morph_id, encode(&morph).unwrap()),
        (clip_id, encode(&first_clip).unwrap()),
        (graph_id, encode_clip_graph_descriptor(skeleton_id, clip_id)),
    ]));

    let mut server = AssetServer::new();
    server.register_loader(AnimationClip3DLoader);
    let runtime_clip_id = AssetId::new();
    let runtime_clip = AnimationClip3D::new(skeleton_id, 3.0, 30.0);
    assert_eq!(
        server
            .load_from_bytes::<AnimationClip3D>(runtime_clip_id, &encode(&runtime_clip).unwrap())
            .state(),
        AssetState::Loaded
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
    world.add_component(controller, SkinningData { matrices: Vec::new() });
    world.add_component(controller, Animator3D::new(graph_id, 0, &ParameterLayout::default()));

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

    hydrate_animation_assets(&mut world, &Artifacts::new(|id| cache.borrow().get(&id).cloned()));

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
    assert!(
        world
            .get_component::<Animator3D>(controller)
            .unwrap()
            .graph_instance
            .graph
            .get()
            .is_some()
    );
    assert!(
        world
            .get_resource::<AssetServer>()
            .unwrap()
            .get_handle::<AnimationClip3D>(clip_id)
            .unwrap()
            .get()
            .is_some()
    );
    assert!(world.get_component::<SkinRef>(mesh).unwrap().skin.get().is_some());
    assert!(
        world
            .get_component::<MorphTargetRef>(mesh)
            .unwrap()
            .morphs
            .get()
            .is_some()
    );

    world
        .get_component_mut::<PoseOutput>(controller)
        .unwrap()
        .local_transforms
        .clear();
    let mut animator = world.get_component_mut::<Animator3D>(controller).unwrap();
    animator.graph_instance.state.fill(7);
    let state_before_unrelated_refresh = animator.graph_instance.state.clone();
    refresh_animation_assets(
        &mut world,
        &HashSet::from([AssetId::new()]),
        &HashSet::new(),
        &Artifacts::new(|id| cache.borrow().get(&id).cloned()),
    );
    assert!(
        world
            .get_component::<PoseOutput>(controller)
            .unwrap()
            .local_transforms
            .is_empty()
    );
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
        .insert(skeleton_id, encode(&second_skeleton).unwrap());
    cache.borrow_mut().insert(clip_id, encode(&second_clip).unwrap());

    refresh_animation_assets(
        &mut world,
        &HashSet::from([skeleton_id, clip_id, graph_id]),
        &HashSet::new(),
        &Artifacts::new(|id| cache.borrow().get(&id).cloned()),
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
    assert!(
        world
            .get_component::<Animator3D>(controller)
            .unwrap()
            .graph_instance
            .state
            .iter()
            .all(|byte| *byte == 0)
    );

    let replacement_clip_id = AssetId::new();
    let replacement_clip = AnimationClip3D::new(skeleton_id, 4.0, 30.0);
    cache
        .borrow_mut()
        .insert(replacement_clip_id, encode(&replacement_clip).unwrap());
    cache
        .borrow_mut()
        .insert(graph_id, encode_clip_graph_descriptor(skeleton_id, replacement_clip_id));
    refresh_animation_assets(
        &mut world,
        &HashSet::from([graph_id]),
        &HashSet::new(),
        &Artifacts::new(|id| cache.borrow().get(&id).cloned()),
    );
    {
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
            world.get_resource::<ImportedAnimationClipCache>().unwrap().ids,
            HashSet::from([replacement_clip_id])
        );
    }

    world.get_component_mut::<SkinningData>(mesh).unwrap().matrices = vec![Mat4::IDENTITY];
    world.get_component_mut::<MorphWeights>(mesh).unwrap().weights = vec![("Smile".to_string(), 1.0)];
    cache.borrow_mut().remove(&skin_id);
    cache.borrow_mut().remove(&morph_id);
    refresh_animation_assets(
        &mut world,
        &HashSet::new(),
        &HashSet::from([skin_id, morph_id]),
        &Artifacts::new(|id| cache.borrow().get(&id).cloned()),
    );
    assert!(world.get_component::<SkinningData>(mesh).unwrap().matrices.is_empty());
    assert!(world.get_component::<MorphWeights>(mesh).unwrap().weights.is_empty());
    assert_eq!(
        world.get_component::<SkinRef>(mesh).unwrap().skin.state(),
        AssetState::Missing
    );
    assert_eq!(
        world.get_component::<MorphTargetRef>(mesh).unwrap().morphs.state(),
        AssetState::Missing
    );

    assert!(world.despawn(controller));
    hydrate_animation_assets(&mut world, &Artifacts::new(|id| cache.borrow().get(&id).cloned()));
    let server = world.get_resource::<AssetServer>().unwrap();
    assert!(server.get_handle::<AnimationClip3D>(clip_id).is_none());
    assert!(server.get_handle::<AnimationClip3D>(replacement_clip_id).is_none());
    assert!(server.get_handle::<AnimationClip3D>(runtime_clip_id).is_some());
    assert!(
        world
            .get_resource::<ImportedAnimationClipCache>()
            .unwrap()
            .ids
            .is_empty()
    );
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
    world.add_component(controller, Animator3D::new(graph_id, 0, &ParameterLayout::default()));

    let artifacts = Artifacts::new(|id| cache.borrow().get(&id).cloned());
    hydrate_animation_assets(&mut world, &artifacts);
    assert_eq!(
        artifacts.undecodable(),
        [clip_id],
        "a clip that does not decode is handed back"
    );
    assert_eq!(
        world
            .get_resource::<AssetServer>()
            .unwrap()
            .get_handle::<AnimationClip3D>(clip_id)
            .unwrap()
            .state(),
        AssetState::Failed
    );
    assert!(
        world
            .get_resource::<ImportedAnimationClipCache>()
            .unwrap()
            .ids
            .contains(&clip_id)
    );

    cache.borrow_mut().insert(clip_id, encode(&valid_clip).unwrap());
    hydrate_animation_assets(&mut world, &Artifacts::new(|id| cache.borrow().get(&id).cloned()));
    assert_eq!(
        world
            .get_resource::<AssetServer>()
            .unwrap()
            .get_handle::<AnimationClip3D>(clip_id)
            .unwrap()
            .state(),
        AssetState::Loaded
    );

    cache.borrow_mut().remove(&clip_id);
    refresh_animation_assets(
        &mut world,
        &HashSet::new(),
        &HashSet::from([clip_id]),
        &Artifacts::new(|id| cache.borrow().get(&id).cloned()),
    );
    assert!(
        world
            .get_resource::<AssetServer>()
            .unwrap()
            .get_handle::<AnimationClip3D>(clip_id)
            .is_none()
    );
    assert!(
        world
            .get_resource::<ImportedAnimationClipCache>()
            .unwrap()
            .ids
            .contains(&clip_id)
    );

    cache.borrow_mut().insert(clip_id, encode(&valid_clip).unwrap());
    refresh_animation_assets(
        &mut world,
        &HashSet::from([clip_id]),
        &HashSet::new(),
        &Artifacts::new(|id| cache.borrow().get(&id).cloned()),
    );
    assert_eq!(
        world
            .get_resource::<AssetServer>()
            .unwrap()
            .get_handle::<AnimationClip3D>(clip_id)
            .unwrap()
            .state(),
        AssetState::Loaded
    );
}

#[test]
fn direct_cache_does_not_seize_a_failed_external_clip_handle() {
    let skeleton_id = AssetId::new();
    let clip_id = AssetId::new();
    let graph_id = AssetId::new();
    let cache = HashMap::from([
        (clip_id, encode(&AnimationClip3D::new(skeleton_id, 2.0, 30.0)).unwrap()),
        (graph_id, encode_clip_graph_descriptor(skeleton_id, clip_id)),
    ]);

    let mut server = AssetServer::new();
    server.register_loader(AnimationClip3DLoader);
    assert_eq!(
        server
            .load_from_bytes::<AnimationClip3D>(clip_id, b"invalid external clip")
            .state(),
        AssetState::Failed
    );
    let mut world = World::new();
    world.insert_resource(server);
    world.register_component::<Animator3D>("Animator3D");
    let controller = world.spawn();
    world.add_component(controller, Animator3D::new(graph_id, 0, &ParameterLayout::default()));

    hydrate_animation_assets(&mut world, &Artifacts::new(|id| cache.get(&id).cloned()));

    assert_eq!(
        world
            .get_resource::<AssetServer>()
            .unwrap()
            .get_handle::<AnimationClip3D>(clip_id)
            .unwrap()
            .state(),
        AssetState::Failed
    );
    assert!(
        !world
            .get_resource::<ImportedAnimationClipCache>()
            .unwrap()
            .ids
            .contains(&clip_id)
    );
}

#[test]
fn a_skeleton_that_does_not_decode_is_handed_back_and_stays_unloaded() {
    let skeleton_id = AssetId::new();
    let mut world = World::new();
    world.register_component::<SkeletonRef>("SkeletonRef");
    world.register_component::<PoseOutput>("PoseOutput");
    world.register_component::<SkinningData>("SkinningData");
    world.register_component::<Animator3D>("Animator3D");
    world.register_component::<SkinRef>("SkinRef");
    world.register_component::<MorphTargetRef>("MorphTargetRef");
    world.register_component::<MorphWeights>("MorphWeights");
    let entity = world.spawn();
    world.add_component(
        entity,
        SkeletonRef {
            skeleton: Handle::new(skeleton_id),
        },
    );
    let artifacts = Artifacts::new(|id| (id == skeleton_id).then(|| b"written by an older engine".to_vec()));

    assert_eq!(hydrate_animation_assets(&mut world, &artifacts), 0);

    assert_eq!(artifacts.undecodable(), [skeleton_id]);
    assert!(
        world
            .get_component::<SkeletonRef>(entity)
            .unwrap()
            .skeleton
            .get()
            .is_none()
    );
}
