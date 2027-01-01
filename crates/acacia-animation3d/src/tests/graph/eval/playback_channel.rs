//! A playback channel runs only the states it shows and restarts a state when it
//! enters it.

use super::*;
use crate::clip::{AnimationClip3D, AnimationClip3DLoader, BoneTrack};
use crate::graph::descriptor::*;
use crate::graph::eval::ChannelCommand;
use acacia_animation_core::LoopMode;
use acacia_animation_core::{
    AnimationNodeId, AnimationParameterDescriptor, AnimationParameterId, FollowOnOptions, PlayStateOptions,
};
use acacia_core::Vector3;
use acacia_core::playback::PlaybackHandle;
use acacia_curve::{Curve, CurveInterpolation, CurveKey};
use acacia_loader::AssetServer;

mod debug;
mod entry;
mod inertialize;
mod nested;
mod rollback;
mod streaming;
mod transition;

/// Every step advances by this binary fraction, so cursors add up exactly.
const DT: f32 = 0.125;

/// A clip whose only bone moves along +X by one unit per second from the origin
/// and sits at `height` on Y, so a pose tells which clip it shows and when.
pub(super) fn ramp(
    server: &mut AssetServer,
    skeleton_id: AssetId,
    duration: f32,
    loop_mode: LoopMode,
    height: f32,
) -> AssetId {
    let id = AssetId::new();
    let mut clip = AnimationClip3D::new(skeleton_id, duration, 30.0);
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
    crate::test_assets::load(server, id, &clip);
    id
}

pub(super) fn clip_server() -> AssetServer {
    let mut server = AssetServer::new();
    server.register_loader(AnimationClip3DLoader);
    server
}

fn node(id: u32) -> AnimationNodeId {
    AnimationNodeId(id)
}

fn clip(id: u32, clip: AssetId) -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::Clip {
        id: node(id),
        clip: clip.into(),
        speed_parameter: None,
    }
}

fn state(name: &str, pose: u32) -> AnimationStateDescriptor {
    AnimationStateDescriptor {
        name: name.into(),
        pose: node(pose),
        tags: Vec::new(),
    }
}

fn channel(id: u32, states: Vec<AnimationStateDescriptor>) -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::PlaybackChannel { id: node(id), states }
}

/// Bool parameters with ids from 1, in order.
fn bools(names: &[&str]) -> Vec<AnimationParameterDescriptor> {
    names
        .iter()
        .zip(1..)
        .map(|(name, id)| AnimationParameterDescriptor::bool(AnimationParameterId(id), *name, false))
        .collect()
}

fn compile(
    parameters: Vec<AnimationParameterDescriptor>,
    nodes: Vec<AnimationNodeDescriptor>,
    output: u32,
) -> AnimationGraph3D {
    compile_descriptor(&AnimationGraphDescriptor {
        source_nodes: Vec::new(),
        skeleton_id: AssetId::NIL,
        parameters,
        slots: Vec::new(),
        nodes,
        output: node(output),
    })
    .expect("compile graph")
}

/// The blob offset of the cursor of the clip node that samples `clip`.
fn cursor_offset(graph: &AnimationGraph3D, clip: AssetId) -> u32 {
    graph
        .nodes
        .iter()
        .find_map(|node| match node {
            GraphNode::SampleClip {
                clip: source,
                cursor_offset,
                ..
            } if source.clip_id == clip => Some(*cursor_offset),
            _ => None,
        })
        .expect("clip node")
}

/// The blob offset of the channel whose first state is `first`.
fn channel_offset(graph: &AnimationGraph3D, first: &str) -> u32 {
    graph
        .nodes
        .iter()
        .find_map(|node| match node {
            GraphNode::PlaybackChannel {
                states, state_offset, ..
            } if states[0].name == first => Some(*state_offset),
            _ => None,
        })
        .expect("playback channel node")
}

/// What one step showed.
struct Frame {
    translation: Vec3,
    sampled: Vec<SampledClipRange>,
}

impl Frame {
    fn weight(&self, clip: AssetId) -> Option<f32> {
        self.sampled
            .iter()
            .find(|range| range.clip_id == clip)
            .map(|range| range.weight)
    }
}

/// One instance of a compiled graph over ramp clips, stepped by [`DT`].
struct Player {
    skeleton: Skeleton3D,
    server: AssetServer,
    graph: AnimationGraph3D,
    instance: GraphInstance,
    params: AnimationParameters,
    next_playback: u64,
}

impl Player {
    fn new(server: AssetServer, graph: AnimationGraph3D) -> Self {
        let instance = GraphInstance::new(AssetId::new(), graph.state_size);
        let params = AnimationParameters::new(&graph.parameter_layout);
        Self {
            skeleton: make_skeleton(1),
            server,
            graph,
            instance,
            params,
            next_playback: 0,
        }
    }

