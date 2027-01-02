use acacia_core::engine::EntityBits;
use std::sync::Arc;

#[cfg(all(test, feature = "runtime-render"))]
use acacia_core::playback::PlaybackContribution;
use acacia_core::playback::{PlaybackHandle, PlaybackResult};
use acacia_core::{AssetId, Entity, Vector3};
use acacia_curve::{Curve, CurveInterpolation, CurveKey};
use acacia_loader::{AssetServer, Handle};
use glam::{Mat4, Vec3};

use crate::clip::{AnimationClip3D, AnimationClip3DLoader, BoneTrack};
use crate::components::{Animator3D, PoseOutput};
use crate::graph::descriptor::*;
use crate::graph::node::AnimationGraph3D;
use crate::skeleton::{BoneTransform, Skeleton3D};
use crate::skinning::SkinningData;
use acacia_animation_core::LoopMode;
use acacia_animation_core::{AnimationNodeId, FollowOnOptions, PlayStateOptions, StateTarget};

use super::super::evaluation::{
    AnimationEvalOptions, AnimationEvalTargets, AnimationRuntimeInputs, evaluate_single_entity_with_runtime,
};
use super::super::evaluation_cache::AnimationEntityEvaluationScratch;

/// Every update advances by this binary fraction, so cursors add up exactly.
pub(in crate::systems) const DT: f32 = 0.125;
pub(in crate::systems) const CHANNEL: u32 = 10;

pub(in crate::systems) const fn target(state: u16) -> StateTarget {
    StateTarget {
        channel: CHANNEL,
        state,
    }
}

/// Loops for a second at height 0. The channel spawns here.
pub(in crate::systems) const IDLE: StateTarget = target(0);
/// Plays once for half a second at height 1.
pub(in crate::systems) const JUMP: StateTarget = target(1);
/// Loops for a second at height 2.
pub(in crate::systems) const FALL: StateTarget = target(2);
/// Plays once for half a second at height 3.
#[cfg(all(test, feature = "runtime-render"))]
pub(in crate::systems) const LAND: StateTarget = target(3);
/// Plays once for one update at height 4.
#[cfg(all(test, feature = "runtime-render"))]
pub(in crate::systems) const BLINK: StateTarget = target(4);
#[cfg(all(test, feature = "runtime-render"))]
pub(in crate::systems) const MISSING: StateTarget = target(99);

/// A clip whose only bone sits at its clip time on X and at `height` on Y, so a
/// pose tells which clip it shows and when.
pub(in crate::systems) fn ramp(server: &mut AssetServer, duration: f32, loop_mode: LoopMode, height: f32) -> AssetId {
    let id = AssetId::new();
    let mut clip = AnimationClip3D::new(AssetId::NIL, duration, 30.0);
    clip.loop_mode = loop_mode;
    clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
        bone_index: 0,
        translations: Curve::new(
            vec![
                CurveKey::new(0.0, Vector3::new(0.0, height, 0.0)),
                CurveKey::new(duration, Vector3::new(duration, height, 0.0)),
            ],
            CurveInterpolation::Linear,
        )
        .unwrap(),
        rotations: Curve::new(Vec::new(), CurveInterpolation::Linear).unwrap(),
        scales: Curve::new(Vec::new(), CurveInterpolation::Linear).unwrap(),
    });
    super::assets::load(server, id, &clip);
    id
}

pub(in crate::systems) fn clip_node(id: u32, clip: AssetId) -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::Clip {
        id: AnimationNodeId(id),
        clip: clip.into(),
        speed_parameter: None,
    }
}

pub(in crate::systems) fn state_descriptor(name: &str, pose: u32) -> AnimationStateDescriptor {
    AnimationStateDescriptor {
        name: name.into(),
        pose: AnimationNodeId(pose),
        tags: Vec::new(),
    }
}

pub(in crate::systems) fn compile(nodes: Vec<AnimationNodeDescriptor>, output: u32) -> AnimationGraph3D {
    compile_descriptor(&AnimationGraphDescriptor {
        source_nodes: Vec::new(),
        skeleton_id: AssetId::NIL,
        parameters: Vec::new(),
        slots: Vec::new(),
        nodes,
        output: AnimationNodeId(output),
    })
    .expect("compile graph")
}

