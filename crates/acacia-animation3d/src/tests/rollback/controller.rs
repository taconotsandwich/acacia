use super::*;
use crate::clip::{AnimationClip3D, AnimationClipLoader3D, BoneTrack, RootMotionTrack};
use crate::curve::{AnimationCurve, InterpolationMode, Keyframe};
use crate::graph::descriptor::*;
use crate::graph::eval::{
    ChannelCommand, ChannelPlayback, FollowOnOptions, PlayChannel, PlayStateOptions, SeekEvents,
    StateTarget,
};
use crate::graph::node::GraphNode;
use crate::montage::{
    BlendCurve, BlendParams, Montage, MontageInstance, MontageLoader, MontagePhase, MontageSection,
};
use crate::morph::{MorphTrack, MorphWeights};
use crate::skinning::SkinningData;
use crate::systems::{
    AnimationEvalOptions, AnimationEvalTargets, evaluate_single_entity_with_outputs,
};
use crate::tags::{AnimationTag, TagPayload, TagPayloadValue};
use acacia_core::playback::{
    PlaybackContribution, PlaybackHandle, PlaybackOwner, PlaybackResult, PlaybackStatus,
    PlaybackStop, PlaybackTable,
};
use acacia_loader::{AssetServer, Handle};
use glam::{Mat4, Quat, Vec3};

fn curve<T: Serialize>(a: T, b: T) -> AnimationCurve<T> {
    AnimationCurve::new(
        vec![
            Keyframe {
                time: 0.0,
                value: a,
            },
            Keyframe {
                time: 5.0,
                value: b,
            },
        ],
        InterpolationMode::Linear,
    )
}

struct Fixture {
    skeleton: Skeleton,
    animator: Animator3D,
    server: AssetServer,
    graph: Arc<AnimationGraph>,
}

