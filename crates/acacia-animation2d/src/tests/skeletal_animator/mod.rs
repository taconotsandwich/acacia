//! Unit and schedule integration tests for [`crate::skeletal_animator::Animator2D`].

use std::collections::HashMap;
use std::sync::Arc;

use acacia_animation_core::engine::animation_tag_new;
use acacia_animation_core::{
    AnimationCheckpointError, AnimationCheckpoints, AnimationFade, AnimationTagEvent, AnimationUpdateMode, BoneMask,
    LoopMode, TagEventType, TagPayload,
};
use acacia_app::App;
use acacia_binary::{Table, Value as BinaryValue, typed_payload};
use acacia_core::playback::{PlaybackContribution, PlaybackResult, PlaybackStatus, PlaybackStop};
use acacia_core::{Asset, AssetId, Color, Entity, NodePose2D, Vector2};
use acacia_curve::Ease;
use acacia_ecs::change_detection::ChangeReader;
use acacia_ecs::{Active, Changed, FixedTimestep, FrameExecution, World};
use acacia_events::{ArenaReader, EngineEventQueue, EventDrainQuery, EventId, EventPhase, FfiEngineEvent};
use acacia_loader::{AssetServer, Handle};
use acacia_node::{NodeComponent, NodeComponentRegistry};

use crate::AnimationPlugin2D;
use crate::node_descriptors::register_animator_2d_descriptor;
use crate::skeletal_animator::{Animator2D, CHECKPOINT_DOMAIN_2D};
use crate::skeleton::{
    BoneData2D, BoneInheritMode, BonePose2D, PhysicsConstraintData2D, SKELETON2D_FORMAT_VERSION, Skeleton2D, Skin2D,
    SlotBlendMode, SlotData2D, StoredSkeleton2D, StoredSkin2D, encode_skeleton_2d, encode_skin_2d,
};
use crate::tracks::{
    ANIMATION_CLIP_2D_FORMAT_VERSION, AnimationClip2D, Curve2D, Keyframe2D, StoredAnimationClip2D, Timeline2D,
    TrackPlayOptions2D, encode_animation_clip_2d,
};

fn loaded_handle<T: Asset>(id: AssetId, value: T) -> Handle<T> {
    let handle = Handle::<T>::new(id);
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, value));
    handle
}

fn failed_handle<T: Asset>(id: AssetId) -> Handle<T> {
    let handle = Handle::<T>::new(id);
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_failed(
        &handle,
        Arc::new(acacia_loader::AssetError::NotFound("missing clip".into())),
    ));
    handle
}

fn stored_test_skeleton(with_physics: bool) -> StoredSkeleton2D {
    let bones = vec![
        BoneData2D {
            name: "root".into(),
            parent: None,
            length: 0.0,
            setup: BonePose2D::IDENTITY,
            inherit: BoneInheritMode::Normal,
            skin_required: false,
        },
        BoneData2D {
            name: "tip".into(),
            parent: Some(0),
            length: 20.0,
            setup: BonePose2D::new(
                NodePose2D::new(Vector2::new(10.0, 0.0), 0.0, Vector2::ONE),
                Vector2::ZERO,
            ),
            inherit: BoneInheritMode::Normal,
            skin_required: false,
        },
    ];
    let slots = vec![SlotData2D {
        name: "body".into(),
        bone: 0,
        color: Color::WHITE,
        dark_color: None,
        attachment: None,
        blend_mode: SlotBlendMode::Normal,
    }];
    let physics_constraints = if with_physics {
        vec![PhysicsConstraintData2D {
            name: "pendulum".into(),
            order: 0,
            skin_required: false,
            bone: 1,
            inertia: 1.0,
            strength: 80.0,
            damping: 0.85,
            mass_inverse: 1.0,
            wind: 2.0,
            gravity: -9.8,
            mix: 1.0,
            limit: 500.0,
            x: 1.0,
            y: 0.0,
            rotate: 1.0,
            scale_x: 0.0,
            shear_x: 0.0,
            tx_global: true,
            ty_global: false,
            rotate_global: false,
            scale_x_global: false,
            shear_x_global: false,
            wind_global: true,
            gravity_global: true,
            mix_global: false,
        }]
    } else {
        Vec::new()
    };
    StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "hero".into(),
        bones,
        slots,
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
        physics_constraints,
        named_skins: Vec::new(),
        named_clips: Vec::new(),
    }
}

