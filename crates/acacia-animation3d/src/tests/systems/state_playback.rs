//! Direct play of a state machine's states: requests queue, the machine applies
//! them in its evaluation, and what it decides reads back through the handle.

use super::*;
use crate::graph::descriptor::*;
use crate::graph::eval::{FollowOnOptions, PlayRestart, PlayStateOptions, PlaySync, StateTarget};
use acacia_core::playback::{PlaybackContribution, PlaybackHandle, PlaybackResult};

mod cost;
mod endings;
mod follow_ons;

/// Every update advances by this binary fraction, so cursors add up exactly.
const DT: f32 = 0.125;
const MACHINE: u32 = 10;

const fn target(state: u16) -> StateTarget {
    StateTarget {
        machine: MACHINE,
        state,
    }
}

/// Loops for a second at height 0. The machine spawns here.
const IDLE: StateTarget = target(0);
/// Plays once for half a second at height 1.
const JUMP: StateTarget = target(1);
/// Loops for a second at height 2.
const FALL: StateTarget = target(2);
/// Plays once for half a second at height 3. "auth" transitions here from anywhere.
const LAND: StateTarget = target(3);
/// Plays once for one update at height 4.
const BLINK: StateTarget = target(4);
const MISSING: StateTarget = target(99);

/// A clip whose only bone sits at its clip time on X and at `height` on Y, so a
/// pose tells which clip it shows and when.
fn ramp(server: &mut AssetServer, duration: f32, loop_mode: LoopMode, height: f32) -> AssetId {
    let id = AssetId::new();
    let mut clip = AnimationClip3D::new(AssetId::NIL, duration, 30.0);
    clip.loop_mode = loop_mode;
    clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
        bone_index: 0,
        translations: AnimationCurve::new(
            vec![
                Keyframe {
                    time: 0.0,
                    value: Vec3::new(0.0, height, 0.0),
                },
                Keyframe {
                    time: duration,
                    value: Vec3::new(duration, height, 0.0),
                },
            ],
            InterpolationMode::Linear,
        ),
        rotations: AnimationCurve::new(Vec::new(), InterpolationMode::Linear),
        scales: AnimationCurve::new(Vec::new(), InterpolationMode::Linear),
    });
    crate::test_assets::load(server, id, &clip);
    id
}

fn clip_node(id: u32, clip: AssetId) -> AnimationNodeDescriptor {
    AnimationNodeDescriptor::Clip {
        id: AnimationNodeId(id),
        clip: clip.into(),
        speed_parameter: None,
    }
}

fn state_descriptor(name: &str, pose: u32) -> AnimationStateDescriptor {
    AnimationStateDescriptor {
        name: name.into(),
        pose: AnimationNodeId(pose),
        tags: Vec::new(),
    }
}

fn compile(nodes: Vec<AnimationNodeDescriptor>, output: u32) -> AnimationGraph {
    compile_descriptor(&AnimationGraphDescriptor {
        skeleton_id: AssetId::NIL,
        parameters: vec![AnimationParameterDescriptor {
            id: AnimationParameterId(1),
            name: "auth".into(),
            default_value: AnimationParameterDefault::Bool(false),
        }],
        slots: Vec::new(),
        nodes,
        output: AnimationNodeId(output),
    })
    .expect("compile graph")
}

/// The scene's machine with its first `count` states. An authored transition
/// needs Land, so a graph without it has none.
fn machine_graph(clips: &[AssetId], count: usize) -> AnimationGraph {
    let names = ["Idle", "Jump", "Fall", "Land", "Blink"];
    let mut nodes: Vec<_> = clips
        .iter()
        .zip(1..)
        .take(count)
        .map(|(clip, id)| clip_node(id, *clip))
        .collect();
    let transitions = if count > 3 {
        vec![AnimationTransitionDescriptor {
            source: AnimationTransitionSourceDescriptor::Any,
            target: "Land".into(),
            condition: AnimationConditionDescriptor::Bool {
                parameter: AnimationParameterId(1),
                expected: true,
            },
            duration: 0.5,
            priority: 0,
            interruptible: false,
        }]
    } else {
        Vec::new()
    };
    nodes.push(AnimationNodeDescriptor::StateMachine {
        id: AnimationNodeId(MACHINE),
        states: names
            .iter()
            .zip(1..)
            .take(count)
            .map(|(name, pose)| state_descriptor(name, pose))
            .collect(),
        transitions,
    });
    compile(nodes, MACHINE)
}

