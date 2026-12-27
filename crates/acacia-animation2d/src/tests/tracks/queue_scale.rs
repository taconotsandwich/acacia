use std::collections::HashMap;

use acacia_animation_core::AnimationFade;
use acacia_curve::Ease;

use super::{assert_close, asset_id, rig_for_tracks};
use crate::skeleton::{SkeletonConstraintState2D, SkeletonPose2D};
use crate::tracks::{
    ANIMATION_CLIP_2D_FORMAT_VERSION, AnimationClip2D, Curve2D, DeformState2D, Keyframe2D, StoredAnimationClip2D,
    Timeline2D, TrackMixer2D, TrackMixerApplyContext2D, TrackPlayOptions2D,
};

fn build_clip(name: &str, duration: f32, timelines: Vec<Timeline2D>) -> AnimationClip2D {
    AnimationClip2D::from_stored(StoredAnimationClip2D {
        version: ANIMATION_CLIP_2D_FORMAT_VERSION,
        name: name.to_owned(),
        skeleton: asset_id(1),
        duration,
        timelines,
        tags: vec![],
        sync_markers: Vec::new(),
    })
    .expect("valid test clip")
}

#[test]
fn queue_with_time_scale_and_step_subdivisions_switches_at_exact_scaled_trigger() {
    let skel = rig_for_tracks();
    let clip_a_id = asset_id(60);
    let clip_b_id = asset_id(61);

    let clip_a = build_clip(
        "scaled_a",
        1.0,
        vec![Timeline2D::BoneTranslateX {
            bone: 1,
            curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [0.0]), Keyframe2D::linear(1.0, [10.0])]).unwrap(),
        }],
    );
    let clip_b = build_clip(
        "scaled_b",
        1.0,
        vec![Timeline2D::BoneTranslateX {
            bone: 1,
            curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [20.0]), Keyframe2D::linear(1.0, [40.0])]).unwrap(),
        }],
    );
    let clips = HashMap::from([(clip_a_id, clip_a), (clip_b_id, clip_b)]);

    let mut pose = SkeletonPose2D::new(&skel);
    let mut deform = DeformState2D::new();
    let mut cstate = SkeletonConstraintState2D::new(&skel);

    // 1. time_scale = 0.5: after 1.8s real time, track_elapsed = 0.9s (trigger = 1.0s).
    // A further dt = 0.15s real time only reaches 0.975s (< 1.0s) and must not switch early.
    let mut slow = TrackMixer2D::new();
    slow.set_animation(0, clip_a_id, TrackPlayOptions2D::default().with_time_scale(0.5))
        .unwrap();
    slow.queue_animation(
        0,
        clip_b_id,
        Some(1.0),
        TrackPlayOptions2D::default().with_time_scale(2.0),
    )
    .unwrap();
    slow.step_and_apply(
        &skel,
        &mut pose,
        &mut deform,
        &mut cstate,
        &TrackMixerApplyContext2D {
            delta_seconds: 1.8,
            ..TrackMixerApplyContext2D::default()
        },
        |id| clips.get(&id),
    );
    assert_eq!(slow.track(0).unwrap().clip_id(), Some(clip_a_id));
    assert_close(slow.track(0).unwrap().track_elapsed(), 0.9, 1e-5);

    slow.step_and_apply(
        &skel,
        &mut pose,
        &mut deform,
        &mut cstate,
        &TrackMixerApplyContext2D {
            delta_seconds: 0.15,
            ..TrackMixerApplyContext2D::default()
        },
        |id| clips.get(&id),
    );
    assert_eq!(
        slow.track(0).unwrap().clip_id(),
        Some(clip_a_id),
        "time_scale 0.5 at 0.975s must not switch before trigger 1.0s"
    );
    assert_close(slow.track(0).unwrap().track_elapsed(), 0.975, 1e-5);

    // Stepping dt = 0.25s real time uses 0.05s real time (0.025s scaled) to reach trigger 1.0s,
    // then runs clip_b (time_scale = 2.0) for the remaining 0.20s real time -> clip_b elapsed = 0.40s.
    slow.step_and_apply(
        &skel,
        &mut pose,
        &mut deform,
        &mut cstate,
        &TrackMixerApplyContext2D {
            delta_seconds: 0.25,
            ..TrackMixerApplyContext2D::default()
        },
        |id| clips.get(&id),
    );
    assert_eq!(slow.track(0).unwrap().clip_id(), Some(clip_b_id));
    assert_close(slow.track(0).unwrap().track_elapsed(), 0.40, 1e-5);

    // 2. time_scale = 2.0: trigger = 1.0s is reached in 0.5s real time.
    // Stepping dt = 0.6s real time in one step must switch at 0.5s real time and run clip_b
    // (time_scale = 1.0) for the remaining 0.1s real time in the same frame.
    let mut fast = TrackMixer2D::new();
    fast.set_animation(0, clip_a_id, TrackPlayOptions2D::default().with_time_scale(2.0))
        .unwrap();
    fast.queue_animation(0, clip_b_id, Some(1.0), TrackPlayOptions2D::default())
        .unwrap();
    fast.step_and_apply(
        &skel,
        &mut pose,
        &mut deform,
        &mut cstate,
        &TrackMixerApplyContext2D {
            delta_seconds: 0.6,
            ..TrackMixerApplyContext2D::default()
        },
        |id| clips.get(&id),
    );
    assert_eq!(
        fast.track(0).unwrap().clip_id(),
        Some(clip_b_id),
        "time_scale 2.0 over dt=0.6s must reach trigger 1.0s without waiting an extra frame"
    );
    assert_close(fast.track(0).unwrap().track_elapsed(), 0.1, 1e-5);

    // 3. time_scale = 0.0: a paused entry at elapsed = 0.9s (< trigger 1.0s) never switches by time.
    let mut paused = TrackMixer2D::new();
    paused
        .set_animation(0, clip_a_id, TrackPlayOptions2D::default().with_time_scale(1.0))
        .unwrap();
    paused
        .queue_animation(0, clip_b_id, Some(1.0), TrackPlayOptions2D::default())
        .unwrap();
    paused.step_and_apply(
        &skel,
        &mut pose,
        &mut deform,
        &mut cstate,
        &TrackMixerApplyContext2D {
            delta_seconds: 0.9,
            ..TrackMixerApplyContext2D::default()
        },
        |id| clips.get(&id),
    );
    paused.track_mut(0).unwrap().set_time_scale(0.0).unwrap();
    paused.step_and_apply(
        &skel,
        &mut pose,
        &mut deform,
        &mut cstate,
        &TrackMixerApplyContext2D {
            delta_seconds: 0.5,
            ..TrackMixerApplyContext2D::default()
        },
        |id| clips.get(&id),
    );
    assert_eq!(
        paused.track(0).unwrap().clip_id(),
        Some(clip_a_id),
        "time_scale 0.0 before trigger must never switch"
    );
    assert_close(paused.track(0).unwrap().track_elapsed(), 0.9, 1e-5);

    // 4. Mid-crossfade step-subdivision invariance: one large step (dt = 1.7s, landing 0.1s into
    // the 0.2s crossfade after switching at 1.6s real time) vs 17 small steps (dt = 0.1s).
    let fade = AnimationFade {
        seconds: 0.2,
        curve: Ease::InOutQuad,
    };
    let make_subdiv_mixer = || {
        let mut m = TrackMixer2D::new();
        m.set_animation(0, clip_a_id, TrackPlayOptions2D::default().with_time_scale(0.5))
            .unwrap();
        m.queue_animation(
            0,
            clip_b_id,
            None, // (1.0 - 0.2) = 0.8s clip_a elapsed -> 1.6s real time
            TrackPlayOptions2D::default().with_fade(fade).with_time_scale(2.0),
        )
        .unwrap();
        m
    };

    let mut big_mixer = make_subdiv_mixer();
    let mut big_pose = SkeletonPose2D::new(&skel);
    let mut big_cstate = SkeletonConstraintState2D::new(&skel);
    big_mixer.step_and_apply(
        &skel,
        &mut big_pose,
        &mut deform,
        &mut big_cstate,
        &TrackMixerApplyContext2D {
            delta_seconds: 1.7,
            ..TrackMixerApplyContext2D::default()
        },
        |id| clips.get(&id),
    );

    let mut small_mixer = make_subdiv_mixer();
    let mut small_pose = SkeletonPose2D::new(&skel);
    let mut small_cstate = SkeletonConstraintState2D::new(&skel);
    for _ in 0..17 {
        small_mixer.step_and_apply(
            &skel,
            &mut small_pose,
            &mut deform,
            &mut small_cstate,
            &TrackMixerApplyContext2D {
                delta_seconds: 0.1,
                ..TrackMixerApplyContext2D::default()
            },
            |id| clips.get(&id),
        );
    }

    assert_eq!(
        big_mixer.track(0).unwrap().clip_id(),
        small_mixer.track(0).unwrap().clip_id()
    );
    assert_close(
        big_mixer.track(0).unwrap().track_elapsed(),
        small_mixer.track(0).unwrap().track_elapsed(),
        1e-4,
    );
    assert_close(
        big_mixer.track(0).unwrap().mix_time(),
        small_mixer.track(0).unwrap().mix_time(),
        1e-4,
    );
    assert_close(big_pose.bone_local_pose(1).unwrap().trs.position.x, 16.25, 1e-3);
    assert_close(
        big_pose.bone_local_pose(1).unwrap().trs.position.x,
        small_pose.bone_local_pose(1).unwrap().trs.position.x,
        1e-4,
    );
}