fn make_skeleton(with_physics: bool) -> (AssetId, Handle<Skeleton2D>) {
    let id = AssetId::new();
    let skel = Skeleton2D::from_stored(stored_test_skeleton(with_physics)).expect("valid skeleton");
    (id, loaded_handle(id, skel))
}

fn make_translate_x_clip(
    skeleton_id: AssetId,
    duration: f32,
    end_x: f32,
    tags: Vec<acacia_animation_core::AnimationTag>,
) -> (AssetId, Handle<AnimationClip2D>) {
    let id = AssetId::new();
    let curve = Curve2D::new(vec![
        Keyframe2D::linear(0.0, [0.0]),
        Keyframe2D::linear(duration, [end_x]),
    ])
    .expect("valid linear curve");
    let stored = StoredAnimationClip2D {
        version: ANIMATION_CLIP_2D_FORMAT_VERSION,
        name: "move".into(),
        skeleton: skeleton_id,
        duration,
        timelines: vec![Timeline2D::BoneTranslateX { bone: 0, curve }],
        tags,
        sync_markers: Vec::new(),
    };
    let clip = AnimationClip2D::from_stored(stored).expect("valid clip");
    (id, loaded_handle(id, clip))
}

fn tick_update(app: &mut App, delta_secs: f32) {
    {
        let mut time = app.world.resource_mut::<acacia_app::Time>();
        acacia_app::engine::TimeState::of_mut(&mut time).advance_seconds_before_schedule(delta_secs);
    }
    if let Some(mut fixed) = app.world.get_resource_mut::<FixedTimestep>() {
        fixed.delta_secs = delta_secs;
    }
    app.schedule.run_frame(&mut app.world, FrameExecution::UpdateOnly);
}

fn read_tag_events(world: &mut World) -> Vec<AnimationTagEvent> {
    world.swap_events();
    world
        .events()
        .read_queue::<AnimationTagEvent>()
        .map(|q| q.to_vec())
        .unwrap_or_default()
}