fn scene_clips(server: &mut AssetServer) -> Vec<AssetId> {
    vec![
        ramp(server, 1.0, LoopMode::Loop, 0.0),
        ramp(server, 0.5, LoopMode::Once, 1.0),
        ramp(server, 1.0, LoopMode::Loop, 2.0),
        ramp(server, 0.5, LoopMode::Once, 3.0),
        ramp(server, DT, LoopMode::Once, 4.0),
    ]
}

struct Scene {
    skeleton: Arc<Skeleton>,
    server: AssetServer,
    clips: Vec<AssetId>,
    graph: Arc<AnimationGraph>,
    animator: Animator3D,
    scratch: AnimationEntityEvaluationScratch,
    pose_output: PoseOutput,
    skinning: SkinningData,
}

impl Scene {
    fn new() -> Self {
        let mut server = AssetServer::new();
        server.register_loader(AnimationClipLoader3D);
        let clips = scene_clips(&mut server);
        let graph = machine_graph(&clips, clips.len());
        Self::with_graph(server, clips, graph)
    }

    fn with_graph(server: AssetServer, clips: Vec<AssetId>, graph: AnimationGraph) -> Self {
        let handle = Handle::new(AssetId::new());
        handle.set_loading();
        assert!(handle.set_loaded(graph));
        let graph = handle.get().unwrap();
        let mut animator = Animator3D::from_graph_handle(handle);
        animator.sync_to_graph(&graph);
        Self {
            skeleton: Arc::new(make_test_skeleton(1)),
            server,
            clips,
            graph,
            animator,
            scratch: AnimationEntityEvaluationScratch::default(),
            pose_output: PoseOutput::new(1),
            skinning: SkinningData {
                matrices: Vec::new(),
            },
        }
    }

    /// One update; returns the pose it shows.
    fn evaluate(&mut self) -> Vec3 {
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

    fn evaluates(&mut self, count: usize) -> Vec3 {
        let mut pose = Vec3::ZERO;
        for _ in 0..count {
            pose = self.evaluate();
        }
        pose
    }

    fn play(&mut self, state: StateTarget, fade: f32) -> PlaybackHandle {
        self.animator.play_state(
            state,
            PlayStateOptions {
                fade,
                ..PlayStateOptions::default()
            },
        )
    }

    fn then(&mut self, after: PlaybackHandle, state: StateTarget, fade: f32) -> PlaybackHandle {
        self.animator.then_state(
            after,
            state,
            FollowOnOptions {
                fade,
                ..FollowOnOptions::default()
            },
        )
    }

    fn result(&self, handle: PlaybackHandle) -> PlaybackResult {
        self.animator.playback_status(handle).result
    }

    fn shown(&self, handle: PlaybackHandle) -> PlaybackContribution {
        self.animator.playback_status(handle).contribution
    }

    fn set_authored(&mut self, value: bool) {
        let layout = self.graph.parameter_layout.clone();
        assert!(self.animator.set_bool(&layout, "auth", value));
    }

    fn channels(&self) -> usize {
        self.animator
            .graph_instance
            .runtime
            .state_machine_channels
            .len()
    }
}

fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1e-5, "{actual} != {expected}");
}

#[test]
fn a_play_waits_for_the_next_evaluation() {
    let mut scene = Scene::new();
    near(scene.evaluate().y, 0.0);

    let jump = scene.play(JUMP, 0.0);
    assert_eq!(scene.result(jump), PlaybackResult::Active);
    assert_eq!(scene.shown(jump), PlaybackContribution::None);

    let pose = scene.evaluate();
    near(pose.y, 1.0);
    near(pose.x, DT);
    assert_eq!(scene.result(jump), PlaybackResult::Active);
    assert_eq!(scene.shown(jump), PlaybackContribution::Active);
}

#[test]
fn a_fade_blends_by_its_curve() {
    let mut scene = Scene::new();
    scene.play(JUMP, 0.5);
    near(scene.evaluate().y, 0.25);

    let mut scene = Scene::new();
    scene.animator.play_state(
        JUMP,
        PlayStateOptions {
            fade: 0.5,
            curve: BlendCurve::EaseIn,
            ..PlayStateOptions::default()
        },
    );
    near(scene.evaluate().y, 0.0625);
}