fn fixture() -> Fixture {
    let skeleton_id = AssetId::new();
    let clips = [AssetId::new(), AssetId::new()];
    let mut server = AssetServer::new();
    let skeleton = Skeleton::new(
        vec!["root".into()],
        vec![-1],
        vec![BoneTransform::IDENTITY],
        vec![Mat4::IDENTITY],
    );
    server.register_loader(crate::skeleton::SkeletonLoader);
    crate::test_assets::load(&mut server, skeleton_id, &skeleton);
    server.register_loader(AnimationClipLoader3D);
    server.register_loader(MontageLoader);
    for (index, clip_id) in clips.into_iter().enumerate() {
        let mut clip = AnimationClip3D::new(skeleton_id, 5.0, 30.0);
        clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
            bone_index: 0,
            translations: curve(Vec3::ZERO, Vec3::X * (index + 1) as f32),
            rotations: curve(Quat::IDENTITY, Quat::from_rotation_y(index as f32)),
            scales: curve(Vec3::ONE, Vec3::ONE),
        });
        clip.tracks.resident_mut().unwrap().morphs.push(MorphTrack {
            target_name: "Smile".into(),
            weights: curve(0.0, 1.0),
        });
        clip.root_motion = Some(RootMotionTrack {
            translations: curve(Vec3::ZERO, Vec3::Z),
            rotations: curve(Quat::IDENTITY, Quat::IDENTITY),
        });
        clip.tags.push(AnimationTag {
            name: "active".into(),
            start_time: 0.1,
            end_time: 1.0,
            payload: TagPayload::None,
        });
        crate::test_assets::load(&mut server, clip_id, &clip);
    }
    let id = AnimationNodeId;
    let graph = compile_descriptor(&AnimationGraphDescriptor {
        skeleton_id,
        parameters: vec![
            AnimationParameterDescriptor {
                id: AnimationParameterId(1),
                name: "switch".into(),
                default_value: AnimationParameterDefault::Bool(false),
            },
            AnimationParameterDescriptor {
                id: AnimationParameterId(2),
                name: "target".into(),
                default_value: AnimationParameterDefault::Vec3(Vec3::new(2.0, 1.0, 4.0)),
            },
        ],
        slots: vec![AnimationSlotDescriptor {
            id: AnimationSlotId(1),
            name: "overlay".into(),
        }],
        nodes: vec![
            AnimationNodeDescriptor::Clip {
                id: id(1),
                clip: clips[0].into(),
                speed_parameter: None,
            },
            AnimationNodeDescriptor::Clip {
                id: id(2),
                clip: clips[1].into(),
                speed_parameter: None,
            },
            AnimationNodeDescriptor::StateMachine {
                id: id(3),
                states: vec![
                    AnimationStateDescriptor {
                        name: "a".into(),
                        pose: id(1),
                        tags: vec![],
                    },
                    AnimationStateDescriptor {
                        name: "b".into(),
                        pose: id(2),
                        tags: vec![],
                    },
                ],
                transitions: vec![AnimationTransitionDescriptor {
                    source: AnimationTransitionSourceDescriptor::State("a".into()),
                    target: "b".into(),
                    condition: AnimationConditionDescriptor::Bool {
                        parameter: AnimationParameterId(1),
                        expected: true,
                    },
                    duration: 1.0,
                    priority: 0,
                    interruptible: true,
                }],
            },
            AnimationNodeDescriptor::Inertialize {
                id: id(4),
                input: id(3),
                duration: 0.5,
            },
            AnimationNodeDescriptor::MontageSlot {
                id: id(5),
                slot: AnimationSlotId(1),
                source: id(4),
                mask: None,
            },
            AnimationNodeDescriptor::LookAt {
                id: id(6),
                input: id(5),
                config: AnimationLookAtDescriptor {
                    bone_chain: vec![0],
                    chain_weights: vec![1.0],
                    target_parameter: AnimationParameterId(2),
                    clamp_horizontal: 45.0,
                    clamp_vertical: 30.0,
                    speed: 2.0,
                },
            },
        ],
        output: id(6),
    })
    .unwrap();
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    assert!(handle.set_loaded(graph));
    let graph = handle.get().unwrap();
    let mut animator = Animator3D::from_graph_handle(handle);
    let montage_id = AssetId::new();
    let montage = Montage {
        slot: "overlay".into(),
        duration: 5.0,
        root_motion: true,
        tags: vec![],
        blend_in: BlendParams {
            duration: 0.4,
            curve: BlendCurve::Linear,
        },
        blend_out: BlendParams {
            duration: 0.5,
            curve: BlendCurve::Linear,
        },
        blend_out_trigger: 0.2,
        sections: vec![MontageSection {
            name: "loop".into(),
            clip: clips[1].into(),
            clip_start: 0.0,
            clip_end: 3.0,
            next_section: Some("loop".into()),
            speed: 1.0,
        }],
    };
    crate::test_assets::load(&mut server, montage_id, &montage);
    animator.play_montage(
        &montage,
        montage_id,
        crate::montage::MontagePlayOptions {
            speed: 0.8,
            ..crate::montage::MontagePlayOptions::new(crate::montage::SlotReplacement::BlendOut)
        },
    );
    Fixture {
        skeleton,
        animator,
        server,
        graph,
    }
}

fn advance(fixture: &mut Fixture) -> Vec<u8> {
    let mut pose = PoseOutput::new(1);
    let mut skin = SkinningData {
        matrices: vec![Mat4::IDENTITY],
    };
    let mut root = crate::root_motion::RootMotionDelta::default();
    let mut morphs = MorphWeights::default();
    evaluate_single_entity_with_outputs(
        &fixture.skeleton,
        &fixture.graph,
        &mut fixture.animator,
        AnimationEvalTargets {
            pose_output: &mut pose,
            skinning: &mut skin,
            root_motion: Some(&mut root),
            morph_weights: Some(&mut morphs),
        },
        AnimationEvalOptions {
            dt: 0.1,
            asset_server: Some(&fixture.server),
        },
        Entity::new(1, 1),
    );
    acacia_binary::typed_payload::encode(
        "test.outputs",
        &(
            pose.local_transforms,
            root,
            morphs.weights,
            fixture.animator.capture_state().unwrap(),
        ),
    )
    .unwrap()
}