#[test]
fn node_descriptor_round_trips_authored_fields_and_rejects_invalid_speed() {
    let mut world = World::new();
    world.register_component::<Animator2D>("Animator2D");
    let mut registry = NodeComponentRegistry::new();
    register_animator_2d_descriptor(&mut registry);

    let descriptor = registry
        .get_by_name(Animator2D::COMPONENT_NAME)
        .expect("Animator2D descriptor registered");

    // Empty table decodes to authored defaults.
    let e_default = world.spawn();
    (descriptor.deserialize_fn)(&mut world, e_default, &BinaryValue::Table(Table::new())).expect("decode empty table");
    {
        let decoded_default = world.get_component::<Animator2D>(e_default).expect("Animator2D added");
        assert_eq!(decoded_default.skeleton().id(), AssetId::NIL);
        assert_eq!(decoded_default.skin().id(), AssetId::NIL);
        assert_eq!(decoded_default.clip().id(), AssetId::NIL);
        assert_eq!(decoded_default.loop_mode(), LoopMode::Loop);
        assert!(decoded_default.auto_play());
        assert_eq!(decoded_default.speed(), 1.0);
        assert_eq!(decoded_default.update_mode(), AnimationUpdateMode::Frame);
        assert_eq!(decoded_default.clock(), acacia_core::ClockId::GAME);
        assert!(!decoded_default.flip_x());
        assert!(!decoded_default.flip_y());
    }

    // Full authored round-trip ignores runtime track state.
    let skel_id = AssetId::new();
    let skin_id = AssetId::new();
    let clip_id = AssetId::new();
    let mut authored = Animator2D::new(Handle::new(skel_id));
    authored.set_skin_handle(Handle::new(skin_id));
    authored.set_clip_handle(Handle::new(clip_id));
    authored.set_loop_mode(LoopMode::PingPong);
    authored.set_auto_play(false);
    authored.set_speed(1.75);
    authored.set_update_mode(AnimationUpdateMode::Fixed);
    authored.set_clock(acacia_core::ClockId::new("cutscene").unwrap());
    authored.set_flip_x(true);
    authored.set_flip_y(true);
    let _ = authored.play_track_handle(1, Handle::new(clip_id), TrackPlayOptions2D::default());

    let e_src = world.spawn();
    world.add_component(e_src, authored);
    let encoded = (descriptor.serialize_fn.as_ref().unwrap())(&world, e_src)
        .expect("serialize ok")
        .expect("some value");

    let e_dst = world.spawn();
    (descriptor.deserialize_fn)(&mut world, e_dst, &encoded).expect("deserialize ok");
    {
        let round_tripped = world.get_component::<Animator2D>(e_dst).expect("Animator2D decoded");
        assert_eq!(round_tripped.skeleton().id(), skel_id);
        assert_eq!(round_tripped.skin().id(), skin_id);
        assert_eq!(round_tripped.clip().id(), clip_id);
        assert_eq!(round_tripped.loop_mode(), LoopMode::PingPong);
        assert!(!round_tripped.auto_play());
        assert_eq!(round_tripped.speed(), 1.75);
        assert_eq!(round_tripped.update_mode(), AnimationUpdateMode::Fixed);
        assert_eq!(round_tripped.clock(), acacia_core::ClockId::new("cutscene").unwrap());
        assert!(round_tripped.flip_x());
        assert!(round_tripped.flip_y());
        assert_eq!(round_tripped.mixer().track_count(), 0);
    }

    // Negative, NaN, f32-overflowing f64, and non-numeric Speed values are rejected.
    for bad_speed in [
        BinaryValue::Float(-0.25),
        BinaryValue::Float(f64::NAN),
        BinaryValue::Float(f64::INFINITY),
        BinaryValue::Float(1e39),
        BinaryValue::String("fast".into()),
    ] {
        let mut bad_table = Table::new();
        bad_table.insert("Speed".into(), bad_speed);
        let e_bad = world.spawn();
        assert!((descriptor.deserialize_fn)(&mut world, e_bad, &BinaryValue::Table(bad_table)).is_err());
        assert!(world.get_component::<Animator2D>(e_bad).is_none());
    }
}

#[test]
fn frame_and_fixed_clocks_advance_only_matching_animators_and_rendering_never_ticks() {
    let mut app = App::new();
    app.add_plugin(AnimationPlugin2D);
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
    app.add_resource(FixedTimestep::with_fixed_delta(0.1));

    let (skel_id, skel_handle) = make_skeleton(false);
    let (_, clip_handle) = make_translate_x_clip(skel_id, 1.0, 100.0, Vec::new());

    let frame_entity = app.world.spawn();
    let mut frame_anim = Animator2D::new(skel_handle.clone());
    frame_anim.set_clip_handle(clip_handle.clone());
    frame_anim.set_loop_mode(LoopMode::Once);
    frame_anim.set_update_mode(AnimationUpdateMode::Frame);
    app.world.add_component(frame_entity, frame_anim);

    let fixed_entity = app.world.spawn();
    let mut fixed_anim = Animator2D::new(skel_handle.clone());
    fixed_anim.set_clip_handle(clip_handle.clone());
    fixed_anim.set_loop_mode(LoopMode::Once);
    fixed_anim.set_update_mode(AnimationUpdateMode::Fixed);
    app.world.add_component(fixed_entity, fixed_anim);

    let paused_entity = app.world.spawn();
    let mut paused_anim = Animator2D::new(skel_handle);
    paused_anim.set_clip_handle(clip_handle);
    paused_anim.set_auto_play(false);
    app.world.add_component(paused_entity, paused_anim);

    // 0.05s update: smaller than 0.1s fixed step, so FixedUpdate runs 0
    // iterations while Frame advances 0.05s (x = 5.0).
    tick_update(&mut app, 0.05);

    let frame_x = app
        .world
        .get_component::<Animator2D>(frame_entity)
        .unwrap()
        .pose()
        .bone_world_affine(0)
        .unwrap()
        .translation
        .x;
    assert!((frame_x - 5.0).abs() < 1e-4, "expected 5.0, got {frame_x}");
    assert_eq!(
        app.world
            .get_component::<Animator2D>(fixed_entity)
            .unwrap()
            .pose()
            .bone_count(),
        0,
        "Fixed animator must not evaluate when no fixed step ran"
    );
    let paused_x = app
        .world
        .get_component::<Animator2D>(paused_entity)
        .unwrap()
        .pose()
        .bone_world_affine(0)
        .unwrap()
        .translation
        .x;
    assert_eq!(paused_x, 0.0, "auto_play = false keeps setup pose");

    // Another 0.20s update: total 0.25s -> Frame reaches x = 25.0, while
    // Fixed runs two 0.1s ticks -> x = 20.0.
    tick_update(&mut app, 0.20);
    let fixed_x = app
        .world
        .get_component::<Animator2D>(fixed_entity)
        .unwrap()
        .pose()
        .bone_world_affine(0)
        .unwrap()
        .translation
        .x;
    assert!((fixed_x - 20.0).abs() < 1e-4, "expected 20.0, got {fixed_x}");
    let frame_x_2 = app
        .world
        .get_component::<Animator2D>(frame_entity)
        .unwrap()
        .pose()
        .bone_world_affine(0)
        .unwrap()
        .translation
        .x;
    assert!((frame_x_2 - 25.0).abs() < 1e-4, "expected 25.0, got {frame_x_2}");

    // Render-only execution never advances either animator even if time moved.
    {
        let mut time = app.world.resource_mut::<acacia_app::Time>();
        acacia_app::engine::TimeState::of_mut(&mut time).advance_seconds_before_schedule(0.5);
    }
    app.schedule.run_frame(&mut app.world, FrameExecution::RenderOnly);
    assert!(
        (app.world
            .get_component::<Animator2D>(frame_entity)
            .unwrap()
            .pose()
            .bone_world_affine(0)
            .unwrap()
            .translation
            .x
            - 25.0)
            .abs()
            < 1e-4
    );
    assert!(
        (app.world
            .get_component::<Animator2D>(fixed_entity)
            .unwrap()
            .pose()
            .bone_world_affine(0)
            .unwrap()
            .translation
            .x
            - 20.0)
            .abs()
            < 1e-4
    );
}