    fn step(&mut self) -> Frame {
        let Self {
            skeleton,
            server,
            graph,
            instance,
            params,
            ..
        } = self;
        run(skeleton, server, graph, instance, params)
    }

    /// The first frame a fresh instance of `graph` shows.
    fn first_frame(&self, graph: &AnimationGraph3D) -> Frame {
        let mut instance = GraphInstance::new(AssetId::new(), graph.state_size);
        let params = AnimationParameters::new(&graph.parameter_layout);
        run(&self.skeleton, &self.server, graph, &mut instance, &params)
    }

    fn steps(&mut self, count: usize) -> Frame {
        (0..count).map(|_| self.step()).last().expect("one step")
    }

    fn set(&mut self, name: &str, value: bool) {
        assert!(self.params.set_bool(&self.graph.parameter_layout, name, value));
    }

    /// Queues a play of `state` on channel `id` for the next step.
    fn play(&mut self, id: u32, state: u16, fade: f32) -> PlaybackHandle {
        let handle = self.next_handle();
        self.queue(
            id,
            ChannelCommand::PlayNow {
                handle,
                state,
                options: PlayStateOptions {
                    fade,
                    ..PlayStateOptions::default()
                },
            },
        );
        handle
    }

    /// Queues `state` to follow `predecessor` on channel `id` with a cut.
    fn then(&mut self, id: u32, predecessor: PlaybackHandle, state: u16) -> PlaybackHandle {
        let handle = self.next_handle();
        self.queue(
            id,
            ChannelCommand::Then {
                predecessor,
                handle,
                state,
                options: FollowOnOptions::default(),
            },
        );
        handle
    }

    fn next_handle(&mut self) -> PlaybackHandle {
        self.next_playback += 1;
        acacia_core::__private::playback::handle_from_raw(self.next_playback)
    }

    fn queue(&mut self, id: u32, command: ChannelCommand) {
        let channels = &mut self.instance.runtime.playback_channels;
        channels.entry(id).or_default().commands.push(command);
    }

    fn cursor(&self, clip: AssetId) -> f32 {
        read_f32(&self.instance.state, cursor_offset(&self.graph, clip))
    }

    /// The current state of the channel whose first state is `first`.
    fn current(&self, first: &str) -> u16 {
        read_u16(
            &self.instance.state,
            channel_offset(&self.graph, first) + PLAYBACK_CHANNEL_CURRENT_OFFSET,
        )
    }

    /// The pose a channel blends from after an interruption.
    fn frozen(&self, first: &str) -> Option<&PoseBuffer> {
        self.instance
            .runtime
            .channel_fade_poses
            .get(&channel_offset(&self.graph, first))
    }
}

fn run(
    skeleton: &Skeleton3D,
    server: &AssetServer,
    graph: &AnimationGraph3D,
    instance: &mut GraphInstance,
    params: &AnimationParameters,
) -> Frame {
    let mut ctx = make_ctx(skeleton);
    ctx.delta_time = DT;
    ctx.asset_server = Some(server);
    let mut arena = PoseArena::new(graph.max_concurrent_poses, 1);
    let result = evaluate_detailed_with_instance(&graph.nodes, instance, params, &mut arena, &ctx);
    let slot = result.output_slot.expect("graph output");
    Frame {
        translation: arena.slot(slot).transforms[0].translation,
        sampled: result.sampled_clips,
    }
}

fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1e-5, "expected {expected}, found {actual}");
}

#[test]
fn state_clip_remaining_returns_none_when_speed_is_zero() {
    let skeleton = make_skeleton(1);
    let mut server = clip_server();
    let clip_id = ramp(&mut server, AssetId::NIL, 1.0, LoopMode::Once, 1.0);
    let mut ctx = make_ctx(&skeleton);
    ctx.asset_server = Some(&server);

    let mut layout = ParameterLayout::default();
    acacia_animation_core::engine::parameter_layout_float_names_mut(&mut layout).insert("speed".into(), 0);
    acacia_animation_core::engine::parameter_layout_float_defaults_mut(&mut layout).push(0.0);
    let mut params = AnimationParameters::new(&layout);

    let nodes = [GraphNode::SampleClip {
        clip: clip_id.into(),
        cursor_offset: 0,
        speed_param: Some(0),
        out: 0,
    }];
    let clip_state = State {
        name: "once".into(),
        pose: Some(0),
        nodes: 0..1,
        tags: Vec::new(),
    };
    let state_blob = vec![0u8; 4];

    assert_eq!(
        state_clip_remaining(&nodes, &state_blob, &params, &ctx, &clip_state),
        None
    );

    assert!(params.set_float(&layout, "speed", 2.0));
    assert_eq!(
        state_clip_remaining(&nodes, &state_blob, &params, &ctx, &clip_state),
        Some(0.5)
    );
}
