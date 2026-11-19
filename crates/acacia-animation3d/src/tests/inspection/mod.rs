//! What a reading of a running animator says, taken by the real schedule.

use acacia_app::{App, MinimalPlugins, Time};
use acacia_core::playback::{
    PlaybackContribution, PlaybackHistoryEntry, PlaybackHistoryEvent, PlaybackOwner, PlaybackPhase,
    PlaybackResult, PlaybackStop,
};
use acacia_ecs::{Entity, FrameExecution};
use acacia_loader::{AssetServer, Handle};
use glam::{Mat4, Vec3};

use super::*;
use crate::clip::{AnimationClip3D, BoneTrack, LoopMode};
use crate::components::{Animator3D, PoseOutput, SkeletonRef};
use crate::curve::{AnimationCurve, InterpolationMode, Keyframe};
use crate::graph::descriptor::*;
use crate::graph::eval::{FollowOnOptions, PlayRestart, PlayStateOptions, StateTarget};
use crate::montage::{
    BlendCurve, BlendParams, Montage, MontagePlayOptions, MontageSection, SlotReplacement,
};
use crate::runtime_plugin::AnimationRuntimePlugin;
use crate::skeleton::{BoneTransform, Skeleton};
use crate::skinning::SkinningData;

mod history;
mod montages;
mod preview;

/// Every update advances by this binary fraction, so cursors add up exactly.
const DT: f32 = 0.125;
const IDLE_NODE: u32 = 1;
const JUMP_NODE: u32 = 2;
const FALL_NODE: u32 = 3;
const CHANNEL: u32 = 10;
const SLOT_NODE: u32 = 11;
const SLOT: &str = "UpperBody";

const fn target(state: u16) -> StateTarget {
    StateTarget {
        channel: CHANNEL,
        state,
    }
}

/// Loops for a second.
const IDLE: StateTarget = target(0);
/// Plays once for half a second.
const JUMP: StateTarget = target(1);
/// Loops for a second.
const FALL: StateTarget = target(2);

struct Scene {
    app: App,
    entity: Entity,
    graph: AssetId,
    idle: AssetId,
    jump: AssetId,
    fall: AssetId,
}