#[test]
fn settled_idle_animator_does_not_mark_component_changed_every_frame() {
    let mut app = App::new();
    app.add_plugin(AnimationPlugin2D);
    app.add_resource(acacia_app::engine::TimeState::new().into_time());

    let (_, skel_handle) = make_skeleton(false);
    let entity = app.world.spawn();
    let mut anim = Animator2D::new(skel_handle);
    anim.set_auto_play(false);
    app.world.add_component(entity, anim);

    let failed_entity = app.world.spawn();
    app.world.add_component(
        failed_entity,
        Animator2D::new(failed_handle::<Skeleton2D>(AssetId::new())),
    );

    let missing_entity = app.world.spawn();
    app.world
        .add_component(missing_entity, Animator2D::new(Handle::new(AssetId::new())));

    tick_update(&mut app, 0.016);
    assert_eq!(
        app.world
            .get_component::<Animator2D>(entity)
            .unwrap()
            .pose()
            .bone_count(),
        2
    );

    let mut reader = ChangeReader::from_cursor(app.world.change_cursor());
    tick_update(&mut app, 0.016);
    let mut changed = Vec::new();
    app.world
        .query_each_tracked::<Entity, Active, Changed<Animator2D>>(&mut reader, |e| {
            changed.push(e);
        });
    assert!(
        changed.is_empty(),
        "idle or cleared failed/missing Animator2D must not write unchanged state: {changed:?}"
    );
}