#[test]
fn restart_enters_the_state_again_and_continue_keeps_its_clock() {
    let continued = PlayStateOptions {
        restart: PlayRestart::Continue,
        ..PlayStateOptions::default()
    };
    let mut scene = Scene::new();
    near(scene.evaluates(2).x, 2.0 * DT);
    scene.play(IDLE, 0.0);
    near(scene.evaluate().x, DT);

    let mut scene = Scene::new();
    near(scene.evaluates(2).x, 2.0 * DT);
    let first = scene.animator.play_state(IDLE, continued);
    near(scene.evaluate().x, 3.0 * DT);
    assert_eq!(scene.shown(first), PlaybackContribution::Active);

    let second = scene.animator.play_state(IDLE, continued);
    near(scene.evaluate().x, 4.0 * DT);
    assert_eq!(scene.result(first), PlaybackResult::Interrupted);
    assert_eq!(scene.shown(first), PlaybackContribution::None);
    assert_eq!(scene.shown(second), PlaybackContribution::Active);
}

#[test]
fn continue_on_another_state_enters_it() {
    let mut scene = Scene::new();
    scene.evaluates(2);
    scene.animator.play_state(
        FALL,
        PlayStateOptions {
            restart: PlayRestart::Continue,
            ..PlayStateOptions::default()
        },
    );
    let pose = scene.evaluate();
    near(pose.y, 2.0);
    near(pose.x, DT);
}

#[test]
fn sync_starts_the_state_at_the_time_of_the_one_it_leaves() {
    let mut scene = Scene::new();
    scene.evaluates(2);
    scene.animator.play_state(
        FALL,
        PlayStateOptions {
            sync: PlaySync::NormalizedTime,
            ..PlayStateOptions::default()
        },
    );
    let pose = scene.evaluate();
    near(pose.y, 2.0);
    near(pose.x, 3.0 * DT);
}

#[test]
fn a_play_interrupts_an_authored_transition_that_is_not_interruptible() {
    let mut scene = Scene::new();
    scene.set_authored(true);
    near(scene.evaluate().y, 0.75);

    scene.set_authored(false);
    let fall = scene.play(FALL, 0.25);
    // From the pose the transition showed, halfway to Fall.
    near(scene.evaluate().y, 0.75 * 0.5 + 2.0 * 0.5);
    assert_eq!(scene.shown(fall), PlaybackContribution::Active);
    near(scene.evaluate().y, 2.0);
}

#[test]
fn a_play_during_a_played_fade_leaves_the_old_playback_outgoing() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.25);
    scene.evaluate();

    let fall = scene.play(FALL, 0.25);
    scene.evaluate();
    assert_eq!(scene.result(jump), PlaybackResult::Interrupted);
    assert_eq!(scene.shown(jump), PlaybackContribution::Outgoing);
    assert_eq!(scene.shown(fall), PlaybackContribution::Active);

    near(scene.evaluate().y, 2.0);
    assert_eq!(scene.shown(jump), PlaybackContribution::None);
    assert_eq!(scene.result(fall), PlaybackResult::Active);
}

#[test]
fn an_authored_transition_waits_for_a_played_fade() {
    let mut scene = Scene::new();
    let fall = scene.play(FALL, 0.5);
    near(scene.evaluate().y, 0.5);

    scene.set_authored(true);
    near(scene.evaluate().y, 1.0);
    near(scene.evaluates(2).y, 2.0);
    assert_eq!(scene.result(fall), PlaybackResult::Active);

    near(scene.evaluate().y, 2.0 + 0.25);
    assert_eq!(scene.result(fall), PlaybackResult::Interrupted);
    assert_eq!(scene.shown(fall), PlaybackContribution::Outgoing);
}

#[test]
fn an_authored_transition_does_not_decide_what_a_pending_play_continues() {
    let mut scene = Scene::new();
    scene.evaluates(2);
    scene.set_authored(true);
    let idle = scene.animator.play_state(
        IDLE,
        PlayStateOptions {
            restart: PlayRestart::Continue,
            ..PlayStateOptions::default()
        },
    );

    let pose = scene.evaluate();
    near(pose.x, 3.0 * DT);
    near(pose.y, 0.0);
    assert_eq!(scene.result(idle), PlaybackResult::Active);
}