#[test]
fn controller_restore_replays_transition_montage_and_look_at_exactly() {
    let mut f = fixture();
    advance(&mut f);
    f.animator
        .parameters
        .set_bool(&f.graph.parameter_layout, "switch", true);
    advance(&mut f);
    advance(&mut f);
    let bytes = f.animator.capture_state().unwrap().to_bytes().unwrap();
    let checkpoint = AnimatorState::from_bytes(&bytes).unwrap();
    assert_eq!(checkpoint.to_bytes().unwrap(), bytes);
    let expected: Vec<_> = (0..16).map(|_| advance(&mut f)).collect();
    f.animator.speed = 4.0;
    f.animator
        .stop_playback(PlaybackHandle::from_raw(1), PlaybackStop::BlendOut);
    f.animator.restore_state(&checkpoint).unwrap();
    let actual: Vec<_> = (0..16).map(|_| advance(&mut f)).collect();
    assert_eq!(actual, expected);
}

#[test]
fn restore_replays_outgoing_fades_results_and_overrides_exactly() {
    let mut f = fixture();
    advance(&mut f);
    let cancelled = PlaybackHandle::from_raw(1);
    f.animator.stop_playback(cancelled, PlaybackStop::BlendOut);
    let checkpoint = f.animator.capture_state().unwrap();
    let state = f.animator.playback_status(cancelled);
    assert_eq!(state.result, PlaybackResult::Cancelled);
    assert_eq!(state.contribution, PlaybackContribution::Outgoing);
    let bytes = checkpoint.to_bytes().unwrap();
    assert_eq!(
        AnimatorState::from_bytes(&bytes)
            .unwrap()
            .to_bytes()
            .unwrap(),
        bytes
    );

    let expected: Vec<_> = (0..16).map(|_| advance(&mut f)).collect();
    assert_eq!(
        f.animator.playback_status(cancelled).contribution,
        PlaybackContribution::None
    );
    f.animator.release_playback(cancelled);
    assert_eq!(
        f.animator.playback_status(cancelled),
        PlaybackStatus::UNKNOWN
    );

    f.animator.restore_state(&checkpoint).unwrap();
    assert_eq!(f.animator.playback_status(cancelled), state);
    assert_eq!(f.animator.outgoing_montages().len(), 1);
    let actual: Vec<_> = (0..16).map(|_| advance(&mut f)).collect();
    assert_eq!(actual, expected);
}

fn fixture_state(state: u16) -> StateTarget {
    StateTarget { machine: 3, state }
}

fn round_trips(checkpoint: &AnimatorState) {
    let bytes = checkpoint.to_bytes().unwrap();
    assert_eq!(
        AnimatorState::from_bytes(&bytes)
            .unwrap()
            .to_bytes()
            .unwrap(),
        bytes
    );
}

#[test]
fn restore_replays_a_played_fade_and_its_follow_on_exactly() {
    let mut f = fixture();
    advance(&mut f);
    let played = f.animator.play_state(
        fixture_state(1),
        PlayStateOptions {
            fade: 0.3,
            ..PlayStateOptions::default()
        },
    );
    let follow = f
        .animator
        .then_state(played, fixture_state(0), FollowOnOptions::default());
    advance(&mut f);
    f.animator
        .seek_state(fixture_state(1), 0.5, SeekEvents::Silent);

    // The fade is running, which a machine's active transition index reads as
    // no authored transition.
    let checkpoint = f.animator.capture_state().unwrap();
    round_trips(&checkpoint);
    let status = f.animator.playback_status(played);
    assert_eq!(status.contribution, PlaybackContribution::Active);
    let expected: Vec<_> = (0..16).map(|_| advance(&mut f)).collect();

    f.animator.restore_state(&checkpoint).unwrap();
    assert_eq!(f.animator.playback_status(played), status);
    assert_eq!(
        f.animator.playback_status(follow).result,
        PlaybackResult::Active
    );
    let actual: Vec<_> = (0..16).map(|_| advance(&mut f)).collect();
    assert_eq!(actual, expected);
}