#[test]
fn owned_playbacks_track_completion_crossfade_follow_ons_stop_and_missing_clips() {
    let mut app = App::new();
    app.add_plugin(AnimationPlugin2D);
    app.add_resource(acacia_app::engine::TimeState::new().into_time());

    let (skel_id, skel_handle) = make_skeleton(false);
    let (_, clip_a) = make_translate_x_clip(skel_id, 1.0, 50.0, Vec::new());
    let (_, clip_b) = make_translate_x_clip(skel_id, 1.0, 100.0, Vec::new());

    let entity = app.world.spawn();
    let mut animator = Animator2D::new(skel_handle);
    animator.set_auto_play(false);
    let owner_1 = acacia_core::engine::playback_owner_from_raw(101);
    let h1 = animator.play_track_owned(
        0,
        clip_a.clone(),
        TrackPlayOptions2D::default()
            .with_loop_mode(LoopMode::Once)
            .with_owner(owner_1),
    );
    assert_eq!(
        animator.query_playback(h1),
        PlaybackStatus {
            result: PlaybackResult::Active,
            contribution: PlaybackContribution::Active,
        }
    );

    // Invalid track index rejects an owned play immediately.
    let h_rejected = animator.play_track_owned(99, clip_a.clone(), TrackPlayOptions2D::default());
    assert_eq!(
        animator.query_playback(h_rejected),
        PlaybackStatus {
            result: PlaybackResult::Rejected,
            contribution: PlaybackContribution::None,
        }
    );
    app.world.add_component(entity, animator);

    // Step 0.4s: h1 still active.
    tick_update(&mut app, 0.4);
    assert_eq!(
        app.world
            .get_component::<Animator2D>(entity)
            .unwrap()
            .query_playback(h1),
        PlaybackStatus {
            result: PlaybackResult::Active,
            contribution: PlaybackContribution::Active,
        }
    );

    // Interrupt h1 with h2 over a 0.2s crossfade, and chain h3 -> h4 as follow-ons.
    let (h2, h3, h4) = {
        let mut anim = app.world.get_component_mut::<Animator2D>(entity).unwrap();
        let h2 = anim.play_track_owned(
            0,
            clip_b.clone(),
            TrackPlayOptions2D::default()
                .with_loop_mode(LoopMode::Once)
                .with_fade(AnimationFade {
                    seconds: 0.2,
                    curve: Ease::Linear,
                }),
        );
        let h3 = anim.queue_track_owned(0, clip_a.clone(), Some(0.5), TrackPlayOptions2D::default());
        let h4 = anim.queue_track_owned(0, clip_b.clone(), Some(0.5), TrackPlayOptions2D::default());
        (h2, h3, h4)
    };

    // h1 is now Interrupted + Outgoing while fading out; h2 is Active + Active; h3 & h4 wait in queue.
    {
        let anim = app.world.get_component::<Animator2D>(entity).unwrap();
        assert_eq!(
            anim.query_playback(h1),
            PlaybackStatus {
                result: PlaybackResult::Interrupted,
                contribution: PlaybackContribution::Outgoing,
            }
        );
        assert_eq!(
            anim.query_playback(h2),
            PlaybackStatus {
                result: PlaybackResult::Active,
                contribution: PlaybackContribution::Active,
            }
        );
        assert_eq!(
            anim.query_playback(h3),
            PlaybackStatus {
                result: PlaybackResult::Active,
                contribution: PlaybackContribution::None,
            }
        );
    }

    // Stopping queued follow-on h3 cancels h3 and h4 while keeping h2 active.
    app.world
        .get_component_mut::<Animator2D>(entity)
        .unwrap()
        .stop_playback(h3, PlaybackStop::Immediate);
    {
        let anim = app.world.get_component::<Animator2D>(entity).unwrap();
        assert_eq!(anim.query_playback(h3).result, PlaybackResult::Cancelled);
        assert_eq!(anim.query_playback(h4).result, PlaybackResult::Cancelled);
        assert_eq!(anim.query_playback(h2).result, PlaybackResult::Active);
    }

    // Step 0.25s: crossfade finishes -> h1 contribution drops to None; h2 still Active.
    tick_update(&mut app, 0.25);
    {
        let anim = app.world.get_component::<Animator2D>(entity).unwrap();
        assert_eq!(
            anim.query_playback(h1),
            PlaybackStatus {
                result: PlaybackResult::Interrupted,
                contribution: PlaybackContribution::None,
            }
        );
        assert_eq!(anim.query_playback(h2).result, PlaybackResult::Active);
    }

    // Step 0.8s: h2 reaches 1.05s >= 1.0s duration -> Completed + Active (holding final pose).
    tick_update(&mut app, 0.8);
    assert_eq!(
        app.world
            .get_component::<Animator2D>(entity)
            .unwrap()
            .query_playback(h2),
        PlaybackStatus {
            result: PlaybackResult::Completed,
            contribution: PlaybackContribution::Active,
        }
    );

    // Failed clip asset marks owned playback TargetLost on evaluation.
    let bad_clip = failed_handle::<AnimationClip2D>(AssetId::new());
    let h_lost = app
        .world
        .get_component_mut::<Animator2D>(entity)
        .unwrap()
        .play_track_owned(1, bad_clip, TrackPlayOptions2D::default());
    tick_update(&mut app, 0.016);
    assert_eq!(
        app.world
            .get_component::<Animator2D>(entity)
            .unwrap()
            .query_playback(h_lost),
        PlaybackStatus {
            result: PlaybackResult::TargetLost,
            contribution: PlaybackContribution::None,
        }
    );
}

