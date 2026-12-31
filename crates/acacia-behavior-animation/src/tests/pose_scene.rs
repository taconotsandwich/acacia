//! The pose side of the scene: clips, montages and a graph built from their
//! descriptors, and the `Animator3D` the tasks drive.

#![allow(dead_code, reason = "the unit tests and the integration tests each use a part of it")]

use acacia_animation_core::{
    AnimationNodeId, AnimationParameterDescriptor, AnimationParameterId, AnimationParameterName,
    AnimationSlotDescriptor, AnimationSlotId, LoopMode, ParameterLayout, TagPayload,
};
use acacia_animation3d::components::{PoseOutput, SkeletonRef};
use acacia_animation3d::graph::descriptor::{
    AnimationGraphDescriptor, AnimationNodeDescriptor, AnimationStateDescriptor, encode_animation_graph_descriptor,
};
use acacia_animation3d::graph::node::AnimationGraph3D;
use acacia_animation3d::montage::{BlendParams, Montage3D};
use acacia_animation3d::skinning::SkinningData;
use acacia_animation3d::{AnimationClip3D, Animator3D, BoneTransform};
use acacia_core::playback::{PlaybackEntry, PlaybackHandle, PlaybackOwner, PlaybackResult};
use acacia_core::{Asset, AssetId, Entity};
use acacia_curve::Ease;
use acacia_loader::Handle;
use glam::{Mat4, Quat, Vec3};

use super::assets;
use super::fixture::{FRAME, Scene};
use super::tasks::CHANNEL;

impl Scene {
    /// What `entity`'s pose animator reads of `handle`.
    pub(super) fn pose_result(&self, entity: Entity, handle: PlaybackHandle) -> PlaybackResult {
        self.read(entity, |animator: &Animator3D| animator.query_playback(handle).result)
    }

    /// Every playback a task owns on `entity`'s pose animator, as its
    /// table remembers them.
    pub(super) fn pose_owned(&self, entity: Entity) -> Vec<PlaybackEntry> {
        self.read(entity, |animator: &Animator3D| {
            acacia_animation3d::engine::animator_playbacks(animator)
                .entries()
                .filter(|entry| entry.owner != PlaybackOwner::NONE)
                .collect()
        })
    }

    /// Loads `bytes` as a new asset of `T`, cataloged so references to it
    /// resolve.
    fn load<T: Asset>(&mut self, extension: &str, bytes: &[u8]) -> AssetId {
        let id = AssetId::new();
        assets::load::<T>(&mut self.server(), id, extension, bytes);
        id
    }

    /// A pose clip that plays once for `seconds`, tagged `tag` throughout.
    fn pose_clip(&mut self, seconds: f32, tag: &str) -> AssetId {
        let mut clip: AnimationClip3D = acacia_animation3d::engine::clip_new(AssetId::NIL, seconds, 30.0);
        *acacia_animation3d::engine::clip_loop_mode_mut(&mut clip) = LoopMode::Once;
        acacia_animation3d::engine::clip_tags_mut(&mut clip).push(acacia_animation_core::engine::animation_tag_new(
            tag.to_string(),
            0.0,
            seconds,
            TagPayload::None,
        ));
        let bytes = acacia_binary::typed_payload::encode(AnimationClip3D::TYPE_NAME, &clip).expect("the clip encodes");
        self.load::<AnimationClip3D>("acaciadata", &bytes)
    }

    /// A one-section montage of `clip` for the rig's slot.
    pub(super) fn montage(&mut self, clip: AssetId) -> AssetId {
        let blend = |duration| BlendParams {
            duration,
            curve: Ease::Linear,
        };
        let montage = acacia_animation3d::engine::montage_new(
            SLOT.to_string(),
            vec![acacia_animation3d::engine::montage_section_new(
                "Main".to_string(),
                clip.into(),
                0.0,
                CLIP_SECONDS,
                None,
                1.0,
                Vec::new(),
            )],
            CLIP_SECONDS,
            blend(0.0),
            blend(0.0),
            0.0,
            false,
            Default::default(),
        );
        let bytes = acacia_binary::typed_payload::encode(Montage3D::TYPE_NAME, &montage).expect("the montage encodes");
        self.load::<Montage3D>("acaciadata", &bytes)
    }

