//! Tests for unresolved (`AssetState::Loading`) clip waiting and full
//! [`Animator2D`] checkpoint capture/restore across all script-mutable fields
//! and the component enable bit.

use acacia_animation_core::engine::animation_tag_new;
use acacia_animation_core::{
    AnimationCheckpoints, AnimationFade, AnimationUpdateMode, LoopMode, TagEventType, TagPayload,
};
use acacia_app::App;
use acacia_core::playback::{PlaybackContribution, PlaybackResult, PlaybackStatus};
use acacia_core::{AssetId, ClockId};
use acacia_curve::Ease;
use acacia_loader::Handle;

use crate::AnimationPlugin2D;
use crate::skeletal_animator::{Animator2D, CHECKPOINT_DOMAIN_2D};
use crate::skeleton::{SKELETON2D_FORMAT_VERSION, Skeleton2D, Skin2D, StoredSkin2D};
use crate::tracks::{
    ANIMATION_CLIP_2D_FORMAT_VERSION, AnimationClip2D, Curve2D, Keyframe2D, StoredAnimationClip2D, Timeline2D,
    TrackPlayOptions2D,
};

use super::{loaded_handle, make_skeleton, make_translate_x_clip, read_tag_events, stored_test_skeleton, tick_update};

fn loading_clip_handle(id: AssetId) -> Handle<AnimationClip2D> {
    let handle = Handle::<AnimationClip2D>::new(id);
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    handle
}

fn build_clip_value(
    skeleton_id: AssetId,
    duration: f32,
    end_x: f32,
    tags: Vec<acacia_animation_core::AnimationTag>,
) -> AnimationClip2D {
    let curve = Curve2D::new(vec![
        Keyframe2D::linear(0.0, [0.0]),
        Keyframe2D::linear(duration, [end_x]),
    ])
    .expect("valid linear curve");
    AnimationClip2D::from_stored(StoredAnimationClip2D {
        version: ANIMATION_CLIP_2D_FORMAT_VERSION,
        name: "clip".into(),
        skeleton: skeleton_id,
        duration,
        timelines: vec![Timeline2D::BoneTranslateX { bone: 0, curve }],
        tags,
        sync_markers: Vec::new(),
    })
    .expect("valid clip")
}