#[test]
fn restore_replays_a_request_still_queued_exactly() {
    let mut f = fixture();
    advance(&mut f);
    let played = f
        .animator
        .play_state(fixture_state(1), PlayStateOptions::default());
    let checkpoint = f.animator.capture_state().unwrap();
    round_trips(&checkpoint);
    let expected: Vec<_> = (0..16).map(|_| advance(&mut f)).collect();
    assert_eq!(
        f.animator.playback_status(played).contribution,
        PlaybackContribution::Active
    );

    f.animator.restore_state(&checkpoint).unwrap();
    assert_eq!(
        f.animator.playback_status(played).contribution,
        PlaybackContribution::None
    );
    let actual: Vec<_> = (0..16).map(|_| advance(&mut f)).collect();
    assert_eq!(actual, expected);
}

#[test]
fn a_handle_issued_after_a_checkpoint_is_issued_again_after_restore() {
    let mut f = fixture();
    advance(&mut f);
    let checkpoint = f.animator.capture_state().unwrap();
    let first = f.animator.issue_playback();
    f.animator.restore_state(&checkpoint).unwrap();
    assert_eq!(f.animator.issue_playback(), first);
}

#[test]
fn parameter_overrides_survive_a_snapshot_and_still_leave_with_their_owner() {
    let mut f = fixture();
    advance(&mut f);
    let owner = PlaybackOwner::from_raw(5);
    assert!(
        f.animator
            .set_owned_parameter(owner, "switch", ParameterValue::Bool(true))
    );
    let bytes = f.animator.capture_state().unwrap().to_bytes().unwrap();
    f.animator.release_owner(owner);
    assert!(!f.animator.parameters.bool_val(0));

    f.animator
        .restore_state(&AnimatorState::from_bytes(&bytes).unwrap())
        .unwrap();
    assert!(f.animator.parameters.bool_val(0));
    f.animator.release_owner(owner);
    assert!(!f.animator.parameters.bool_val(0));
}

#[test]
fn malformed_or_different_graph_state_never_partially_restores() {
    let mut f = fixture();
    advance(&mut f);
    let saved = f.animator.capture_state().unwrap();
    let before = saved.to_bytes().unwrap();
    for mutate in [
        |s: &mut AnimatorState| s.state.clear(),
        |s: &mut AnimatorState| s.speed = f32::NAN,
        |s: &mut AnimatorState| s.parameters.vec3s.clear(),
        |s: &mut AnimatorState| s.graph_identity ^= 1,
        |s: &mut AnimatorState| s.montages.get_mut("overlay").unwrap().section_links[0] = Some(999),
        |s: &mut AnimatorState| s.playbacks = PlaybackTable::new(),
        |s: &mut AnimatorState| {
            s.runtime.state_machine_channels.insert(
                3,
                PlayChannel {
                    active: Some(ChannelPlayback {
                        handle: PlaybackHandle::from_raw(9999),
                        state: 0,
                        ended: false,
                    }),
                    ..PlayChannel::default()
                },
            );
        },
        |s: &mut AnimatorState| {
            s.runtime.state_machine_channels.insert(
                3,
                PlayChannel {
                    commands: vec![ChannelCommand::PlayNow {
                        handle: PlaybackHandle::from_raw(1),
                        state: 0,
                        options: PlayStateOptions {
                            fade: f32::NAN,
                            ..PlayStateOptions::default()
                        },
                    }],
                    ..PlayChannel::default()
                },
            );
        },
        |s: &mut AnimatorState| {
            s.montages.get_mut("overlay").unwrap().phase = MontagePhase::BlendOut
        },
        |s: &mut AnimatorState| {
            let overlay = s.montages.get("overlay").unwrap().clone();
            s.outgoing_montages.push(OutgoingMontage {
                slot: "overlay".into(),
                instance: overlay,
            });
        },
        |s: &mut AnimatorState| {
            let overlay = s.montages.remove("overlay").unwrap();
            s.outgoing_montages.push(OutgoingMontage {
                slot: "overlay".into(),
                instance: MontageInstance {
                    phase: MontagePhase::BlendOut,
                    blend_out_from: f32::NAN,
                    ..overlay
                },
            });
        },
    ] {
        let mut bad = saved.clone();
        mutate(&mut bad);
        assert!(f.animator.restore_state(&bad).is_err());
        assert_eq!(
            f.animator.capture_state().unwrap().to_bytes().unwrap(),
            before
        );
    }
    assert!(AnimatorState::from_bytes(&before[..before.len() - 1]).is_err());
    let mut trailing = before.clone();
    trailing.push(0);
    assert!(AnimatorState::from_bytes(&trailing).is_err());
    let mut newer = saved.clone();
    newer.version += 1;
    assert!(AnimatorState::from_bytes(&newer.to_bytes().unwrap()).is_err());
}

