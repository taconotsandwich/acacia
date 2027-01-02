use std::collections::HashMap;
use std::sync::Arc;

use acacia_app::{FrameDemand, Time};
use acacia_core::{Asset, AssetId, AssetState, Entity, Resource};
use acacia_curve::{Curve, CurveInterpolation, CurveKey};
use acacia_ecs::FixedTimestep;
#[cfg(feature = "runtime-render")]
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::transform3d::{Transform3D, WorldTransform3D};
use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;
use acacia_loader::{AssetEvent, AssetServer};
#[cfg(feature = "runtime-render")]
use acacia_render3d::{MeshFilter, SkinnedMeshRenderer};
use glam::{Mat4, Vec3};

#[cfg(feature = "runtime-render")]
use crate::components::SkinRef;
use crate::components::{Animator3D, PoseOutput, SkeletonRef};
use crate::graph::eval::SampledClipRange;
use crate::graph::node::{AnimationGraph3D, GraphNode};
use crate::morph::MorphWeights;
#[cfg(feature = "runtime-render")]
use crate::morph::{MorphTargetData, MorphTargetRef};
use crate::motion_matching::async_query::MotionMatchAsyncQueries;
use crate::motion_matching::lod::MotionMatchLodConfig;
use crate::root_motion::RootMotionDelta;
use crate::skeleton::{BoneTransform, Skeleton3D};
#[cfg(feature = "runtime-render")]
use crate::skinning::Skin3D;
use crate::skinning::SkinningData;
use acacia_animation_core::AnimationLodMode;
use acacia_animation_core::AnimationTagEvent;
use acacia_animation_core::AnimationUpdateMode;
use acacia_animation_core::LoopMode;
use acacia_animation_core::RootMotionMode;

use super::AnimationSnapshot;

mod cadence;
mod checkpoints;
mod debug;
mod evaluation;
mod montage_events;
mod motion_replay;
mod motion_slots;
mod prefetch;
mod replay;
mod rollback;
mod rollback_assets;
mod state_playback;
mod streaming;
mod tag_events;
#[cfg(feature = "authoring")]
mod workflows;

#[cfg(feature = "runtime-render")]
mod render;
#[cfg(feature = "runtime-render")]
mod view_lod;
use super::cadence::AnimationEvaluationCadence;
use super::cadence::cadence_due;
use super::controller_outputs::collect_animation_controller_outputs;
use super::evaluation::AnimationControllerOutputCache;
use super::evaluation_cache::AnimationEvaluationCache;
use super::presentation::AnimationPoseHistory;
use super::presentation::blend_bone;
use super::socket_attachments::global_transform_to_mat4;
use crate::clip::streaming::{BakedClipSegment, ClipSegment};
use crate::clip::{AnimationClip3D, BoneTrack, RootMotionTrack};
use crate::runtime_plugin::AnimationRuntimePlugin;
use acacia_animation_core::ParameterLayout;
use acacia_animation_core::{AnimationRestart, FollowOnOptions, PlayStateOptions, StateTarget};
use acacia_animation_core::{AnimationTag, TagPayload};
use acacia_app::{App, DefaultPlugins, MinimalPlugins};
use acacia_ecs::{FrameExecution, IntoSystem, System};
use acacia_loader::{Handle, TomlCatalog};
use acacia_node::DescriptorField;
use glam::Quat;

/// Asset ids of a timing scene. Scenes built from the same ids produce
/// comparable animator state and events.
#[derive(Clone, Copy)]
struct SceneIds {
    skeleton: AssetId,
    clip: AssetId,
    graph: AssetId,
}

impl SceneIds {
    fn new() -> Self {
        Self {
            skeleton: AssetId::new(),
            clip: AssetId::new(),
            graph: AssetId::new(),
        }
    }
}

fn loaded<T: Asset + Resource>(value: T) -> Handle<T> {
    loaded_as(AssetId::new(), value)
}

fn loaded_as<T: Asset + Resource>(id: AssetId, value: T) -> Handle<T> {
    let handle = Handle::new(id);
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(&handle, value));
    handle
}