#[test]
fn tag_events_dispatch_to_ecs_events_and_engine_queue_including_track_clear_exits() {
    let mut app = App::new();
    app.add_plugin(AnimationPlugin2D);
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
    app.add_resource(EngineEventQueue::new());

    let (skel_id, skel_handle) = make_skeleton(false);
    let tags = vec![
        animation_tag_new("charge".into(), 0.1, 0.8, TagPayload::None),
        animation_tag_new(
            "hit".into(),
            0.2,
            0.2,
            TagPayload::Map(HashMap::from([("dmg".into(), acacia_value::Value::Int(25))])),
        ),
    ];
    let (_, clip_handle) = make_translate_x_clip(skel_id, 1.0, 40.0, tags);

    let entity = app.world.spawn();
    let mut anim = Animator2D::new(skel_handle);
    anim.set_clip_handle(clip_handle);
    anim.set_loop_mode(LoopMode::Once);
    app.world.add_component(entity, anim);

    tick_update(&mut app, 0.3);

    assert!(
        app.world
            .get_component::<Animator2D>(entity)
            .unwrap()
            .is_tag_active_named("charge")
    );
    let ecs_events = read_tag_events(&mut app.world);
    assert_eq!(ecs_events.len(), 3);
    assert_eq!(
        (&ecs_events[0].tag_name[..], ecs_events[0].event_type),
        ("hit", TagEventType::Enter)
    );
    assert_eq!(
        (&ecs_events[1].tag_name[..], ecs_events[1].event_type),
        ("hit", TagEventType::Exit)
    );
    assert_eq!(
        (&ecs_events[2].tag_name[..], ecs_events[2].event_type),
        ("charge", TagEventType::Enter)
    );

    let mut records = [FfiEngineEvent::default(); 8];
    let mut arena = vec![0u8; 1024];
    let query = EventDrainQuery {
        domain_mask: u32::MAX,
        ..EventDrainQuery::default()
    };
    let batch = app
        .world
        .resource_mut::<EngineEventQueue>()
        .read_batch(query, &mut records, &mut arena);
    assert_eq!(batch.read_count, 3);
    assert_eq!(records[0].event_id, EventId::ANIMATION_TAG.0);
    assert_eq!(records[0].phase, EventPhase::Start as u8);
    let mut reader = ArenaReader::new(
        &arena[records[0].payload_offset as usize..(records[0].payload_offset + records[0].payload_len) as usize],
    );
    assert_eq!(reader.read_str(), Some("hit"));
    assert_eq!(reader.read_u32(), Some(1));
    assert_eq!(reader.read_str(), Some("dmg"));
    assert_eq!(reader.read_u8(), Some(1));
    assert_eq!(reader.read_i32(), Some(25));

    // Clearing track 0 force-exits active range tag "charge" on the next evaluation.
    app.world
        .get_component_mut::<Animator2D>(entity)
        .unwrap()
        .clear_track(0);
    tick_update(&mut app, 0.016);

    assert!(
        !app.world
            .get_component::<Animator2D>(entity)
            .unwrap()
            .is_tag_active_named("charge")
    );
    let exit_events = read_tag_events(&mut app.world);
    assert_eq!(exit_events.len(), 1);
    assert_eq!(exit_events[0].tag_name, "charge");
    assert_eq!(exit_events[0].event_type, TagEventType::Exit);
}