/// The scene's channel with its first `count` states.
pub(in crate::systems) fn channel_graph(clips: &[AssetId], count: usize) -> AnimationGraph3D {
    let names = ["Idle", "Jump", "Fall", "Land", "Blink"];
    let mut nodes: Vec<_> = clips
        .iter()
        .zip(1..)
        .take(count)
        .map(|(clip, id)| clip_node(id, *clip))
        .collect();
    nodes.push(AnimationNodeDescriptor::PlaybackChannel {
        id: AnimationNodeId(CHANNEL),
        states: names
            .iter()
            .zip(1..)
            .take(count)
            .map(|(name, pose)| state_descriptor(name, pose))
            .collect(),
    });
    compile(nodes, CHANNEL)
}

pub(in crate::systems) fn scene_clips(server: &mut AssetServer) -> Vec<AssetId> {
    vec![
        ramp(server, 1.0, LoopMode::Loop, 0.0),
        ramp(server, 0.5, LoopMode::Once, 1.0),
        ramp(server, 1.0, LoopMode::Loop, 2.0),
        ramp(server, 0.5, LoopMode::Once, 3.0),
        ramp(server, DT, LoopMode::Once, 4.0),
    ]
}

pub(in crate::systems) struct Scene {
    pub(in crate::systems) skeleton: Arc<Skeleton3D>,
    pub(in crate::systems) server: AssetServer,
    #[cfg(all(test, feature = "runtime-render"))]
    pub(in crate::systems) clips: Vec<AssetId>,
    pub(in crate::systems) graph: Arc<AnimationGraph3D>,
    pub(in crate::systems) animator: Animator3D,
    pub(in crate::systems) scratch: AnimationEntityEvaluationScratch,
    pub(in crate::systems) pose_output: PoseOutput,
    pub(in crate::systems) skinning: SkinningData,
}

impl Scene {
    pub(in crate::systems) fn new() -> Self {
        let mut server = AssetServer::new();
        server.register_loader(AnimationClip3DLoader);
        let clips = scene_clips(&mut server);
        let graph = channel_graph(&clips, clips.len());
        Self::with_graph(server, clips, graph)
    }

    pub(in crate::systems) fn with_graph(server: AssetServer, _clips: Vec<AssetId>, graph: AnimationGraph3D) -> Self {
        let handle = Handle::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&handle);
        assert!(acacia_loader::engine::handle_set_loaded(&handle, graph));
        let graph = handle.get().unwrap();
        let mut animator = Animator3D::from_graph_handle(handle);
        animator.sync_to_graph(&graph);
        Self {
            skeleton: Arc::new(Skeleton3D::new(
                vec!["Bone0".into()],
                vec![-1],
                vec![BoneTransform::IDENTITY],
                vec![Mat4::IDENTITY],
            )),
            server,
            #[cfg(all(test, feature = "runtime-render"))]
            clips: _clips,
            graph,
            animator,
            scratch: AnimationEntityEvaluationScratch::default(),
            pose_output: PoseOutput::new(1),
            skinning: SkinningData { matrices: Vec::new() },
        }
    }

    /// One update; returns the pose it shows.
    pub(in crate::systems) fn evaluate(&mut self) -> Vec3 {
        evaluate_single_entity_with_runtime(
            &self.skeleton,
            &self.graph,
            &mut self.animator,
            AnimationEvalTargets {
                pose_output: &mut self.pose_output,
                skinning: &mut self.skinning,
                root_motion: None,
                morph_weights: None,
            },
            AnimationEvalOptions {
                dt: DT,
                asset_server: Some(&self.server),
            },
            Entity::new(0, 1),
            AnimationRuntimeInputs {
                skeleton_id: self.graph.skeleton_id,
                physics_world: None,
                entity_global: None,
                tag_events: None,
                engine_events: None,
                motion_match_lod_level: 0,
                motion_match_lod_config: None,
                motion_match_async_queries: None,
                scratch: &mut self.scratch,
                prefetch: None,
                debug: None,
            },
        );
        self.pose_output.local_transforms[0].translation
    }

    pub(in crate::systems) fn evaluates(&mut self, count: usize) -> Vec3 {
        let mut pose = Vec3::ZERO;
        for _ in 0..count {
            pose = self.evaluate();
        }
        pose
    }

    pub(in crate::systems) fn play(&mut self, state: StateTarget, fade: f32) -> PlaybackHandle {
        self.animator.play_state_target(
            state,
            PlayStateOptions {
                fade,
                ..PlayStateOptions::default()
            },
        )
    }

    pub(in crate::systems) fn then(&mut self, after: PlaybackHandle, state: StateTarget, fade: f32) -> PlaybackHandle {
        self.animator.then_state(
            after,
            state,
            FollowOnOptions {
                fade,
                ..FollowOnOptions::default()
            },
        )
    }

    pub(in crate::systems) fn result(&self, handle: PlaybackHandle) -> PlaybackResult {
        self.animator.query_playback(handle).result
    }

    #[cfg(all(test, feature = "runtime-render"))]
    pub(in crate::systems) fn shown(&self, handle: PlaybackHandle) -> PlaybackContribution {
        self.animator.query_playback(handle).contribution
    }

    #[cfg(all(test, feature = "runtime-render"))]
    pub(in crate::systems) fn channels(&self) -> usize {
        self.animator.graph_instance.runtime.playback_channels.len()
    }
}