/// Load one baked pose segment. A segment that waits for a loaded asset stays
/// loading until the next dependency pass, which these apps never run.
fn load_segment(
    server: &mut AssetServer,
    segment: &BakedClipSegment,
    waits_for: Option<AssetId>,
) -> Handle<ClipSegment> {
    let dependencies = waits_for
        .map(|id| format!("dependencies = ['{id}']\n"))
        .unwrap_or_default();
    let catalog = format!(
        "schema = {FIXTURE_CATALOG_SCHEMA}\n[[groups]]\nid = 1\nfile = 'group.bin'\ncompression = 'none'\n\
        [[entries]]\nasset_id = '{id}'\ntype_name = '{}'\ncontent_group = 1\noffset = 0\n\
        compressed_size = 0\nuncompressed_size = 0\n{dependencies}\
        keys = ['project://assets/{id}.acaciadata']\n",
        ClipSegment::TYPE_NAME,
        id = segment.id,
    );
    server.add_catalog(TomlCatalog::from_toml(&catalog).unwrap());
    let handle = server.load_from_bytes::<ClipSegment>(segment.id, &segment.bytes);
    let expected = if waits_for.is_some() {
        acacia_core::AssetState::Loading
    } else {
        acacia_core::AssetState::Loaded
    };
    assert_eq!(
        handle.state(),
        expected,
        "{:?}",
        acacia_loader::engine::handle_error(&handle)
    );
    handle
}

fn scene(mode: AnimationUpdateMode) -> (App, Entity) {
    scene_with(mode, SceneIds::new())
}

/// Play `state` of the entity's playback channel `channel`, blending for `fade`
/// seconds.
fn play_channel_state(app: &mut App, entity: Entity, channel: u32, state: u16, fade: f32) {
    app.world
        .get_component_mut::<Animator3D>(entity)
        .unwrap()
        .play_state_target(
            StateTarget { channel, state },
            PlayStateOptions {
                fade,
                ..PlayStateOptions::default()
            },
        );
}

/// Keep the entity's playback channel `channel` on its first state, whose clock
/// keeps running, and follow it with `state` as `options` say.
fn follow_first_state(app: &mut App, entity: Entity, channel: u32, state: u16, options: FollowOnOptions) {
    let mut animator = app.world.get_component_mut::<Animator3D>(entity).unwrap();
    let first = animator.play_state_target(
        StateTarget { channel, state: 0 },
        PlayStateOptions {
            restart: AnimationRestart::Continue,
            ..PlayStateOptions::default()
        },
    );
    animator.then_state(first, StateTarget { channel, state }, options);
}

fn scene_with(mode: AnimationUpdateMode, ids: SceneIds) -> (App, Entity) {
    let mut app = App::new();
    if mode == AnimationUpdateMode::Fixed {
        app.add_plugins(DefaultPlugins);
        app.world.resource_mut::<FixedTimestep>().fixed_delta_secs = 0.1;
    } else {
        app.add_plugins(MinimalPlugins);
    }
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
    let skeleton = crate::test_assets::load(
        &mut app.world.resource_mut::<AssetServer>(),
        ids.skeleton,
        &Skeleton3D::new(
            vec!["root".into()],
            vec![-1],
            vec![BoneTransform::IDENTITY],
            vec![Mat4::IDENTITY],
        ),
    );
    let translations = Curve::new(
        vec![
            CurveKey::new(0.0, acacia_core::Vector3::ZERO),
            CurveKey::new(1.0, acacia_core::Vector3::UNIT_X),
        ],
        CurveInterpolation::Linear,
    )
    .unwrap();
    let rotations = Curve::new(
        vec![CurveKey::new(0.0, acacia_core::Quaternion::IDENTITY)],
        CurveInterpolation::Linear,
    )
    .unwrap();
    let mut clip = AnimationClip3D::new(skeleton.id(), 1.0, 30.0);
    clip.loop_mode = LoopMode::Once;
    clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
        bone_index: 0,
        translations: translations.clone(),
        rotations: rotations.clone(),
        scales: Curve::new(Vec::new(), CurveInterpolation::Linear).unwrap(),
    });
    clip.root_motion = Some(RootMotionTrack {
        translations,
        rotations,
    });
    clip.tracks.resident_mut().unwrap().morphs.push(crate::MorphTrack {
        target_name: "shape".into(),
        weights: Curve::new(
            vec![CurveKey::new(0.0, 0.0), CurveKey::new(1.0, 1.0)],
            CurveInterpolation::Linear,
        )
        .unwrap(),
    });
    clip.tags.push(acacia_animation_core::engine::animation_tag_new(
        "active".into(),
        0.15,
        0.8,
        TagPayload::None,
    ));
    let clip_id = ids.clip;
    crate::test_assets::load(&mut app.world.resource_mut::<AssetServer>(), clip_id, &clip);
    let graph = loaded_as(
        ids.graph,
        AnimationGraph3D {
            skeleton_id: skeleton.id(),
            nodes: vec![
                GraphNode::SampleClip {
                    clip: clip_id.into(),
                    cursor_offset: 0,
                    speed_param: None,
                    out: 0,
                },
                GraphNode::Output { input: 0 },
            ],
            parameter_layout: ParameterLayout::default(),
            clip_references: vec![clip_id],
            max_concurrent_poses: 1,
            state_size: 4,
            state_metadata: Vec::new(),
        },
    );
    let mut animator = Animator3D::from_graph_handle(graph);
    animator.update_mode = mode;
    animator.root_motion_mode = RootMotionMode::Transform;
    let entity = app.world.spawn();
    app.world.insert(entity, SkeletonRef { skeleton });
    app.world.insert(entity, animator);
    app.world.insert(entity, PoseOutput::new(1));
    app.world.insert(entity, MorphWeights::new());
    app.world.insert(entity, SkinningData { matrices: Vec::new() });
    app.world.insert(entity, Transform3D::default());
    (app, entity)
}