#[test]
fn loading_clip_waits_at_zero_holds_queue_and_crossfade_and_completes_once() {
    let mut app = App::new();
    app.add_plugin(AnimationPlugin2D);
    app.add_resource(acacia_app::engine::TimeState::new().into_time());

    let (skel_id, skel_handle) = make_skeleton(false);
    let (_, base_clip) = make_translate_x_clip(skel_id, 1.0, 10.0, Vec::new());
    let (_, follow_clip) = make_translate_x_clip(skel_id, 1.0, 200.0, Vec::new());

    // Track 0: base_clip loops at 10 u/s; crossfade into a Loading 0.15s Once
    // clip with a follow-on queued behind it.
    // Track 1: standalone Loading 0.15s Once clip (shorter than 0.30s loading
    // window) to prove Once completion fires exactly once after load.
    let pending_id_0 = AssetId::new();
    let pending_clip_0 = loading_clip_handle(pending_id_0);
    let pending_id_1 = AssetId::new();
    let pending_clip_1 = loading_clip_handle(pending_id_1);

    let entity = app.world.spawn();
    let mut anim = Animator2D::new(skel_handle);
    anim.set_auto_play(false);
    let h_base = anim.play_track_owned(
        0,
        base_clip,
        TrackPlayOptions2D::default().with_loop_mode(LoopMode::Loop),
    );
    app.world.add_component(entity, anim);

    // Advance base_clip to t = 0.2s -> x = 2.0.
    tick_update(&mut app, 0.2);

    let (h_pending_0, h_follow, h_pending_1) = {
        let mut a = app.world.get_component_mut::<Animator2D>(entity).unwrap();
        let h0 = a.play_track_owned(
            0,
            pending_clip_0.clone(),
            TrackPlayOptions2D::default()
                .with_loop_mode(LoopMode::Once)
                .with_fade(AnimationFade {
                    seconds: 0.20,
                    curve: Ease::Linear,
                }),
        );
        let hf = a.queue_track_owned(
            0,
            follow_clip,
            None,
            TrackPlayOptions2D::default()
                .with_loop_mode(LoopMode::Once)
                .with_fade(AnimationFade {
                    seconds: 0.0,
                    curve: Ease::Linear,
                }),
        );
        let h1 = a.play_track_owned(
            1,
            pending_clip_1.clone(),
            TrackPlayOptions2D::default().with_loop_mode(LoopMode::Once),
        );
        (h0, hf, h1)
    };

    // Spend 0.30s (3 x 0.10s) while both clips remain in AssetState::Loading
    // (longer than their 0.15s duration and longer than the 0.20s crossfade).
    for _ in 0..3 {
        tick_update(&mut app, 0.10);
    }

    {
        let a = app.world.get_component::<Animator2D>(entity).unwrap();
        let entry_0 = a.track(0).expect("track 0 entry waiting");
        assert_eq!(entry_0.track_elapsed(), 0.0, "loading clip time must stand still at 0");
        assert_eq!(entry_0.mix_time(), 0.0, "crossfade must not run down while loading");
        assert_eq!(a.mixer().queued_count(0), 1, "follow-on queue must wait while loading");
        assert_eq!(
            a.query_playback(h_pending_0),
            PlaybackStatus {
                result: PlaybackResult::Active,
                contribution: PlaybackContribution::Active,
            }
        );
        assert_eq!(
            a.query_playback(h_base),
            PlaybackStatus {
                result: PlaybackResult::Interrupted,
                contribution: PlaybackContribution::Outgoing,
            }
        );
        assert_eq!(
            a.query_playback(h_follow),
            PlaybackStatus {
                result: PlaybackResult::Active,
                contribution: PlaybackContribution::None,
            }
        );
        // Outgoing base_clip kept advancing at full weight: 0.2s + 0.3s = 0.5s -> x = 5.0.
        let x = a.pose().bone_world_affine(0).unwrap().translation.x;
        assert!((x - 5.0).abs() < 1e-4, "outgoing clip plays on at full weight, got {x}");

        let entry_1 = a.track(1).expect("track 1 entry waiting");
        assert_eq!(entry_1.track_elapsed(), 0.0);
        assert_eq!(a.query_playback(h_pending_1).result, PlaybackResult::Active);
    }

    // Complete loading both 0.15s Once clips (with a tag at t = 0.02s on clip 0).
    let clip_0_val = build_clip_value(
        skel_id,
        0.15,
        100.0,
        vec![animation_tag_new("slash".into(), 0.02, 0.02, TagPayload::None)],
    );
    let clip_1_val = build_clip_value(skel_id, 0.15, 0.0, Vec::new());
    assert!(acacia_loader::engine::handle_set_loaded(&pending_clip_0, clip_0_val));
    assert!(acacia_loader::engine::handle_set_loaded(&pending_clip_1, clip_1_val));

    // A 0.0s evaluation right after load observes the clip at t = 0.0.
    tick_update(&mut app, 0.0);
    {
        let a = app.world.get_component::<Animator2D>(entity).unwrap();
        assert_eq!(a.track(0).unwrap().track_elapsed(), 0.0);
        assert_eq!(a.track(0).unwrap().mix_time(), 0.0);
        assert_eq!(a.mixer().queued_count(0), 1);
    }

    // First 0.05s step after load: crossfade begins (mix_time = 0.05 < 0.20),
    // tag at 0.02s fires, follow-on still waits (0.05 < 0.15), Once still Active.
    tick_update(&mut app, 0.05);
    {
        let a = app.world.get_component::<Animator2D>(entity).unwrap();
        assert!((a.track(0).unwrap().track_elapsed() - 0.05).abs() < 1e-5);
        assert!((a.track(0).unwrap().mix_time() - 0.05).abs() < 1e-5);
        assert_eq!(a.query_playback(h_base).contribution, PlaybackContribution::Outgoing);
        assert_eq!(a.mixer().queued_count(0), 1);
        assert_eq!(a.query_playback(h_pending_1).result, PlaybackResult::Active);
    }
    let tags = read_tag_events(&mut app.world);
    assert_eq!(tags.len(), 2, "point tag at 0.02s enters and exits once: {tags:?}");
    assert_eq!(tags[0].tag_name, "slash");
    assert_eq!(tags[0].event_type, TagEventType::Enter);

    // Next 0.12s step (total 0.17s >= 0.15s duration):
    // - Track 0 promotes h_follow at 0.15s and reports h_pending_0 Completed.
    // - Track 1 transitions h_pending_1 to Completed once.
    tick_update(&mut app, 0.12);
    {
        let a = app.world.get_component::<Animator2D>(entity).unwrap();
        assert_eq!(a.query_playback(h_pending_0).result, PlaybackResult::Completed);
        assert_eq!(a.mixer().queued_count(0), 0);
        assert_eq!(a.query_playback(h_follow).contribution, PlaybackContribution::Active);
        assert!((a.track(0).unwrap().track_elapsed() - 0.02).abs() < 1e-5);
        assert_eq!(a.query_playback(h_pending_1).result, PlaybackResult::Completed);
        assert!(a.track(1).unwrap().just_completed());
    }

    // Further 0.10s step: track 1 Once clip does not re-complete (`just_completed` clears).
    tick_update(&mut app, 0.10);
    {
        let a = app.world.get_component::<Animator2D>(entity).unwrap();
        assert!(!a.track(1).unwrap().just_completed());
        assert_eq!(a.query_playback(h_pending_1).result, PlaybackResult::Completed);
    }
}

