use super::*;
use crate::clip::{AnimationClip3D, AnimationClip3DLoader, BoneTrack, RootMotionTrack};
use crate::graph::descriptor::*;
use crate::graph::eval::ChannelCommand;
use crate::graph::eval::ChannelPlayback;
use crate::graph::eval::PlayChannel;
use crate::graph::node::GraphNode;
use crate::montage::BlendParams;
use crate::montage::Montage3D;
use crate::montage::Montage3DLoader;
use crate::montage::MontageInstance;
use crate::montage::MontagePhase;
use crate::montage::MontageSection3D;
use crate::morph::{MorphTrack, MorphWeights};
use crate::skinning::SkinningData;
use crate::systems::evaluation::{AnimationEvalOptions, AnimationEvalTargets, evaluate_single_entity_with_outputs};
use acacia_animation_core::{
    AnimationNodeId, AnimationParameterDescriptor, AnimationParameterId, AnimationSeekEvents, AnimationSlotDescriptor,
    AnimationSlotId, AnimationTag, FollowOnOptions, PlayStateOptions, StateTarget, TagPayload,
};
use acacia_core::__private::playback::handle_from_raw;
use acacia_core::playback::{PlaybackContribution, PlaybackResult, PlaybackStatus, PlaybackStop, PlaybackTable};
use acacia_curve::{Curve, CurveInterpolation, CurveKey, Ease};
use acacia_loader::{AssetServer, Handle};
use acacia_value::Value;
use glam::{Mat4, Quat, Vec3};

fn curve<T: Serialize + acacia_curve::CurveValue>(a: T, b: T) -> Curve<T> {
    Curve::new(
        vec![CurveKey::new(0.0, a), CurveKey::new(5.0, b)],
        CurveInterpolation::Linear,
    )
    .unwrap()
}

struct Fixture {
    skeleton: Skeleton3D,
    animator: Animator3D,
    server: AssetServer,
    graph: Arc<AnimationGraph3D>,
}