fn tick(app: &mut App, dt: f32, execution: FrameExecution) {
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_seconds_before_schedule(dt);
    app.schedule.run_frame(&mut app.world, execution);
}

/// Finish provider work between simulated frames without advancing their clock.
fn finish_loads(app: &App) {
    let server = app.world.resource::<AssetServer>();
    let started = std::time::Instant::now();
    while server.has_loads_in_flight() {
        server.process_dependencies();
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "animation asset loads did not complete"
        );
        std::thread::yield_now();
    }
}

fn cursor(app: &App, entity: Entity) -> f32 {
    let state = &app.world.get::<Animator3D>(entity).unwrap().graph_instance.state;
    f32::from_le_bytes(state[..4].try_into().unwrap())
}

fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1e-5, "{actual} != {expected}");
}

#[test]
fn headless_update_advances_pose_tags_and_root_motion() {
    let (mut app, entity) = scene(AnimationUpdateMode::Frame);
    tick(&mut app, 0.25, FrameExecution::UpdateOnly);
    close(cursor(&app, entity), 0.25);
    close(
        app.world.get::<PoseOutput>(entity).unwrap().local_transforms[0]
            .translation
            .x,
        0.25,
    );
    close(app.world.get::<Transform3D>(entity).unwrap().local_position().x, 0.25);
    assert!(app.world.get::<Animator3D>(entity).unwrap().is_tag_active("active"));
    app.world.swap_events();
    assert_eq!(app.world.read_events::<AnimationTagEvent>().unwrap().len(), 1);
}

#[test]
fn repeated_redraws_do_not_advance_or_reapply_simulation() {
    let (mut app, entity) = scene(AnimationUpdateMode::Frame);
    tick(&mut app, 0.25, FrameExecution::UpdateOnly);
    let state = app
        .world
        .get::<Animator3D>(entity)
        .unwrap()
        .graph_instance
        .state
        .clone();
    app.world.swap_events();
    for _ in 0..5 {
        app.schedule.run_frame(&mut app.world, FrameExecution::RenderOnly);
    }
    assert_eq!(app.world.get::<Animator3D>(entity).unwrap().graph_instance.state, state);
    close(app.world.get::<Transform3D>(entity).unwrap().local_position().x, 0.25);
    app.world.swap_events();
    assert!(app.world.read_events::<AnimationTagEvent>().unwrap().is_empty());
}

#[test]
fn fixed_clock_runs_exact_ticks_and_interpolates_without_mutating_pose() {
    let (mut app, entity) = scene(AnimationUpdateMode::Fixed);
    tick(&mut app, 0.25, FrameExecution::UpdateOnly);
    close(cursor(&app, entity), 0.2);
    close(app.world.get::<Transform3D>(entity).unwrap().local_position().x, 0.2);
    let mut collect = collect_animation_controller_outputs.into_system();
    collect.initialize(&mut app.world);
    collect.run(&mut app.world);
    close(
        app.world.resource::<AnimationControllerOutputCache>().controllers[&entity].pose[0]
            .translation
            .x,
        0.15,
    );
    close(
        app.world.get::<PoseOutput>(entity).unwrap().local_transforms[0]
            .translation
            .x,
        0.2,
    );
    close(cursor(&app, entity), 0.2);
    tick(&mut app, 0.025, FrameExecution::UpdateOnly);
    close(cursor(&app, entity), 0.2);
    collect.run(&mut app.world);
    close(
        app.world.resource::<AnimationControllerOutputCache>().controllers[&entity].pose[0]
            .translation
            .x,
        0.175,
    );
}