#[test]
fn auto_play_loading_clip_starts_at_zero_when_loaded() {
    let mut app = App::new();
    app.add_plugin(AnimationPlugin2D);
    app.add_resource(acacia_app::engine::TimeState::new().into_time());

    let (skel_id, skel_handle) = make_skeleton(false);
    let auto_id = AssetId::new();
    let auto_clip = loading_clip_handle(auto_id);

    let entity = app.world.spawn();
    let mut anim = Animator2D::new(skel_handle);
    anim.set_clip_handle(auto_clip.clone());
    anim.set_loop_mode(LoopMode::Once);
    anim.set_auto_play(true);
    app.world.add_component(entity, anim);

    // Tick 0.40s while auto_play clip is still loading.
    tick_update(&mut app, 0.20);
    tick_update(&mut app, 0.20);
    assert_eq!(
        app.world
            .get_component::<Animator2D>(entity)
            .unwrap()
            .track(0)
            .unwrap()
            .track_elapsed(),
        0.0
    );

    // Load a 0.20s clip translating x -> 40.0 with a point tag at 0.05s.
    let val = build_clip_value(
        skel_id,
        0.20,
        40.0,
        vec![animation_tag_new("boot".into(), 0.05, 0.05, TagPayload::None)],
    );
    assert!(acacia_loader::engine::handle_set_loaded(&auto_clip, val));

    // Step 0.10s after load -> halfway through 0.20s clip (x = 20.0) and tag fires.
    tick_update(&mut app, 0.10);
    let x = app
        .world
        .get_component::<Animator2D>(entity)
        .unwrap()
        .pose()
        .bone_world_affine(0)
        .unwrap()
        .translation
        .x;
    assert!((x - 20.0).abs() < 1e-4, "expected x = 20.0 from t = 0.0, got {x}");
    let tags = read_tag_events(&mut app.world);
    assert_eq!(tags.len(), 2);
    assert_eq!(tags[0].tag_name, "boot");
}