fn ramp(server: &mut AssetServer, skeleton: AssetId, duration: f32, mode: LoopMode) -> AssetId {
    let id = AssetId::new();
    let mut clip = AnimationClip3D::new(skeleton, duration, 30.0);
    clip.loop_mode = mode;
    clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
        bone_index: 0,
        translations: AnimationCurve::new(
            vec![
                Keyframe {
                    time: 0.0,
                    value: Vec3::ZERO,
                },
                Keyframe {
                    time: duration,
                    value: Vec3::X,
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

fn descriptor(skeleton: AssetId, clips: [AssetId; 3]) -> AnimationGraphDescriptor {
    let clip = |id, clip: AssetId| AnimationNodeDescriptor::Clip {
        id: AnimationNodeId(id),
        clip: clip.into(),
        speed_parameter: None,
    };
    let state = |name: &str, pose| AnimationStateDescriptor {
        name: name.into(),
        pose: AnimationNodeId(pose),
        tags: Vec::new(),
    };
    AnimationGraphDescriptor {
        skeleton_id: skeleton,
        parameters: vec![
            AnimationParameterDescriptor {
                id: AnimationParameterId(1),
                name: "mix".into(),
                default_value: AnimationParameterDefault::Float(0.25),
            },
            AnimationParameterDescriptor {
                id: AnimationParameterId(2),
                name: "armed".into(),
                default_value: AnimationParameterDefault::Bool(false),
            },
            AnimationParameterDescriptor {
                id: AnimationParameterId(3),
                name: "stance".into(),
                default_value: AnimationParameterDefault::Int(4),
            },
            AnimationParameterDescriptor {
                id: AnimationParameterId(4),
                name: "aim".into(),
                default_value: AnimationParameterDefault::Vec3(Vec3::Y),
            },
        ],
        slots: vec![AnimationSlotDescriptor {
            id: AnimationSlotId(1),
            name: SLOT.into(),
        }],
        nodes: vec![
            clip(IDLE_NODE, clips[0]),
            clip(JUMP_NODE, clips[1]),
            clip(FALL_NODE, clips[2]),
            AnimationNodeDescriptor::PlaybackChannel {
                id: AnimationNodeId(CHANNEL),
                states: vec![
                    state("Idle", IDLE_NODE),
                    state("Jump", JUMP_NODE),
                    state("Fall", FALL_NODE),
                ],
            },
            AnimationNodeDescriptor::MontageSlot {
                id: AnimationNodeId(SLOT_NODE),
                slot: AnimationSlotId(1),
                source: AnimationNodeId(CHANNEL),
                mask: None,
            },
        ],
        output: AnimationNodeId(SLOT_NODE),
        source_nodes: Vec::new(),
    }
}

fn scene(inspected: bool) -> Scene {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationRuntimePlugin);
    if inspected {
        install_animation_inspection(&mut app);
    }
    let skeleton_id = AssetId::new();
    let server = app.world.resource_mut::<AssetServer>();
    let skeleton = crate::test_assets::load(
        server,
        skeleton_id,
        &Skeleton::new(
            vec!["root".into()],
            vec![-1],
            vec![BoneTransform::IDENTITY],
            vec![Mat4::IDENTITY],
        ),
    );
    let idle = ramp(server, skeleton_id, 1.0, LoopMode::Loop);
    let jump = ramp(server, skeleton_id, 0.5, LoopMode::Once);
    let fall = ramp(server, skeleton_id, 1.0, LoopMode::Loop);
    let compiled = compile_descriptor(&descriptor(skeleton_id, [idle, jump, fall])).unwrap();
    let graph = AssetId::new();
    let handle = Handle::new(graph);
    handle.set_loading();
    assert!(handle.set_loaded(compiled));
    let entity = app.world.spawn();
    app.world.insert(entity, SkeletonRef { skeleton });
    app.world
        .insert(entity, Animator3D::from_graph_handle(handle));
    app.world.insert(entity, PoseOutput::new(1));
    app.world.insert(
        entity,
        SkinningData {
            matrices: Vec::new(),
        },
    );
    Scene {
        app,
        entity,
        graph,
        idle,
        jump,
        fall,
    }
}

impl Scene {
    fn tick(&mut self, count: usize) {
        for _ in 0..count {
            self.app
                .world
                .resource_mut::<Time>()
                .advance_seconds_before_schedule(DT);
            self.app
                .schedule
                .run_frame(&mut self.app.world, FrameExecution::UpdateOnly);
        }
    }

    fn animator(&mut self) -> &mut Animator3D {
        self.app
            .world
            .get_component_mut::<Animator3D>(self.entity)
            .unwrap()
    }

    fn play_as(&mut self, target: StateTarget, fade: f32, owner: PlaybackOwner) -> PlaybackHandle {
        self.animator().play_state(
            target,
            PlayStateOptions {
                fade,
                curve: BlendCurve::Linear,
                owner,
                ..PlayStateOptions::default()
            },
        )
    }

    fn play(&mut self, target: StateTarget, fade: f32) -> PlaybackHandle {
        self.play_as(target, fade, PlaybackOwner::NONE)
    }

    fn reading(&self) -> AnimatorInspection {
        let id = self.app.world.get_entity_id(self.entity).unwrap();
        let recorder = self.app.world.resource::<AnimationInspectionRecorder>();
        let found = recorder.animators().find(|(entity, _)| *entity == id);
        found.expect("a reading of the animator").1.clone()
    }

    fn row(&self, handle: PlaybackHandle) -> PlaybackRow {
        let reading = self.reading();
        let found = reading.playbacks.iter().find(|row| row.handle == handle);
        found.expect("a row of the playback").clone()
    }

    fn history(&self) -> Vec<PlaybackHistoryEntry> {
        self.app
            .world
            .resource::<AnimationInspectionRecorder>()
            .history()
            .entries()
    }

    fn events(&self) -> Vec<PlaybackHistoryEvent> {
        self.history()
            .into_iter()
            .map(|entry| entry.event)
            .collect()
    }
}

fn near(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1e-4, "{actual} != {expected}");
}

#[test]
fn a_row_says_who_plays_what_and_how_far() {
    let mut scene = scene(true);
    scene.tick(1);
    let owner = PlaybackOwner::from_raw(9);
    let handle = scene.play_as(JUMP, 0.0, owner);
    scene.tick(1);

    let row = scene.row(handle);
    assert_eq!(row.owner, owner);
    assert_eq!(row.asset, Some(scene.jump));
    assert_eq!(row.source_node, Some(JUMP_NODE));
    assert_eq!(row.phase, PlaybackPhase::Playing);
    assert_eq!(row.result, PlaybackResult::Active);
    assert_eq!(row.contribution, PlaybackContribution::Active);
    near(row.time.unwrap(), DT);
    near(row.progress.unwrap(), DT / 0.5);

    scene.tick(3);
    let row = scene.row(handle);
    assert_eq!(row.phase, PlaybackPhase::Holding);
    assert_eq!(row.result, PlaybackResult::Completed);
    assert_eq!(row.contribution, PlaybackContribution::Active);
    near(row.time.unwrap(), 0.5);
    near(row.progress.unwrap(), 1.0);
}

#[test]
fn a_looping_playback_counts_each_pass_from_zero() {
    let mut scene = scene(true);
    let handle = scene.play(FALL, 0.0);
    scene.tick(10);
    near(scene.row(handle).progress.unwrap(), 0.25);
}

#[test]
fn a_queued_playback_names_what_it_will_play() {
    let mut scene = scene(true);
    let jump = scene.play(JUMP, 0.0);
    let fall = scene
        .animator()
        .then_state(jump, FALL, FollowOnOptions::default());
    scene.tick(1);

    let queued = scene.row(fall);
    assert_eq!(queued.phase, PlaybackPhase::Queued);
    assert_eq!(queued.asset, Some(scene.fall));
    assert_eq!(queued.source_node, Some(FALL_NODE));
    assert_eq!(queued.time, None);
    assert_eq!(queued.progress, None);

    scene.tick(4);
    assert_eq!(scene.row(fall).phase, PlaybackPhase::Playing);
    assert_eq!(scene.row(jump).phase, PlaybackPhase::Ended);
    assert_eq!(scene.row(jump).asset, Some(scene.jump));
}

#[test]
fn a_fade_shows_who_contributes_and_how_far_along() {
    let mut scene = scene(true);
    let idle = scene.play(IDLE, 0.0);
    scene.tick(1);
    let jump = scene.play(JUMP, 0.5);
    scene.tick(1);

    let reading = scene.reading();
    let [transition] = reading.blending.transitions.as_slice() else {
        panic!("one transition, not {:?}", reading.blending.transitions);
    };
    assert_eq!(transition.channel, CHANNEL);
    assert_eq!(transition.source_node, Some(CHANNEL));
    assert_eq!(
        (transition.from.as_str(), transition.to.as_str()),
        ("Idle", "Jump")
    );
    assert_eq!((transition.from_state, transition.to_state), (0, 1));
    near(transition.progress, 0.25);
    assert!(!transition.from_frozen_pose);
    assert!(!transition.interrupted);

    assert_eq!(scene.row(jump).phase, PlaybackPhase::BlendIn);
    near(scene.row(jump).progress.unwrap(), DT / 0.5);
    let outgoing = scene.row(idle);
    assert_eq!(outgoing.phase, PlaybackPhase::BlendOut);
    assert_eq!(outgoing.result, PlaybackResult::Interrupted);
    assert_eq!(outgoing.contribution, PlaybackContribution::Outgoing);
    assert_eq!(
        reading.blending.outgoing,
        [OutgoingContribution {
            handle: idle,
            asset: Some(scene.idle),
            weight: None,
        }]
    );

    let weight = |clip| {
        let found = reading.blending.clips.iter().find(|c| c.clip == clip);
        found.expect("a sampled clip").weight
    };
    near(weight(scene.idle), 0.75);
    near(weight(scene.jump), 0.25);
    assert_eq!(reading.blending.clips.len(), 2);

    scene.tick(3);
    let settled = scene.reading();
    assert!(settled.blending.transitions.is_empty());
    assert!(settled.blending.outgoing.is_empty());
    assert_eq!(settled.blending.clips.len(), 1);
    near(settled.blending.clips[0].weight, 1.0);
}

#[test]
fn a_play_during_a_fade_reads_as_interrupted() {
    let mut scene = scene(true);
    scene.play(IDLE, 0.0);
    scene.tick(1);
    scene.play(JUMP, 0.5);
    scene.tick(1);
    scene.play(FALL, 0.5);
    scene.tick(1);

    let reading = scene.reading();
    let [transition] = reading.blending.transitions.as_slice() else {
        panic!("one transition, not {:?}", reading.blending.transitions);
    };
    assert_eq!(
        (transition.from.as_str(), transition.to.as_str()),
        ("Jump", "Fall")
    );
    assert!(transition.from_frozen_pose);
    assert!(transition.interrupted);
    assert!(
        scene
            .events()
            .contains(&PlaybackHistoryEvent::TransitionInterrupted {
                channel: CHANNEL,
                from: "Jump".into(),
                to: "Fall".into(),
            })
    );
}

#[test]
fn a_state_restarting_itself_from_rest_is_no_interruption() {
    let mut scene = scene(true);
    scene.play(FALL, 0.0);
    scene.tick(2);
    scene.animator().play_state(
        FALL,
        PlayStateOptions {
            fade: 0.5,
            restart: PlayRestart::Restart,
            ..PlayStateOptions::default()
        },
    );
    scene.tick(1);

    let reading = scene.reading();
    let [transition] = reading.blending.transitions.as_slice() else {
        panic!("one transition, not {:?}", reading.blending.transitions);
    };
    assert_eq!(transition.from_state, transition.to_state);
    assert!(transition.from_frozen_pose);
    assert!(!transition.interrupted);
    assert!(
        scene
            .events()
            .contains(&PlaybackHistoryEvent::TransitionStarted {
                channel: CHANNEL,
                from: "Fall".into(),
                to: "Fall".into(),
            })
    );
}

#[test]
fn active_nodes_are_those_of_the_states_that_ran() {
    let mut scene = scene(true);
    scene.play(IDLE, 0.0);
    scene.tick(1);
    let active = |scene: &Scene| {
        let mut nodes: Vec<u32> = scene
            .reading()
            .pose_graph
            .active_nodes
            .iter()
            .map(|node| node.source_node)
            .collect();
        nodes.sort_unstable();
        nodes
    };
    assert_eq!(active(&scene), [IDLE_NODE, CHANNEL, SLOT_NODE]);

    scene.play(JUMP, 0.5);
    scene.tick(1);
    assert_eq!(active(&scene), [IDLE_NODE, JUMP_NODE, CHANNEL, SLOT_NODE]);

    scene.play(FALL, 0.5);
    scene.tick(1);
    assert_eq!(active(&scene), [FALL_NODE, CHANNEL, SLOT_NODE]);

    let reading = scene.reading();
    let kind = |id| {
        let found = reading.pose_graph.active_nodes.iter();
        let found = found.into_iter().find(|node| node.source_node == id);
        found.expect("an active node").kind.clone()
    };
    assert_ne!(kind(CHANNEL), kind(FALL_NODE));
    let [channel] = reading.pose_graph.channels.as_slice() else {
        panic!("one channel, not {:?}", reading.pose_graph.channels);
    };
    assert_eq!(channel.channel, CHANNEL);
    assert_eq!(channel.source_node, Some(CHANNEL));
    assert_eq!(channel.state_name, "Jump");
}

#[test]
fn a_reading_carries_parameter_values_by_name() {
    let mut scene = scene(true);
    let layout = scene.animator().parameter_layout.clone();
    assert!(scene.animator().set_float(&layout, "mix", 0.75));
    assert!(scene.animator().set_bool(&layout, "armed", true));
    scene.animator().speed = 0.5;
    scene.tick(1);

    let reading = scene.reading();
    assert_eq!(
        reading.pose_graph.parameters,
        [
            ParameterInspection {
                name: "aim".into(),
                value: ParameterValue::Vec3([0.0, 1.0, 0.0]),
            },
            ParameterInspection {
                name: "armed".into(),
                value: ParameterValue::Bool(true),
            },
            ParameterInspection {
                name: "mix".into(),
                value: ParameterValue::Float(0.75),
            },
            ParameterInspection {
                name: "stance".into(),
                value: ParameterValue::Int(4),
            },
        ]
    );
    assert_eq!(reading.pose_graph.speed, 0.5);
}

#[test]
fn a_reading_names_the_graph_and_the_revision_it_ran() {
    let mut scene = scene(true);
    scene.tick(1);
    let reading = scene.reading();
    assert_eq!(reading.graph, scene.graph);
    let animator = scene.animator();
    let running = animator.graph_instance.graph.get().unwrap();
    assert_eq!(reading.graph_revision, Some(running.revision().unwrap()));
}

#[test]
fn a_graph_revision_follows_what_evaluation_reads() {
    let skeleton = AssetId::new();
    let clips = [AssetId::new(), AssetId::new(), AssetId::new()];
    let revision = |clips| {
        compile_descriptor(&descriptor(skeleton, clips))
            .unwrap()
            .revision()
            .unwrap()
    };
    assert_eq!(revision(clips), revision(clips));
    assert_ne!(
        revision(clips),
        revision([AssetId::new(), clips[1], clips[2]])
    );
}

#[test]
fn an_animator_already_running_at_the_install_is_read() {
    let mut scene = scene(false);
    scene.tick(1);
    install_animation_inspection(&mut scene.app);
    scene.tick(1);
    assert_eq!(scene.reading().graph, scene.graph);
    assert_eq!(scene.reading().blending.clips.len(), 1);
}

#[test]
fn reading_an_animator_does_not_change_it() {
    let (mut read, mut unread) = (scene(true), scene(false));
    for scene in [&mut read, &mut unread] {
        scene.play(IDLE, 0.0);
        scene.tick(2);
        scene.play(JUMP, 0.25);
        scene.tick(1);
        scene.play(FALL, 0.25);
        scene.tick(5);
    }
    let pose = |scene: &Scene| {
        let pose = scene.app.world.get::<PoseOutput>(scene.entity).unwrap();
        pose.local_transforms[0].translation
    };
    assert_eq!(pose(&read), pose(&unread));
    assert_eq!(
        read.animator().graph_instance.state,
        unread.animator().graph_instance.state
    );
}
