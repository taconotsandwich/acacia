//! Direct play across the frame boundaries: requests wait for an update frame,
//! a render frame only projects, and seeks choose which tag events fire.

use super::*;
use crate::graph::descriptor::*;
use acacia_animation_core::TagEventType;
use acacia_animation_core::{
    AnimationFade, AnimationNodeId, AnimationParameterDescriptor, AnimationParameterId, AnimationRestart,
    AnimationSeekEvents, AnimationState, AnimationSync, PlayStateOptions, StateTarget,
};
use acacia_core::Vector3;
use acacia_core::playback::{PlaybackContribution, PlaybackOwner, PlaybackResult};
use acacia_curve::{Curve, CurveInterpolation, CurveKey};

/// Tagged: range "range" over [0.5, 0.75) and point "point" at 0.25.
const TAGGED: StateTarget = StateTarget { channel: 10, state: 1 };

fn clip_with(skeleton: AssetId, tags: Vec<AnimationTag>) -> AnimationClip3D {
    let mut clip = AnimationClip3D::new(skeleton, 1.0, 30.0);
    clip.loop_mode = LoopMode::Loop;
    clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
        bone_index: 0,
        translations: Curve::new(
            vec![CurveKey::new(0.0, Vector3::ZERO), CurveKey::new(1.0, Vector3::UNIT_X)],
            CurveInterpolation::Linear,
        ),
        rotations: Curve::new(Vec::new(), CurveInterpolation::Linear),
        scales: Curve::new(Vec::new(), CurveInterpolation::Linear),
    });
    clip.tags = tags;
    clip
}

fn tag(name: &str, start_time: f32, end_time: f32) -> AnimationTag {
    acacia_animation_core::engine::animation_tag_new(name.into(), start_time, end_time, TagPayload::None)
}

fn channel_scene() -> (App, Entity) {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    #[cfg(feature = "runtime-render")]
    app.add_plugin(crate::AnimationPlugin3D);
    #[cfg(not(feature = "runtime-render"))]
    {
        app.add_plugin(AnimationRuntimePlugin);
        app.schedule.add_system_to_set(
            acacia_ecs::Phase::PreRender,
            "AnimationControllerOutputs",
            collect_animation_controller_outputs,
        );
    }
    let skeleton_id = AssetId::new();
    let skeleton = crate::test_assets::load(
        &mut app.world.resource_mut::<AssetServer>(),
        skeleton_id,
        &Skeleton3D::new(
            vec!["root".into()],
            vec![-1],
            vec![BoneTransform::IDENTITY],
            vec![Mat4::IDENTITY],
        ),
    );
    let (idle, tagged) = (AssetId::new(), AssetId::new());
    crate::test_assets::load(
        &mut app.world.resource_mut::<AssetServer>(),
        idle,
        &clip_with(skeleton_id, Vec::new()),
    );
    crate::test_assets::load(
        &mut app.world.resource_mut::<AssetServer>(),
        tagged,
        &clip_with(skeleton_id, vec![tag("range", 0.5, 0.75), tag("point", 0.25, 0.25)]),
    );
    let state = |name: &str, pose: u32| AnimationStateDescriptor {
        name: name.into(),
        pose: AnimationNodeId(pose),
        tags: Vec::new(),
    };
    let clip_node = |id: u32, clip: AssetId| AnimationNodeDescriptor::Clip {
        id: AnimationNodeId(id),
        clip: clip.into(),
        speed_parameter: Some(AnimationParameterId(1)),
    };
    let graph = compile_descriptor(&AnimationGraphDescriptor {
        source_nodes: Vec::new(),
        skeleton_id,
        parameters: vec![AnimationParameterDescriptor::float(
            AnimationParameterId(1),
            "rate",
            1.0,
        )],
        slots: Vec::new(),
        nodes: vec![
            clip_node(1, idle),
            clip_node(2, tagged),
            AnimationNodeDescriptor::PlaybackChannel {
                id: AnimationNodeId(10),
                states: vec![state("Idle", 1), state("Tagged", 2)],
            },
        ],
        output: AnimationNodeId(10),
    })
    .expect("compile graph");
    let animator = Animator3D::from_graph_handle(loaded(graph));
    let entity = app.world.spawn();
    app.world.insert(entity, SkeletonRef { skeleton });
    app.world.insert(entity, animator);
    app.world.insert(entity, PoseOutput::new(1));
    app.world.insert(entity, MorphWeights::new());
    app.world.insert(entity, SkinningData { matrices: Vec::new() });
    app.world.insert(entity, Transform3D::default());
    (app, entity)
}

fn animator(app: &mut App, entity: Entity) -> acacia_ecs::MutRef<'_, Animator3D> {
    app.world.get_component_mut::<Animator3D>(entity).unwrap()
}

/// One update frame of `dt` and the tag events it fired.
fn update(app: &mut App, dt: f32) -> Vec<(String, TagEventType)> {
    tick(app, dt, FrameExecution::UpdateOnly);
    app.world.swap_events();
    app.world
        .read_events::<AnimationTagEvent>()
        .map(|events| events.to_vec())
        .unwrap_or_default()
        .into_iter()
        .map(|event| (event.tag_name, event.event_type))
        .collect()
}