#[test]
fn checkpoint_restores_skin_clip_loop_auto_play_update_mode_clock_and_enable_bit() {
    let mut app = App::new();
    app.add_plugin(AnimationPlugin2D);
    acacia_animation_core::engine::checkpoints::install(&mut app);
    app.add_resource(acacia_app::engine::TimeState::new().into_time());

    // Build a skeleton where physics_constraints[0] is skin_required = true so
    // skin_a (which enables physics constraint 0) swings bone 1 differently
    // from skin_b (which leaves physics constraint 0 inactive).
    let mut stored_skel = stored_test_skeleton(true);
    stored_skel.physics_constraints[0].skin_required = true;
    let skel_id = AssetId::new();
    let skel_val = Skeleton2D::from_stored(stored_skel).expect("valid skeleton");
    let skel_handle = loaded_handle(skel_id, skel_val);

    let skin_a_id = AssetId::new();
    let skin_a = loaded_handle(
        skin_a_id,
        Skin2D::from_stored(
            &StoredSkin2D {
                version: SKELETON2D_FORMAT_VERSION,
                name: "skin_a".into(),
                skeleton: skel_id,
                bones: Vec::new(),
                ik_constraints: Vec::new(),
                transform_constraints: Vec::new(),
                path_constraints: Vec::new(),
                physics_constraints: vec![0],
                entries: Vec::new(),
            },
            None,
        )
        .expect("skin_a"),
    );
    let skin_b_id = AssetId::new();
    let skin_b = loaded_handle(
        skin_b_id,
        Skin2D::from_stored(
            &StoredSkin2D {
                version: SKELETON2D_FORMAT_VERSION,
                name: "skin_b".into(),
                skeleton: skel_id,
                bones: Vec::new(),
                ik_constraints: Vec::new(),
                transform_constraints: Vec::new(),
                path_constraints: Vec::new(),
                physics_constraints: Vec::new(),
                entries: Vec::new(),
            },
            None,
        )
        .expect("skin_b"),
    );

    let (clip_a_id, clip_a) = make_translate_x_clip(skel_id, 1.0, 80.0, Vec::new());
    let (_, clip_b) = make_translate_x_clip(skel_id, 1.0, 10.0, Vec::new());

    let entity = app.world.spawn();
    let mut anim = Animator2D::new(skel_handle);
    anim.set_skin_handle(skin_a);
    anim.set_clip_handle(clip_a.clone());
    anim.set_loop_mode(LoopMode::Once);
    anim.set_auto_play(false);
    anim.set_speed(1.25);
    anim.set_update_mode(AnimationUpdateMode::Frame);
    anim.set_clock(acacia_core::ClockId::GAME);
    anim.set_flip_x(false);
    anim.set_flip_y(true);
    let _ = anim.play_track_handle(0, clip_a, TrackPlayOptions2D::default().with_loop_mode(LoopMode::Once));
    app.world.add_component(entity, anim);

    tick_update(&mut app, 0.15);
    let checkpoint = {
        let store = app.world.resource::<AnimationCheckpoints>();
        acacia_animation_core::engine::checkpoints::request_domain(&store, entity, CHECKPOINT_DOMAIN_2D)
    };
    tick_update(&mut app, 0.15);
    assert_eq!(checkpoint.is_ready(), Ok(true));

    // Record the deterministic pose produced by one more 0.12s step from the capture boundary.
    tick_update(&mut app, 0.12);
    let expected_next_tip = app
        .world
        .get_component::<Animator2D>(entity)
        .unwrap()
        .pose()
        .bone_world_affine(1)
        .unwrap();

    // Mutate every script-changeable field and disable the Animator2D component.
    {
        let mut a = app.world.get_component_mut::<Animator2D>(entity).unwrap();
        a.set_skin_handle(skin_b);
        a.set_clip_handle(clip_b);
        a.set_loop_mode(LoopMode::PingPong);
        a.set_auto_play(true);
        a.set_speed(0.5);
        a.set_update_mode(AnimationUpdateMode::Fixed);
        a.set_clock(acacia_core::ClockId::new("cutscene").unwrap());
        a.set_flip_x(true);
        a.set_flip_y(false);
    }
    assert!(app.world.set_component_enabled::<Animator2D>(entity, false));

    // Restore at a 0.0s boundary and compare every restored field and enable bit.
    checkpoint.request_restore().expect("queue restore");
    tick_update(&mut app, 0.0);
    assert_eq!(checkpoint.is_ready(), Ok(true));

    #[expect(
        clippy::disallowed_methods,
        reason = "test verifies checkpoint restored component enable bit"
    )]
    let restored_enabled = app.world.is_component_enabled::<Animator2D>(entity);
    assert!(restored_enabled, "checkpoint must restore Animator2D enable bit");
    {
        let a = app.world.get_component::<Animator2D>(entity).unwrap();
        assert_eq!(a.skin().id(), skin_a_id);
        assert_eq!(a.clip().id(), clip_a_id);
        assert_eq!(a.loop_mode(), LoopMode::Once);
        assert!(!a.auto_play());
        assert_eq!(a.speed(), 1.25);
        assert_eq!(a.update_mode(), AnimationUpdateMode::Frame);
        assert_eq!(a.clock_id(), ClockId::GAME);
        assert!(!a.flip_x());
        assert!(a.flip_y());
    }

    // Next 0.12s step after restore produces the identical pose (proving skin_a's
    // physics constraint, Frame update_mode, "game" clock, and speed are active).
    tick_update(&mut app, 0.12);
    let replayed_tip = app
        .world
        .get_component::<Animator2D>(entity)
        .unwrap()
        .pose()
        .bone_world_affine(1)
        .unwrap();
    assert_eq!(replayed_tip, expected_next_tip);
}