#[test]
fn checkpoint_domain_2d_captures_and_restores_pose_tracks_physics_and_rejects_skeleton_swap() {
    let mut app = App::new();
    app.add_plugin(AnimationPlugin2D);
    acacia_animation_core::engine::checkpoints::install(&mut app);
    app.add_resource(acacia_app::engine::TimeState::new().into_time());

    let (skel_id, skel_handle) = make_skeleton(true);
    let (_, clip_handle) = make_translate_x_clip(skel_id, 1.0, 80.0, Vec::new());

    let entity = app.world.spawn();
    let mut anim = Animator2D::new(skel_handle);
    anim.set_auto_play(false);
    let owner = acacia_core::engine::playback_owner_from_raw(7);
    let play_handle = anim.play_track_owned(
        0,
        clip_handle,
        TrackPlayOptions2D::default()
            .with_loop_mode(LoopMode::Once)
            .with_owner(owner),
    );
    app.world.add_component(entity, anim);

    // Step 1 (0.2s) + queue checkpoint capture for end of Step 2 (0.4s).
    tick_update(&mut app, 0.2);

    let checkpoint = {
        let store = app.world.resource::<AnimationCheckpoints>();
        acacia_animation_core::engine::checkpoints::request_domain(&store, entity, CHECKPOINT_DOMAIN_2D)
    };
    assert_eq!(checkpoint.is_ready(), Ok(false));

    tick_update(&mut app, 0.2);
    assert_eq!(checkpoint.is_ready(), Ok(true));

    let (captured_tip_affine, captured_physics, captured_status) = {
        let a = app.world.get_component::<Animator2D>(entity).unwrap();
        (
            a.pose().bone_world_affine(1).unwrap(),
            a.constraint_state().capture_physics_snapshot(),
            a.query_playback(play_handle),
        )
    };
    assert_eq!(captured_status.result, PlaybackResult::Active);

    // Advance one more step (0.15s) from the captured boundary to record deterministic reference output.
    tick_update(&mut app, 0.15);
    let expected_next_tip = app
        .world
        .get_component::<Animator2D>(entity)
        .unwrap()
        .pose()
        .bone_world_affine(1)
        .unwrap();

    // Advance much further so clip completes and spring settles elsewhere.
    tick_update(&mut app, 0.8);
    assert_eq!(
        app.world
            .get_component::<Animator2D>(entity)
            .unwrap()
            .query_playback(play_handle)
            .result,
        PlaybackResult::Completed
    );

    // Queue restore and run a 0.0s update to verify exact pre-step restored boundary state.
    checkpoint.request_restore().expect("queue restore");
    assert_eq!(checkpoint.is_ready(), Ok(false));
    tick_update(&mut app, 0.0);
    assert_eq!(checkpoint.is_ready(), Ok(true));

    {
        let a = app.world.get_component::<Animator2D>(entity).unwrap();
        assert_eq!(a.restore_revision(), 1);
        assert_eq!(a.pose().bone_world_affine(1).unwrap(), captured_tip_affine);
        assert_eq!(a.constraint_state().capture_physics_snapshot(), captured_physics);
        assert_eq!(a.query_playback(play_handle), captured_status);
    }

    // Replaying the same 0.15s step reproduces the exact post-boundary bone & spring pose.
    tick_update(&mut app, 0.15);
    let replayed_tip = app
        .world
        .get_component::<Animator2D>(entity)
        .unwrap()
        .pose()
        .bone_world_affine(1)
        .unwrap();
    assert_eq!(replayed_tip, expected_next_tip);

    // Swapping to a different Skeleton2D rejects restore without clobbering the new skeleton.
    let (other_id, other_skel) = make_skeleton(false);
    app.world
        .get_component_mut::<Animator2D>(entity)
        .unwrap()
        .set_skeleton_handle(other_skel);
    checkpoint
        .request_restore()
        .expect("queue restore against swapped skeleton");
    tick_update(&mut app, 0.0);
    assert!(matches!(
        checkpoint.is_ready(),
        Err(AnimationCheckpointError::RestoreRejected(_))
    ));
    assert_eq!(
        app.world.get_component::<Animator2D>(entity).unwrap().skeleton().id(),
        other_id
    );
}