fn fixture() -> Fixture {
    let skeleton_id = AssetId::new();
    let clips = [AssetId::new(), AssetId::new()];
    let mut server = AssetServer::new();
    let skeleton = Skeleton3D::new(
        vec!["root".into()],
        vec![-1],
        vec![BoneTransform::IDENTITY],
        vec![Mat4::IDENTITY],
    );
    server.register_loader(crate::skeleton::Skeleton3DLoader);
    crate::test_assets::load(&mut server, skeleton_id, &skeleton);
    server.register_loader(AnimationClip3DLoader);
    server.register_loader(Montage3DLoader);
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
        clip.tags.push(acacia_animation_core::engine::animation_tag_new(
            "active".into(),
            0.1,
            1.0,
            TagPayload::None,
        ));
        crate::test_assets::load(&mut server, clip_id, &clip);
    }
    let id = AnimationNodeId;
    let graph = compile_descriptor(&AnimationGraphDescriptor {
        source_nodes: Vec::new(),
        skeleton_id,
        parameters: vec![
            AnimationParameterDescriptor::bool(AnimationParameterId(1), "switch", false),
            AnimationParameterDescriptor::vec3(AnimationParameterId(2), "target", Vec3::new(2.0, 1.0, 4.0)),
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
            AnimationNodeDescriptor::PlaybackChannel {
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
                config: AnimationLookAtNodeDescriptor {
                    bone_chain: vec![0],
                    chain_weights: vec![1.0],
                    target_parameter: AnimationParameterId(2),
                    clamp_horizontal: 45_f32.to_radians(),
                    clamp_vertical: 30_f32.to_radians(),
                    speed: 2.0,
                },
            },
        ],
        output: id(6),
    })
    .unwrap();
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(&handle, graph));
    let graph = handle.get().unwrap();
    let mut animator = Animator3D::from_graph_handle(handle);
    let montage_id = AssetId::new();
    let montage = Montage3D {
        slot: "overlay".into(),
        duration: 5.0,
        root_motion: true,
        interruption: Default::default(),
        blend_in: BlendParams {
            duration: 0.4,
            curve: Ease::Linear,
        },
        blend_out: BlendParams {
            duration: 0.5,
            curve: Ease::Linear,
        },
        blend_out_trigger: 0.2,
        sections: vec![MontageSection3D {
            name: "loop".into(),
            clip: clips[1].into(),
            clip_start: 0.0,
            clip_end: 3.0,
            next_section: Some("loop".into()),
            speed: 1.0,
            tags: Vec::new(),
        }],
    };
    crate::test_assets::load(&mut server, montage_id, &montage);
    animator.play_loaded_montage(
        &montage,
        montage_id,
        crate::montage::MontagePlayOptions {
            speed: 0.8,
            ..crate::montage::MontagePlayOptions::new(acacia_animation_core::SlotReplacement::BlendOut)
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
    blend_to_second_state(&mut f);
    advance(&mut f);
    advance(&mut f);
    let bytes = f.animator.capture_state().unwrap().to_bytes().unwrap();
    let checkpoint = AnimatorState::from_bytes(&bytes).unwrap();
    assert_eq!(checkpoint.to_bytes().unwrap(), bytes);
    let expected: Vec<_> = (0..16).map(|_| advance(&mut f)).collect();
    f.animator.speed = 4.0;
    f.animator.stop_playback(handle_from_raw(1), PlaybackStop::BlendOut);
    f.animator.restore_state(&checkpoint).unwrap();
    let actual: Vec<_> = (0..16).map(|_| advance(&mut f)).collect();
    assert_eq!(actual, expected);
}

#[test]
fn restore_replays_outgoing_fades_results_and_overrides_exactly() {
    let mut f = fixture();
    advance(&mut f);
    let cancelled = handle_from_raw(1);
    f.animator.stop_playback(cancelled, PlaybackStop::BlendOut);
    let checkpoint = f.animator.capture_state().unwrap();
    let state = f.animator.query_playback(cancelled);
    assert_eq!(state.result, PlaybackResult::Cancelled);
    assert_eq!(state.contribution, PlaybackContribution::Outgoing);
    let bytes = checkpoint.to_bytes().unwrap();
    assert_eq!(AnimatorState::from_bytes(&bytes).unwrap().to_bytes().unwrap(), bytes);

    let expected: Vec<_> = (0..16).map(|_| advance(&mut f)).collect();
    assert_eq!(
        f.animator.query_playback(cancelled).contribution,
        PlaybackContribution::None
    );
    f.animator.release_playback(cancelled);
    assert_eq!(f.animator.query_playback(cancelled), PlaybackStatus::UNKNOWN);

    f.animator.restore_state(&checkpoint).unwrap();
    assert_eq!(f.animator.query_playback(cancelled), state);
    assert_eq!(f.animator.outgoing_montages().len(), 1);
    let actual: Vec<_> = (0..16).map(|_| advance(&mut f)).collect();
    assert_eq!(actual, expected);
}

fn fixture_state(state: u16) -> StateTarget {
    StateTarget { channel: 3, state }
}

fn blend_to_second_state(f: &mut Fixture) {
    f.animator.play_state_target(
        fixture_state(1),
        PlayStateOptions {
            fade: 1.0,
            ..PlayStateOptions::default()
        },
    );
}

fn round_trips(checkpoint: &AnimatorState) {
    let bytes = checkpoint.to_bytes().unwrap();
    assert_eq!(AnimatorState::from_bytes(&bytes).unwrap().to_bytes().unwrap(), bytes);
}

#[test]
fn restore_replays_a_played_fade_and_its_follow_on_exactly() {
    let mut f = fixture();
    advance(&mut f);
    let played = f.animator.play_state_target(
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
        .seek_state_target(fixture_state(1), 0.5, AnimationSeekEvents::Silent);

    let checkpoint = f.animator.capture_state().unwrap();
    round_trips(&checkpoint);
    let status = f.animator.query_playback(played);
    assert_eq!(status.contribution, PlaybackContribution::Active);
    let expected: Vec<_> = (0..16).map(|_| advance(&mut f)).collect();

    f.animator.restore_state(&checkpoint).unwrap();
    assert_eq!(f.animator.query_playback(played), status);
    assert_eq!(f.animator.query_playback(follow).result, PlaybackResult::Active);
    let actual: Vec<_> = (0..16).map(|_| advance(&mut f)).collect();
    assert_eq!(actual, expected);
}

#[test]
fn restore_replays_a_request_still_queued_exactly() {
    let mut f = fixture();
    advance(&mut f);
    let played = f
        .animator
        .play_state_target(fixture_state(1), PlayStateOptions::default());
    let checkpoint = f.animator.capture_state().unwrap();
    round_trips(&checkpoint);
    let expected: Vec<_> = (0..16).map(|_| advance(&mut f)).collect();
    assert_eq!(
        f.animator.query_playback(played).contribution,
        PlaybackContribution::Active
    );

    f.animator.restore_state(&checkpoint).unwrap();
    assert_eq!(
        f.animator.query_playback(played).contribution,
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
    let owner = acacia_core::engine::playback_owner_from_raw(5);
    assert!(f.animator.set_owned_parameter(owner, "switch", Value::Bool(true)));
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
        |s: &mut AnimatorState| {
            acacia_animation_core::engine::animation_parameters_vec3s_mut(&mut s.parameters).clear()
        },
        |s: &mut AnimatorState| s.graph_identity ^= 1,
        |s: &mut AnimatorState| s.montages.get_mut("overlay").unwrap().section_links[0] = Some(999),
        |s: &mut AnimatorState| s.playbacks = PlaybackTable::new(),
        |s: &mut AnimatorState| {
            s.runtime.playback_channels.insert(
                3,
                PlayChannel {
                    active: Some(ChannelPlayback {
                        handle: handle_from_raw(9999),
                        state: 0,
                        ended: false,
                    }),
                    ..PlayChannel::default()
                },
            );
        },
        |s: &mut AnimatorState| {
            s.runtime.playback_channels.insert(
                3,
                PlayChannel {
                    commands: vec![ChannelCommand::PlayNow {
                        handle: handle_from_raw(1),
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
        |s: &mut AnimatorState| s.montages.get_mut("overlay").unwrap().phase = MontagePhase::BlendOut,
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
        assert_eq!(f.animator.capture_state().unwrap().to_bytes().unwrap(), before);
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
            .map(|name| {
                acacia_animation_core::engine::animation_tag_new(
                    name.into(),
                    0.0,
                    1.0,
                    TagPayload::Map([(name.into(), Value::Int(42))].into_iter().collect()),
                )
            })
            .collect::<Vec<_>>()
    };
    fn sample(tags: &[AnimationTag]) -> acacia_animation_core::AnimationTagSample<'_> {
        acacia_animation_core::AnimationTagSample {
            tags,
            previous_cursor: 0.0,
            cursor: 0.5,
            duration: 1.0,
            loop_mode: acacia_animation_core::LoopMode::Once,
            lands: true,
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
fn a_restored_channel_index_must_name_a_state() {
    let mut f = fixture();
    let offset = f
        .graph
        .nodes
        .iter()
        .find_map(|node| match node {
            GraphNode::PlaybackChannel { state_offset, .. } => Some(*state_offset as usize),
            _ => None,
        })
        .unwrap();
    // The channel's current state is at +0, its previous at +2, its target at +4.
    let field = |state: &AnimatorState, at: usize| {
        u16::from_le_bytes(state.state[offset + at..offset + at + 2].try_into().unwrap())
    };
    let with = |state: &AnimatorState, at: usize, value: u16| {
        let mut state = state.clone();
        state.state[offset + at..offset + at + 2].copy_from_slice(&value.to_le_bytes());
        state
    };
    let spawn = f.animator.capture_state().unwrap();
    blend_to_second_state(&mut f);
    advance(&mut f);
    let running = f.animator.capture_state().unwrap();
    assert_eq!(field(&running, 4), 1);
    let before = running.to_bytes().unwrap();
    for bad in [
        with(&running, 0, 7),
        with(&running, 2, 7),
        with(&running, 4, 7),
        with(&running, 4, 2),
    ] {
        assert!(f.animator.restore_state(&bad).is_err());
        assert_eq!(f.animator.capture_state().unwrap().to_bytes().unwrap(), before);
    }
    for _ in 0..20 {
        advance(&mut f);
    }
    let settled = f.animator.capture_state().unwrap();
    assert_eq!(field(&settled, 4), u16::MAX);
    for good in [spawn, settled, running] {
        f.animator.restore_state(&good).unwrap();
    }
}

#[test]
fn a_restored_fade_pose_must_be_well_formed_and_held_by_a_channel() {
    let mut f = fixture();
    advance(&mut f);
    let offset = f
        .graph
        .nodes
        .iter()
        .find_map(|node| match node {
            GraphNode::PlaybackChannel { state_offset, .. } => Some(*state_offset),
            _ => None,
        })
        .unwrap();
    let saved = f.animator.capture_state().unwrap();
    let before = saved.to_bytes().unwrap();
    let with_fade_pose = |at: u32, pose: crate::pose::PoseBuffer| {
        let mut state = saved.clone();
        state.runtime.channel_fade_poses.insert(at, pose);
        state
    };
    let rest = crate::pose::PoseBuffer::from_rest_pose(&f.skeleton);
    let mut stretched = rest.clone();
    stretched.transforms[0].rotation = Quat::from_xyzw(0.0, 0.0, 0.0, 2.0);
    for bad in [
        with_fade_pose(offset, stretched),
        with_fade_pose(offset + 1, rest.clone()),
    ] {
        assert!(f.animator.restore_state(&bad).is_err());
        assert_eq!(f.animator.capture_state().unwrap().to_bytes().unwrap(), before);
    }
    f.animator.restore_state(&with_fade_pose(offset, rest)).unwrap();
}

#[test]
fn a_restored_inertialization_state_must_be_well_formed_and_fit_the_pose() {
    let mut f = fixture();
    advance(&mut f);
    let offset = f
        .graph
        .nodes
        .iter()
        .find_map(|node| match node {
            GraphNode::Inertialize { state_offset, .. } => Some(*state_offset),
            _ => None,
        })
        .unwrap();
    let saved = f.animator.capture_state().unwrap();
    let before = saved.to_bytes().unwrap();

    let mut invalid_bone = saved.clone();
    let mut runtime_state = crate::graph::eval::InertializeRuntimeState {
        inertialization: crate::inertialization::InertializationState::new(1),
        previous_target: None,
    };
    runtime_state.inertialization.duration = 0.5;
    runtime_state.inertialization.remaining_time = 0.25;
    runtime_state.inertialization.bones[0].translation_offset = Vec3::NAN;
    invalid_bone.runtime.inertializers.insert(offset, runtime_state);

    let mut invalid_duration = saved.clone();
    invalid_duration.runtime.pose_bones = Some(vec![0]);
    let mut negative_duration_state = crate::graph::eval::InertializeRuntimeState {
        inertialization: crate::inertialization::InertializationState::new(1),
        previous_target: None,
    };
    negative_duration_state.inertialization.duration = -1.0;
    negative_duration_state.inertialization.remaining_time = 0.0;
    invalid_duration
        .runtime
        .inertializers
        .insert(offset, negative_duration_state);

    for bad in [invalid_bone, invalid_duration] {
        assert!(f.animator.restore_state(&bad).is_err());
        assert_eq!(f.animator.capture_state().unwrap().to_bytes().unwrap(), before);
    }

    let mut valid = saved;
    valid.runtime.pose_bones = Some(vec![0]);
    let mut valid_state = crate::graph::eval::InertializeRuntimeState {
        inertialization: crate::inertialization::InertializationState::new(1),
        previous_target: None,
    };
    valid_state.inertialization.duration = 0.5;
    valid_state.inertialization.remaining_time = 0.25;
    valid.runtime.inertializers.insert(offset, valid_state);
    f.animator.restore_state(&valid).unwrap();
}