fn on_tagged(app: &mut App, entity: Entity) {
    animator(app, entity).play_state_target(TAGGED, PlayStateOptions::default());
    // The clip's start holds no tag, so entering it fires nothing.
    assert!(update(app, 0.125).is_empty());
}

#[test]
fn a_render_frame_applies_no_request_and_advances_nothing() {
    let (mut app, entity) = channel_scene();
    update(&mut app, 0.125);
    let handle = animator(&mut app, entity).play_state_target(TAGGED, PlayStateOptions::default());
    let before = animator(&mut app, entity).graph_instance.state.clone();

    for _ in 0..4 {
        app.schedule.run_frame(&mut app.world, FrameExecution::RenderOnly);
    }
    let shown = animator(&mut app, entity).query_playback(handle);
    assert_eq!(shown.result, PlaybackResult::Active);
    assert_eq!(shown.contribution, PlaybackContribution::None);
    assert_eq!(animator(&mut app, entity).graph_instance.state, before);

    update(&mut app, 0.125);
    let shown = animator(&mut app, entity).query_playback(handle);
    assert_eq!(shown.contribution, PlaybackContribution::Active);
}

#[test]
fn a_request_wakes_an_animator_with_nothing_left_to_advance() {
    let (mut app, entity) = channel_scene();
    let graph = animator(&mut app, entity).graph_instance.graph.get();
    let rest_pose = compile_descriptor(&AnimationGraphDescriptor {
        source_nodes: Vec::new(),
        skeleton_id: graph.unwrap().skeleton_id,
        parameters: Vec::new(),
        slots: Vec::new(),
        nodes: vec![AnimationNodeDescriptor::RestPose { id: AnimationNodeId(1) }],
        output: AnimationNodeId(1),
    })
    .expect("compile graph");
    animator(&mut app, entity).set_graph_handle(loaded(rest_pose));
    // Unlike a channel, a rest pose settles and stops evaluating.
    for _ in 0..3 {
        update(&mut app, 0.125);
    }

    let handle = animator(&mut app, entity).play_state_target(TAGGED, PlayStateOptions::default());
    update(&mut app, 0.125);
    let shown = animator(&mut app, entity).query_playback(handle);
    assert_eq!(shown.result, PlaybackResult::Rejected);
}

#[test]
fn a_request_applies_on_an_animator_at_speed_zero() {
    let (mut app, entity) = channel_scene();
    animator(&mut app, entity).speed = 0.0;
    update(&mut app, 0.125);
    update(&mut app, 0.125);
    let handle = animator(&mut app, entity).play_state_target(TAGGED, PlayStateOptions::default());
    update(&mut app, 0.125);
    let shown = animator(&mut app, entity).query_playback(handle);
    assert_eq!(shown.contribution, PlaybackContribution::Active);
}

fn tagged_state() -> AnimationState {
    AnimationState {
        channel: AnimationNodeId(TAGGED.channel),
        index: TAGGED.state,
        name: "Tagged".to_string(),
    }
}

#[test]
fn a_state_named_by_its_channel_and_index_plays_and_seeks() {
    let (mut app, entity) = channel_scene();
    let owner = acacia_core::engine::playback_owner_from_raw(3);
    let handle = animator(&mut app, entity)
        .play_state(
            &tagged_state(),
            AnimationFade::default(),
            AnimationRestart::Restart,
            AnimationSync::None,
            owner,
        )
        .expect("a cut with a valid curve plays");
    update(&mut app, 0.0625);
    let shown = animator(&mut app, entity).query_playback(handle);
    assert_eq!(shown.result, PlaybackResult::Active);
    assert_eq!(shown.contribution, PlaybackContribution::Active);

    assert!(animator(&mut app, entity).seek_state(&tagged_state(), 0.5, AnimationSeekEvents::ResolveRanges));
    assert_eq!(
        update(&mut app, 0.0625),
        vec![("range".to_string(), TagEventType::Enter)]
    );

    animator(&mut app, entity).release_owner(owner);
    assert_eq!(
        animator(&mut app, entity).query_playback(handle).result,
        PlaybackResult::Unknown
    );
}