#[test]
fn mixed_clock_cache_entries_survive_both_schedules() {
    let (mut app, fixed_entity) = scene(AnimationUpdateMode::Fixed);
    let mut frame_animator = app.world.get::<Animator3D>(fixed_entity).unwrap().clone();
    frame_animator.update_mode = AnimationUpdateMode::Frame;
    let skeleton = app.world.get::<SkeletonRef>(fixed_entity).unwrap().clone();
    let frame_entity = app.world.spawn();
    app.world.insert(frame_entity, skeleton);
    app.world.insert(frame_entity, frame_animator);
    app.world.insert(frame_entity, PoseOutput::new(1));
    app.world.insert(frame_entity, SkinningData { matrices: Vec::new() });
    tick(&mut app, 0.25, FrameExecution::UpdateOnly);
    close(cursor(&app, fixed_entity), 0.2);
    close(cursor(&app, frame_entity), 0.25);
    assert_eq!(app.world.resource::<AnimationEvaluationCache>().entries.len(), 2);
}

#[test]
fn update_mode_round_trips_and_rejects_unknown_values() {
    for mode in [AnimationUpdateMode::Frame, AnimationUpdateMode::Fixed] {
        assert_eq!(
            AnimationUpdateMode::decode_field("Animator3D", "UpdateMode", &mode.encode_field()).unwrap(),
            mode
        );
    }
    assert!(
        AnimationUpdateMode::decode_field(
            "Animator3D",
            "UpdateMode",
            &acacia_binary::Value::String("bogus".into())
        )
        .is_err()
    );
}

#[test]
fn lod_mode_round_trips_and_rejects_unknown_values() {
    for (mode, name) in [(AnimationLodMode::View, "View"), (AnimationLodMode::Manual, "Manual")] {
        let encoded = mode.encode_field();
        assert_eq!(encoded, acacia_binary::Value::String(name.into()));
        assert_eq!(
            AnimationLodMode::decode_field("Animator3D", "LodMode", &encoded).unwrap(),
            mode
        );
    }
    for value in [
        acacia_binary::Value::String("view".into()),
        acacia_binary::Value::String("Auto".into()),
        acacia_binary::Value::Integer(1),
    ] {
        assert!(AnimationLodMode::decode_field("Animator3D", "LodMode", &value).is_err());
    }
}

#[test]
fn presentation_history_never_hides_external_pose_edits() {
    let mut history = AnimationPoseHistory::default();
    let mut pose = PoseOutput::new(1);
    history.commit(&pose, None, AnimationUpdateMode::Fixed);
    pose.local_transforms[0].translation = Vec3::X;
    history.commit(&pose, None, AnimationUpdateMode::Fixed);
    pose.local_transforms[0].translation = Vec3::Y;
    let mut output = Vec::new();
    history.present(&pose, 0.5, &mut output);
    assert_eq!(output, pose.local_transforms);
}

#[test]
fn repeated_runtime_plugin_registration_does_not_duplicate_ticks() {
    let (mut app, entity) = scene(AnimationUpdateMode::Frame);
    app.add_plugin(AnimationRuntimePlugin);
    tick(&mut app, 0.25, FrameExecution::UpdateOnly);
    close(cursor(&app, entity), 0.25);
    close(app.world.get::<Transform3D>(entity).unwrap().local_position().x, 0.25);
}

#[test]
fn runtime_plugin_can_evaluate_a_tool_app_without_a_host_clock() {
    let mut app = App::new();
    app.add_plugin(AnimationRuntimePlugin);
    app.schedule.run_frame(&mut app.world, FrameExecution::UpdateOnly);
    close(app.world.resource::<Time>().delta_time(), 0.0);
}

#[test]
fn fixed_morph_presentation_interpolates_appearing_and_disappearing_weights() {
    let mut history = AnimationPoseHistory::default();
    let pose = PoseOutput::new(1);
    let previous = MorphWeights {
        weights: vec![("old".into(), 1.0)],
    };
    let current = MorphWeights {
        weights: vec![("new".into(), 0.8)],
    };
    history.commit(&pose, Some(&previous), AnimationUpdateMode::Fixed);
    history.commit(&pose, Some(&current), AnimationUpdateMode::Fixed);
    let mut output = Vec::new();
    history.present_morphs(&current, 0.25, &mut output);
    assert_eq!(output, vec![("new".into(), 0.2), ("old".into(), 0.75)]);
    assert_eq!(current.weights, vec![("new".into(), 0.8)]);
}