#[test]
fn a_pending_play_wins_over_an_authored_transition_on_its_update() {
    let mut scene = Scene::new();
    scene.set_authored(true);
    let jump = scene.play(JUMP, 0.0);
    near(scene.evaluate().y, 1.0);
    assert_eq!(scene.result(jump), PlaybackResult::Active);

    near(scene.evaluate().y, 1.0 + 2.0 * 0.25);
    assert_eq!(scene.result(jump), PlaybackResult::Interrupted);
}

#[test]
fn only_the_last_queued_play_applies() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.0);
    let fall = scene.play(FALL, 0.0);
    assert_eq!(scene.result(jump), PlaybackResult::Interrupted);
    assert_eq!(scene.shown(jump), PlaybackContribution::None);

    near(scene.evaluate().y, 2.0);
    assert_eq!(scene.shown(fall), PlaybackContribution::Active);
    assert_eq!(scene.shown(jump), PlaybackContribution::None);
}

#[test]
fn an_unknown_state_is_rejected_and_keeps_what_plays() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.0);
    let fall = scene.then(jump, FALL, 0.0);
    scene.evaluate();

    let missing = scene.play(MISSING, 0.0);
    assert_eq!(scene.result(missing), PlaybackResult::Active);
    near(scene.evaluate().y, 1.0);
    assert_eq!(scene.result(missing), PlaybackResult::Rejected);
    assert_eq!(scene.shown(missing), PlaybackContribution::None);
    assert_eq!(scene.shown(jump), PlaybackContribution::Active);
    assert_eq!(scene.result(fall), PlaybackResult::Active);
}

#[test]
fn an_unknown_machine_is_rejected_by_the_next_evaluation() {
    let mut scene = Scene::new();
    let clip_node_id = StateTarget {
        machine: 1,
        state: 0,
    };
    let missing = scene.play(
        StateTarget {
            machine: 77,
            state: 0,
        },
        0.0,
    );
    let not_a_machine = scene.play(clip_node_id, 0.0);
    assert_eq!(scene.result(missing), PlaybackResult::Active);

    near(scene.evaluate().y, 0.0);
    assert_eq!(scene.result(missing), PlaybackResult::Rejected);
    assert_eq!(scene.result(not_a_machine), PlaybackResult::Rejected);
    assert_eq!(scene.channels(), 0);
}

#[test]
fn invalid_times_are_rejected_at_once() {
    let mut scene = Scene::new();
    let negative = scene.play(JUMP, -1.0);
    assert_eq!(scene.result(negative), PlaybackResult::Rejected);
    let not_a_number = scene.play(JUMP, f32::NAN);
    assert_eq!(scene.result(not_a_number), PlaybackResult::Rejected);

    let jump = scene.play(JUMP, 0.0);
    let follow = scene.animator.then_state(
        jump,
        FALL,
        FollowOnOptions {
            early_fade: f32::INFINITY,
            ..FollowOnOptions::default()
        },
    );
    assert_eq!(scene.result(follow), PlaybackResult::Rejected);
    assert_eq!(scene.result(jump), PlaybackResult::Active);
}

#[test]
fn an_authored_transition_ends_the_played_state_and_what_follows_it() {
    let mut scene = Scene::new();
    let jump = scene.play(JUMP, 0.0);
    let fall = scene.then(jump, FALL, 0.0);
    scene.evaluate();

    scene.set_authored(true);
    near(scene.evaluate().y, 1.0 + 2.0 * 0.25);
    assert_eq!(scene.result(jump), PlaybackResult::Interrupted);
    assert_eq!(scene.shown(jump), PlaybackContribution::Outgoing);
    assert_eq!(scene.result(fall), PlaybackResult::Cancelled);

    near(scene.evaluates(3).y, 3.0);
    assert_eq!(scene.shown(jump), PlaybackContribution::None);
}

#[test]
fn a_machine_nobody_plays_evaluates_as_before() {
    let mut scene = Scene::new();
    near(scene.evaluates(3).x, 3.0 * DT);
    scene.set_authored(true);
    near(scene.evaluate().y, 0.75);
    assert_eq!(scene.channels(), 0);
}