#[derive(Clone, Copy)]
pub enum PlaybackMode {
    Idle,
    Held,
    Waiting,
    Decisions,
    EveryUpdate,
    Requests,
}

pub struct StatePlaybackWorkload {
    scenes: Vec<Scene>,
    mode: PlaybackMode,
}

impl StatePlaybackWorkload {
    pub fn new(characters: usize, mode: PlaybackMode) -> Self {
        let mut scenes: Vec<_> = (0..characters).map(|_| Scene::new()).collect();
        for scene in &mut scenes {
            match mode {
                PlaybackMode::Held => {
                    let jump = scene.play(JUMP, 0.0);
                    scene.evaluates(6);
                    assert_eq!(scene.result(jump), PlaybackResult::Completed);
                }
                PlaybackMode::Waiting => {
                    let idle = scene.play(IDLE, 0.0);
                    scene.then(idle, FALL, 0.0);
                }
                _ => {}
            }
            if !matches!(mode, PlaybackMode::Requests) {
                scene.evaluate();
            }
        }
        Self { scenes, mode }
    }

    pub fn run(&mut self) {
        if matches!(self.mode, PlaybackMode::Requests) {
            for scene in &mut self.scenes {
                let jump = scene.play(JUMP, 0.0);
                std::hint::black_box(scene.then(jump, FALL, 0.0));
            }
            return;
        }
        for frame in 0..60 {
            for (index, scene) in self.scenes.iter_mut().enumerate() {
                match self.mode {
                    PlaybackMode::Decisions if (frame + index) % 30 == 0 => {
                        let jump = scene.play(JUMP, DT);
                        scene.then(jump, FALL, DT);
                    }
                    PlaybackMode::EveryUpdate => {
                        scene.play(FALL, DT);
                    }
                    _ => {}
                }
                std::hint::black_box(scene.evaluate());
            }
        }
    }
}

pub struct PlaybackSnapshotWorkload {
    scene: Scene,
}

impl PlaybackSnapshotWorkload {
    pub fn new(with_channel: bool) -> Self {
        let mut scene = Scene::new();
        scene.evaluate();
        if with_channel {
            let jump = scene.play(JUMP, 0.5);
            scene.then(jump, FALL, 0.0);
            scene.evaluate();
        }
        Self { scene }
    }

    pub fn bytes(&self) -> Vec<u8> {
        self.scene.animator.capture_state().unwrap().to_bytes().unwrap()
    }

    pub fn run(&self) {
        for _ in 0..60 {
            std::hint::black_box(self.bytes());
        }
    }
}