#[test]
fn plugin_registers_all_2d_skeletal_and_bone_mask_loaders() {
    let mut app = App::new();
    app.add_plugin(AnimationPlugin2D);

    let registered: Vec<String> = app
        .world
        .resource::<AssetServer>()
        .loader_type_names()
        .map(str::to_owned)
        .collect();
    for expected in [
        "acacia.animation2d.spriteanimationclip",
        "acacia.animation2d.skeleton2d",
        "acacia.animation2d.skin2d",
        "acacia.animation2d.animationclip2d",
        "acacia.animation3d.bonemask",
    ] {
        assert!(
            registered.iter().any(|t| t == expected),
            "AnimationPlugin2D must register loader for {expected}, got {registered:?}"
        );
    }

    // Verify all 4 skeletal/mask binary formats decode through the registered loaders.
    let skel_bytes = encode_skeleton_2d(&stored_test_skeleton(false)).expect("encode skeleton");
    let skin_bytes = encode_skin_2d(&StoredSkin2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "armor".into(),
        skeleton: AssetId::NIL,
        bones: Vec::new(),
        ik_constraints: Vec::new(),
        transform_constraints: Vec::new(),
        path_constraints: Vec::new(),
        physics_constraints: Vec::new(),
        entries: Vec::new(),
    })
    .expect("encode skin");
    let clip_bytes = encode_animation_clip_2d(&StoredAnimationClip2D {
        version: ANIMATION_CLIP_2D_FORMAT_VERSION,
        name: "idle".into(),
        skeleton: AssetId::NIL,
        duration: 0.5,
        timelines: Vec::new(),
        tags: Vec::new(),
        sync_markers: Vec::new(),
    })
    .expect("encode clip");
    let mask_bytes = typed_payload::encode(BoneMask::TYPE_NAME, &BoneMask::new(2)).expect("encode mask");

    let server = app.world.resource::<AssetServer>();
    assert!(
        server
            .load_from_bytes::<Skeleton2D>(AssetId::new(), &skel_bytes)
            .get()
            .is_some()
    );
    assert!(
        server
            .load_from_bytes::<Skin2D>(AssetId::new(), &skin_bytes)
            .get()
            .is_some()
    );
    assert!(
        server
            .load_from_bytes::<AnimationClip2D>(AssetId::new(), &clip_bytes)
            .get()
            .is_some()
    );
    assert!(
        server
            .load_from_bytes::<BoneMask>(AssetId::new(), &mask_bytes)
            .get()
            .is_some()
    );
}

#[test]
fn plugin_and_sprite_inspection_recorder_coexist_in_late_update() {
    let mut app = App::new();
    // Install sprite inspection BEFORE AnimationPlugin2D (as RuntimePlayBackend does).
    crate::inspection::install_sprite_animation_inspection(&mut app);
    app.add_plugin(AnimationPlugin2D);
    app.add_resource(acacia_app::engine::TimeState::new().into_time());

    let sprite_entity = app.world.spawn();
    let sprite_uuid = app.world.assign_id(sprite_entity);
    let sprite_clip = Handle::<crate::SpriteAnimationClip>::new(AssetId::new());
    app.world
        .add_component(sprite_entity, crate::engine::animator_new(sprite_clip));

    let (skel_id, skel_handle) = make_skeleton(false);
    let (_, skel_clip) = make_translate_x_clip(skel_id, 1.0, 50.0, Vec::new());
    let skel_entity = app.world.spawn();
    let mut skel_anim = Animator2D::new(skel_handle);
    skel_anim.set_clip_handle(skel_clip);
    app.world.add_component(skel_entity, skel_anim);

    tick_update(&mut app, 0.2);

    let recorder = app
        .world
        .resource::<crate::inspection::SpriteAnimationInspectionRecorder>();
    assert!(
        recorder
            .animators()
            .any(|(id, rows)| id == sprite_uuid && !rows.is_empty()),
        "AnimationPlugin2D must not overwrite SpriteAnimationInspectionRecorder's LateUpdate system"
    );
    let x = app
        .world
        .get_component::<Animator2D>(skel_entity)
        .unwrap()
        .pose()
        .bone_world_affine(0)
        .unwrap()
        .translation
        .x;
    assert!((x - 10.0).abs() < 1e-4, "skeletal Animator2D also evaluated, got {x}");
}

mod loading_and_checkpoints;
mod parameters;
#[cfg(feature = "native-scripts")]
mod script_api;
