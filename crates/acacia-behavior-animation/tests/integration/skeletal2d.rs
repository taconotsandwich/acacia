//! Integration tests for `acacia.animation2d.play-track-clip` driving
//! `Animator2D` through the behavior runtime.

use acacia_animation2d::Animator2D;
use acacia_animation2d::skeleton::{
    BoneData2D, BoneInheritMode, BonePose2D, SKELETON2D_FORMAT_VERSION, Skeleton2D, SlotBlendMode, SlotData2D,
    StoredSkeleton2D, StoredSkin2D, encode_skeleton_2d,
};
use acacia_animation2d::tracks::{
    ANIMATION_CLIP_2D_FORMAT_VERSION, AnimationClip2D, Curve2D, Keyframe2D, StoredAnimationClip2D, Timeline2D,
    encode_animation_clip_2d,
};
use acacia_behavior::LayerStatus;
use acacia_core::playback::PlaybackResult;
use acacia_core::{AssetId, Color, Entity};
use acacia_loader::AssetServer;

use super::assets;
use super::fixture::{Brain, FRAME, KEY, Scene, Task, Value, WHEN_STARTED, sequence};
use super::tasks::{PLAY_TRACK_CLIP, stop, wait};

fn play_track(clip: AssetId, key: u32) -> Task {
    Task::new(PLAY_TRACK_CLIP)
        .with("Clip", Value::Asset(clip))
        .with("Playback", Value::Id(key))
}

fn animated_skeleton(duration: f32) -> (Scene, Entity, AssetId) {
    let mut scene = Scene::new();
    let entity = scene.spawn();

    let skel_id = AssetId::new();
    let stored_skel = StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "hero".into(),
        bones: vec![BoneData2D {
            name: "root".into(),
            parent: None,
            length: 0.0,
            setup: BonePose2D::IDENTITY,
            inherit: BoneInheritMode::Normal,
            skin_required: false,
        }],
        slots: vec![SlotData2D {
            name: "body".into(),
            bone: 0,
            color: Color::WHITE,
            dark_color: None,
            attachment: None,
            blend_mode: SlotBlendMode::Normal,
        }],
        default_skin: StoredSkin2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "default".into(),
            skeleton: AssetId::NIL,
            bones: Vec::new(),
            ik_constraints: Vec::new(),
            transform_constraints: Vec::new(),
            path_constraints: Vec::new(),
            physics_constraints: Vec::new(),
            entries: Vec::new(),
        },
        ik_constraints: Vec::new(),
        transform_constraints: Vec::new(),
        path_constraints: Vec::new(),
        physics_constraints: Vec::new(),
        named_skins: Vec::new(),
        named_clips: Vec::new(),
    };
    let skel_bytes = encode_skeleton_2d(&stored_skel).expect("encode skeleton");
    let skel_handle = assets::load::<Skeleton2D>(&mut scene.server(), skel_id, "acaciadata", &skel_bytes);

    let clip_id = AssetId::new();
    let curve = Curve2D::new(vec![
        Keyframe2D::linear(0.0, [0.0]),
        Keyframe2D::linear(duration, [10.0]),
    ])
    .expect("curve");
    let stored_clip = StoredAnimationClip2D {
        version: ANIMATION_CLIP_2D_FORMAT_VERSION,
        name: "move".into(),
        skeleton: skel_id,
        duration,
        timelines: vec![Timeline2D::BoneTranslateX { bone: 0, curve }],
        tags: Vec::new(),
        sync_markers: Vec::new(),
    };
    let clip_bytes = encode_animation_clip_2d(&stored_clip).expect("encode clip");
    let _ = assets::load::<AnimationClip2D>(&mut scene.server(), clip_id, "acaciadata", &clip_bytes);

    let animator = acacia_animation2d::engine::animator_2d_new(skel_handle);
    scene.app.world.add_component(entity, animator);

    let _ = scene.app.world.resource::<AssetServer>();
    (scene, entity, clip_id)
}

#[test]
fn play_track_clip_runs_to_completion_and_completes_the_task() {
    let (mut scene, entity, clip) = animated_skeleton(0.5);
    let mut brain = Brain::new(&mut scene, entity, play_track(clip, KEY));

    assert_eq!(brain.frame(&mut scene), LayerStatus::Running);
    let handle = scene.read(entity, |a: &Animator2D| a.get_track_playback(0));
    assert!(handle.is_valid());
    assert_eq!(
        scene.read(entity, |a: &Animator2D| a.query_playback(handle).result),
        PlaybackResult::Active
    );

    // Second 0.25s step reaches 0.5s duration -> completed on next evaluation.
    assert_eq!(brain.run_to_end(&mut scene), LayerStatus::Success);
    assert!(scene.failures().is_empty());
}

#[test]
fn play_track_clip_when_started_wait_and_stop_playback_share_the_key() {
    let (mut scene, entity, clip) = animated_skeleton(2.0);
    let mut brain = Brain::new(
        &mut scene,
        entity,
        sequence([
            play_track(clip, KEY).with("Completion", WHEN_STARTED).into(),
            wait(KEY).into(),
        ]),
    );

    assert_eq!(brain.frame(&mut scene), LayerStatus::Running);
    let handle = scene.read(entity, |a: &Animator2D| a.get_track_playback(0));
    assert!(handle.is_valid());
    assert_eq!(
        scene.read(entity, |a: &Animator2D| a.query_playback(handle).result),
        PlaybackResult::Active
    );
    assert_eq!(scene.read(entity, |a: &Animator2D| a.get_track_time(0)), Some(FRAME));

    let mut stop_seq = Brain::new(
        &mut scene,
        entity,
        sequence([
            play_track(clip, KEY).with("Completion", WHEN_STARTED).into(),
            stop(KEY).with("Stop", Value::Choice("Immediate")).into(),
        ]),
    );
    assert_eq!(stop_seq.frame(&mut scene), LayerStatus::Success);
    assert_eq!(scene.read(entity, |a: &Animator2D| a.get_track_time(0)), None);

    // `OnExit = Immediate` stops and releases an active `WhenFinished` task on brain stop.
    let mut exit_brain = Brain::new(
        &mut scene,
        entity,
        play_track(clip, 0).with("OnExit", Value::Choice("Immediate")),
    );
    assert_eq!(exit_brain.frame(&mut scene), LayerStatus::Running);
    assert!(scene.read(entity, |a: &Animator2D| a.get_track_time(0)).is_some());
    exit_brain.stop(&mut scene);
    assert_eq!(scene.read(entity, |a: &Animator2D| a.get_track_time(0)), None);
}

#[test]
fn play_track_clip_refuses_invalid_configuration_and_missing_animator() {
    let (mut scene, entity, clip) = animated_skeleton(0.5);

    for bad in [
        play_track(clip, 0).with("Track", Value::Int(-1)),
        play_track(clip, 0).with("Track", Value::Int(99)),
        play_track(clip, 0).with("Speed", Value::Float(f32::NAN)),
        play_track(clip, 0).with("MixDuration", Value::Float(-0.1)),
    ] {
        let mut brain = Brain::new(&mut scene, entity, bad);
        assert_eq!(brain.frame(&mut scene), LayerStatus::Failure);
        assert_eq!(scene.failure_kinds(), ["InvalidConfiguration"]);
    }

    let bare = scene.spawn();
    let mut missing = Brain::new(&mut scene, bare, play_track(clip, 0));
    assert_eq!(missing.frame(&mut scene), LayerStatus::Failure);
    let failures = scene.failures();
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].kind, "MissingAnimator");
    assert_eq!(failures[0].message, "The target has no Animator2D.");
}