#[test]
fn fixed_animator_presents_rest_pose_before_the_first_tick() {
    let (mut app, entity) = scene(AnimationUpdateMode::Fixed);
    let mut skeleton = app
        .world
        .get::<SkeletonRef>(entity)
        .unwrap()
        .skeleton
        .get()
        .unwrap()
        .as_ref()
        .clone();
    skeleton.rest_pose[0].translation = Vec3::Y;
    let skeleton_handle = loaded(skeleton);
    let skeleton_id = skeleton_handle.id();
    app.world.get_component_mut::<SkeletonRef>(entity).unwrap().skeleton = skeleton_handle;
    let mut graph = app
        .world
        .get::<Animator3D>(entity)
        .unwrap()
        .graph_instance
        .graph
        .get()
        .unwrap()
        .as_ref()
        .clone();
    graph.skeleton_id = skeleton_id;
    app.world
        .get_component_mut::<Animator3D>(entity)
        .unwrap()
        .set_graph_handle(loaded(graph));
    tick(&mut app, 0.01, FrameExecution::UpdateAndRender);
    assert!(
        app.world
            .get::<Animator3D>(entity)
            .unwrap()
            .graph_instance
            .state
            .is_empty()
    );
    assert_eq!(
        app.world.resource::<AnimationControllerOutputCache>().controllers[&entity].pose[0].translation,
        Vec3::Y
    );
}

/// An animator on the game clock, one on the real clock and one on a custom
/// clock that runs at twice real time, each updated in `mode`.
fn animators_on_three_clocks(mode: AnimationUpdateMode) -> (App, [Entity; 3], acacia_core::ClockId) {
    let cutscene = acacia_core::ClockId::new("cutscene").unwrap();
    let (mut app, game_e) = scene(mode);
    let skeleton = app.world.get::<SkeletonRef>(game_e).unwrap().skeleton.clone();
    let graph = app
        .world
        .get::<Animator3D>(game_e)
        .unwrap()
        .graph_instance
        .graph
        .clone();

    let mut spawn_with_clock = |clock: acacia_core::ClockId| -> Entity {
        let mut animator = Animator3D::from_graph_handle(graph.clone());
        animator.update_mode = mode;
        animator.root_motion_mode = RootMotionMode::Transform;
        animator.clock = clock;
        let e = app.world.spawn();
        app.world.insert(
            e,
            SkeletonRef {
                skeleton: skeleton.clone(),
            },
        );
        app.world.insert(e, animator);
        app.world.insert(e, PoseOutput::new(1));
        app.world.insert(e, MorphWeights::new());
        app.world.insert(e, SkinningData { matrices: Vec::new() });
        app.world.insert(e, Transform3D::default());
        e
    };

    let real_e = spawn_with_clock(acacia_core::ClockId::REAL);
    let cutscene_e = spawn_with_clock(cutscene);
    let mut time = app.world.resource_mut::<Time>();
    time.add_clock(cutscene).unwrap();
    time.set_clock_scale(cutscene, 2.0).unwrap();
    (app, [game_e, real_e, cutscene_e], cutscene)
}

#[test]
fn frame_animators_respect_game_real_and_custom_clocks() {
    let (mut app, [game_e, real_e, cutscene_e], cutscene) = animators_on_three_clocks(AnimationUpdateMode::Frame);
    app.world.resource_mut::<Time>().set_time_scale(0.0).unwrap();

    tick(&mut app, 0.25, FrameExecution::UpdateOnly);

    close(cursor(&app, game_e), 0.0);
    close(cursor(&app, real_e), 0.25);
    close(cursor(&app, cutscene_e), 0.5);

    app.world
        .resource_mut::<Time>()
        .set_clock_paused(cutscene, true)
        .unwrap();
    tick(&mut app, 0.25, FrameExecution::UpdateOnly);

    close(cursor(&app, game_e), 0.0);
    close(cursor(&app, real_e), 0.5);
    close(cursor(&app, cutscene_e), 0.5);
}

#[test]
fn fixed_animators_respect_game_real_and_custom_clocks() {
    let (mut app, [game_e, real_e, cutscene_e], cutscene) = animators_on_three_clocks(AnimationUpdateMode::Fixed);
    app.world.resource_mut::<Time>().set_time_scale(0.5).unwrap();

    // Half a second at half speed is a quarter second of game time: two
    // fixed steps of a tenth, each of which stands for a fifth of real time.
    tick(&mut app, 0.5, FrameExecution::UpdateOnly);

    close(cursor(&app, game_e), 0.2);
    close(cursor(&app, real_e), 0.4);
    close(cursor(&app, cutscene_e), 0.8);

    app.world
        .resource_mut::<Time>()
        .set_clock_paused(cutscene, true)
        .unwrap();
    tick(&mut app, 0.4, FrameExecution::UpdateOnly);

    close(cursor(&app, game_e), 0.4);
    close(cursor(&app, real_e), 0.8);
    close(cursor(&app, cutscene_e), 0.8);
}