#[test]
fn a_state_play_or_seek_with_invalid_input_queues_nothing() {
    let (mut app, entity) = channel_scene();
    on_tagged(&mut app, entity);
    let state = tagged_state();
    let mut animator = animator(&mut app, entity);
    let queued = |animator: &Animator3D| {
        let channel = &animator.graph_instance.runtime.playback_channels[&TAGGED.channel];
        (channel.commands.len(), channel.seek.is_some())
    };
    let before = queued(&animator);
    for seconds in [f32::NAN, f32::INFINITY, -0.25] {
        let fade = AnimationFade {
            seconds,
            curve: acacia_curve::Ease::Linear,
        };
        let played = animator.play_state(
            &state,
            fade,
            AnimationRestart::Restart,
            AnimationSync::None,
            PlaybackOwner::NONE,
        );
        assert_eq!(played, None);
    }
    let bad_curve = AnimationFade {
        seconds: 0.25,
        curve: acacia_curve::Ease::Steps {
            count: 0,
            position: acacia_curve::StepPosition::JumpEnd,
        },
    };
    assert_eq!(
        animator.play_state(
            &state,
            bad_curve,
            AnimationRestart::Restart,
            AnimationSync::None,
            PlaybackOwner::NONE
        ),
        None
    );
    assert!(!animator.seek_state(&state, f32::NAN, AnimationSeekEvents::Silent));
    assert_eq!(queued(&animator), before);
    assert_eq!(before, (0, false));
}

#[test]
fn a_silent_seek_fires_nothing_and_a_range_it_lands_in_still_ends() {
    let (mut app, entity) = channel_scene();
    on_tagged(&mut app, entity);

    animator(&mut app, entity).seek_state_target(TAGGED, 0.5, AnimationSeekEvents::Silent);
    assert!(update(&mut app, 0.0625).is_empty());
    assert!(animator(&mut app, entity).is_tag_active("range"));

    // Playback after the seek fires again: the range ends.
    assert_eq!(update(&mut app, 0.25), vec![("range".to_string(), TagEventType::Exit)]);
}

#[test]
fn a_seek_that_resolves_ranges_fires_where_it_lands() {
    let (mut app, entity) = channel_scene();
    on_tagged(&mut app, entity);

    animator(&mut app, entity).seek_state_target(TAGGED, 0.5, AnimationSeekEvents::ResolveRanges);
    assert_eq!(
        update(&mut app, 0.0625),
        vec![("range".to_string(), TagEventType::Enter)]
    );
    assert!(animator(&mut app, entity).is_tag_active("range"));

    animator(&mut app, entity).seek_state_target(TAGGED, 0.0, AnimationSeekEvents::ResolveRanges);
    assert_eq!(
        update(&mut app, 0.0625),
        vec![("range".to_string(), TagEventType::Exit)]
    );
}

#[test]
fn a_seek_does_not_fire_the_points_it_jumps_over() {
    let (mut app, entity) = channel_scene();
    on_tagged(&mut app, entity);

    animator(&mut app, entity).seek_state_target(TAGGED, 0.875, AnimationSeekEvents::ResolveRanges);
    assert!(update(&mut app, 0.0625).is_empty());
}

#[test]
fn playback_after_a_seek_crosses_the_points_ahead_of_it() {
    let (mut app, entity) = channel_scene();
    on_tagged(&mut app, entity);

    animator(&mut app, entity).seek_state_target(TAGGED, 0.1875, AnimationSeekEvents::ResolveRanges);
    assert!(update(&mut app, 0.03125).is_empty());
    assert_eq!(
        update(&mut app, 0.0625),
        vec![
            ("point".to_string(), TagEventType::Enter),
            ("point".to_string(), TagEventType::Exit),
        ]
    );
}

#[test]
fn a_silent_seek_only_silences_its_own_update() {
    let (mut app, entity) = channel_scene();
    on_tagged(&mut app, entity);

    animator(&mut app, entity).seek_state_target(TAGGED, 0.1875, AnimationSeekEvents::Silent);
    assert!(update(&mut app, 0.03125).is_empty());
    assert_eq!(update(&mut app, 0.125).len(), 2);
}

#[test]
fn scrubbing_fires_nothing_and_playback_after_it_does() {
    let (mut app, entity) = channel_scene();
    on_tagged(&mut app, entity);

    for normalized in [0.625, 0.125, 0.875, 0.25, 0.6875, 0.0] {
        animator(&mut app, entity).seek_state_target(TAGGED, normalized, AnimationSeekEvents::Silent);
        assert!(update(&mut app, 0.015625).is_empty());
    }

    assert_eq!(
        update(&mut app, 0.25),
        vec![
            ("point".to_string(), TagEventType::Enter),
            ("point".to_string(), TagEventType::Exit),
        ]
    );
}

#[test]
fn reverse_playback_fires_what_it_crosses() {
    let (mut app, entity) = channel_scene();
    on_tagged(&mut app, entity);
    animator(&mut app, entity).seek_state_target(TAGGED, 0.5, AnimationSeekEvents::Silent);
    update(&mut app, 0.0625);
    assert!(animator(&mut app, entity).is_tag_active("range"));

    let mut layout = ParameterLayout::default();
    acacia_animation_core::engine::parameter_layout_float_names_mut(&mut layout).insert("rate".into(), 0);
    assert!(animator(&mut app, entity).set_float(&acacia_animation_core::engine::animation_float_named("rate"), -1.0));
    assert_eq!(update(&mut app, 0.125), vec![("range".to_string(), TagEventType::Exit)]);
    assert_eq!(
        update(&mut app, 0.25),
        vec![
            ("point".to_string(), TagEventType::Enter),
            ("point".to_string(), TagEventType::Exit),
        ]
    );
}