    /// Gives `entity` a pose animator on `graph` with a two-bone skeleton.
    /// It meets its graph on the next frame, as a spawned one does.
    pub(super) fn pose_animator(&mut self, entity: Entity, graph: AssetId) {
        let bone = BoneTransform {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        };
        let skeleton = Handle::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&skeleton);
        acacia_loader::engine::handle_set_loaded(
            &skeleton,
            acacia_animation3d::engine::skeleton_new(
                vec!["Root".to_string(), "Tip".to_string()],
                vec![-1, 0],
                vec![bone; 2],
                vec![Mat4::IDENTITY; 2],
            ),
        );
        let world = &mut self.app.world;
        world.add_component(entity, SkeletonRef { skeleton });
        world.add_component(
            entity,
            acacia_animation3d::engine::animator_new(graph, 0, &ParameterLayout::default()),
        );
        world.add_component(entity, PoseOutput::new(2));
        world.add_component(entity, SkinningData { matrices: Vec::new() });
    }

    /// Whether `entity`'s pose animator shows `tag`.
    pub(super) fn shows(&self, entity: Entity, tag: &str) -> bool {
        self.read(entity, |animator: &Animator3D| animator.is_tag_active(tag))
    }

    /// Whether a montage holds the rig's slot on `entity`.
    pub(super) fn slot_held(&self, entity: Entity) -> bool {
        self.read(entity, |animator: &Animator3D| {
            acacia_animation3d::engine::animator_is_montage_active(animator, SLOT)
        })
    }

    /// `entity`'s float parameter `name`.
    pub(super) fn float(&self, entity: Entity, name: &str) -> Option<f32> {
        self.read(entity, |animator: &Animator3D| {
            acacia_animation3d::engine::animator_get_float(animator, AnimationParameterName::new(name))
        })
    }
}

/// The rig's montage slot, and the tag its `Shot` state carries.
pub(super) const SLOT: &str = "Upper";
pub(super) const STATE_TAG: &str = "shooting";
/// How long the `Shot` and `Land` clips play.
pub(super) const CLIP_SECONDS: f32 = 2.0 * FRAME;
/// The states of the rig's playback channel after `Idle`, by index.
pub(super) const SHOT: u32 = 1;
pub(super) const LAND: u32 = 2;

/// A pose animator on a graph with every parameter kind, a montage slot
/// over a playback channel of three states, `Idle` tagged calm, `Shot`
/// tagged firing and `Land` tagged landing, and the `Shot` clip.
pub(super) struct PoseRig {
    pub(super) entity: Entity,
    pub(super) clip: AssetId,
}

impl PoseRig {
    /// The rig on `entity`, with no frame run.
    pub(super) fn unstepped(scene: &mut Scene, entity: Entity) -> Self {
        let idle = scene.pose_clip(100.0, "calm");
        let clip = scene.pose_clip(CLIP_SECONDS, "firing");
        let land = scene.pose_clip(CLIP_SECONDS, "landing");
        let clip_node = |id, clip: AssetId| AnimationNodeDescriptor::Clip {
            id: AnimationNodeId(id),
            clip: clip.into(),
            speed_parameter: None,
        };
        let state = |name: &str, pose, tags: &[&str]| AnimationStateDescriptor {
            name: name.to_string(),
            pose: AnimationNodeId(pose),
            tags: tags.iter().map(|tag| tag.to_string()).collect(),
        };
        let descriptor = AnimationGraphDescriptor {
            skeleton_id: AssetId::NIL,
            parameters: vec![
                AnimationParameterDescriptor::float(AnimationParameterId(1), "speed", 1.0),
                AnimationParameterDescriptor::bool(AnimationParameterId(2), "armed", false),
                AnimationParameterDescriptor::int(AnimationParameterId(3), "combo", 0),
                AnimationParameterDescriptor::vec3(AnimationParameterId(4), "aim", Vec3::ZERO),
                AnimationParameterDescriptor::trigger(AnimationParameterId(5), "go"),
            ],
            slots: vec![AnimationSlotDescriptor {
                id: AnimationSlotId(1),
                name: SLOT.to_string(),
            }],
            nodes: vec![
                clip_node(1, idle),
                clip_node(2, clip),
                clip_node(3, land),
                AnimationNodeDescriptor::PlaybackChannel {
                    id: AnimationNodeId(CHANNEL),
                    states: vec![
                        state("Idle", 1, &[]),
                        state("Shot", 2, &[STATE_TAG]),
                        state("Land", 3, &[]),
                    ],
                },
                AnimationNodeDescriptor::MontageSlot {
                    id: AnimationNodeId(20),
                    slot: AnimationSlotId(1),
                    source: AnimationNodeId(CHANNEL),
                    mask: None,
                },
            ],
            output: AnimationNodeId(20),
            source_nodes: Vec::new(),
        };
        let graph = scene.load::<AnimationGraph3D>("acaciadata", &encode_animation_graph_descriptor(&descriptor));
        scene.pose_animator(entity, graph);
        Self { entity, clip }
    }

    /// The rig on `entity`, after the frame its animator meets its graph.
    pub(super) fn new(scene: &mut Scene, entity: Entity) -> Self {
        let rig = Self::unstepped(scene, entity);
        scene.step(FRAME);
        rig
    }
}

/// A scene with the rig on a new entity.
pub(super) fn rigged() -> (Scene, PoseRig) {
    let mut scene = Scene::new();
    let entity = scene.spawn();
    let rig = PoseRig::new(&mut scene, entity);
    (scene, rig)
}

/// The one playback a task owns on `entity`'s animator.
pub(super) fn owned(scene: &Scene, entity: Entity) -> PlaybackHandle {
    let owned = scene.pose_owned(entity);
    assert_eq!(owned.len(), 1, "one task playback runs");
    owned[0].handle
}