#[test]
fn canonical_maps_and_tag_events_ignore_insertion_order() {
    let mut f = fixture();
    advance(&mut f);
    let mut first = f.animator.capture_state().unwrap();
    let mut second = first.clone();
    let tags = |reverse: bool| {
        let mut items = vec!["a", "b", "c"];
        if reverse {
            items.reverse();
        }
        items
            .into_iter()
            .map(|name| AnimationTag {
                name: name.into(),
                start_time: 0.0,
                end_time: 1.0,
                payload: TagPayload::Map(
                    [(name.into(), TagPayloadValue::Int(42))]
                        .into_iter()
                        .collect(),
                ),
            })
            .collect::<Vec<_>>()
    };
    fn sample(tags: &[AnimationTag]) -> crate::tags::AnimationTagSample<'_> {
        crate::tags::AnimationTagSample {
            tags,
            previous_cursor: 0.0,
            cursor: 0.5,
            duration: 1.0,
            loop_mode: crate::clip::LoopMode::Once,
        }
    }
    let a = first.tags.update_many([sample(&tags(false))]);
    let b = second.tags.update_many([sample(&tags(true))]);
    assert_eq!(
        a.iter().map(|event| &event.0).collect::<Vec<_>>(),
        b.iter().map(|event| &event.0).collect::<Vec<_>>()
    );
    assert_eq!(first.to_bytes().unwrap(), second.to_bytes().unwrap());
    assert_eq!(
        first
            .tags
            .force_exit_all()
            .iter()
            .map(|event| &event.0)
            .collect::<Vec<_>>(),
        second
            .tags
            .force_exit_all()
            .iter()
            .map(|event| &event.0)
            .collect::<Vec<_>>()
    );
}

#[test]
fn a_running_transition_must_be_the_active_one() {
    let mut f = fixture();
    let offset = f
        .graph
        .nodes
        .iter()
        .find_map(|node| match node {
            GraphNode::StateMachine { state_offset, .. } => Some(*state_offset as usize),
            _ => None,
        })
        .unwrap();
    // The machine's target state is at +4 and its active transition at +14.
    let field = |state: &AnimatorState, at: usize| {
        u16::from_le_bytes(
            state.state[offset + at..offset + at + 2]
                .try_into()
                .unwrap(),
        )
    };
    let with = |state: &AnimatorState, at: usize, value: u16| {
        let mut state = state.clone();
        state.state[offset + at..offset + at + 2].copy_from_slice(&value.to_le_bytes());
        state
    };
    let spawn = f.animator.capture_state().unwrap();
    f.animator
        .parameters
        .set_bool(&f.graph.parameter_layout, "switch", true);
    advance(&mut f);
    let running = f.animator.capture_state().unwrap();
    assert_eq!((field(&running, 4), field(&running, 14)), (1, 0));
    let before = running.to_bytes().unwrap();
    for bad in [
        with(&running, 14, 1),
        with(&running, 14, 7),
        with(&running, 14, u16::MAX),
        // Transition 0 leads to state 1, not state 0.
        with(&running, 4, 0),
    ] {
        assert!(f.animator.restore_state(&bad).is_err());
        assert_eq!(
            f.animator.capture_state().unwrap().to_bytes().unwrap(),
            before
        );
    }
    for _ in 0..20 {
        advance(&mut f);
    }
    let settled = f.animator.capture_state().unwrap();
    assert_eq!(
        (field(&settled, 4), field(&settled, 14)),
        (u16::MAX, u16::MAX)
    );
    // Outside a transition the active index is never read.
    for good in [
        with(&spawn, 14, 7),
        spawn,
        with(&settled, 14, 7),
        settled,
        running,
    ] {
        f.animator.restore_state(&good).unwrap();
    }
}
