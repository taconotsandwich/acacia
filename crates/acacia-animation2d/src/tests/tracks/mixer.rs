use acacia_core::engine::{ToGlam, playback_owner_from_raw};
use acacia_core::{NodePose2D, Vector2};
use std::collections::HashMap;
use std::f32::consts::{PI, TAU};

use acacia_animation_core::engine::{animation_tag_new, bone_mask_from_weights};
use acacia_animation_core::{AnimationFade, LoopMode, TagEventType, TagPayload};
use acacia_curve::Ease;
use glam::Vec2;

use super::{assert_close, assert_vec2_close, asset_id, rig_for_tracks};
use crate::skeleton::{BoneInheritMode, BonePose2D, ResolvedAttachment2D, SkeletonConstraintState2D, SkeletonPose2D};
use crate::tracks::{
    ANIMATION_CLIP_2D_FORMAT_VERSION, AnimationClip2D, Curve2D, CurveSegment2D, DeformKey2D, DeformState2D,
    DeformTimeline2D, IKConstraintKey2D, IKConstraintTimeline2D, Keyframe2D, PhysicsChannel2D,
    PhysicsConstraintResetTimeline2D, ScalarCurveSegment2D, SequenceKeyValue2D, SequenceMode2D, SequenceTimeline2D,
    SteppedCurve2D, SteppedKey2D, StoredAnimationClip2D, Timeline2D, TrackMixBlend, TrackMixer2D,
    TrackMixerApplyContext2D, TrackPlayOptions, TrackPlayOptions2D,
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
fn all_bone_and_slot_timelines_apply_setup_first_replace_and_add_blends() {
    let skel = rig_for_tracks();
    let clip_base_id = asset_id(10);
    let clip_layer_id = asset_id(11);
    let clip_add_id = asset_id(12);
    let clip_spin_id = asset_id(13);

    // Base clip on Track 0 exercises TranslateX/Y, Scale, Shear, Inherit, SlotAttachment,
    // SlotRgba2, Sequence, and DrawOrder.
    let clip_base = build_clip(
        "base",
        1.0,
        vec![
            Timeline2D::BoneRotate {
                bone: 2,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [2.97])]).unwrap(), // ~+170 deg
            },
            Timeline2D::BoneTranslateX {
                bone: 2,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [6.0])]).unwrap(),
            },
            Timeline2D::BoneTranslateY {
                bone: 2,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [4.0])]).unwrap(),
            },
            Timeline2D::BoneScale {
                bone: 2,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [1.0, 2.0])]).unwrap(),
            },
            Timeline2D::BoneShear {
                bone: 2,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [0.2, -0.2])]).unwrap(),
            },
            Timeline2D::BoneInherit {
                bone: 3,
                curve: SteppedCurve2D::from_keys(vec![SteppedKey2D::new(0.0, BoneInheritMode::NoScale)]).unwrap(),
            },
            Timeline2D::SlotRgba2 {
                slot: 1,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [0.2, 0.4, 0.6, 0.8, 0.1, 0.2, 0.3])]).unwrap(),
            },
            Timeline2D::Sequence(SequenceTimeline2D {
                slot: 2,
                attachment: "fx_strip".to_owned(),
                default_delay: 0.2,
                curve: SteppedCurve2D::from_keys(vec![SteppedKey2D::new(
                    0.0,
                    SequenceKeyValue2D {
                        mode: SequenceMode2D::Loop,
                        index: 0,
                        delay: 0.2,
                    },
                )])
                .unwrap(),
            }),
            Timeline2D::DrawOrder {
                curve: SteppedCurve2D::from_keys(vec![SteppedKey2D::new(0.0, Some(vec![3, 2, 1, 0]))]).unwrap(),
            },
        ],
    );

    // Layer clip on Track 1 blends over Track 0 with Replace at alpha = 0.5:
    // - Rotate -2.97 (~-170 deg) takes shortest 20-deg arc across PI (midpoint -> +/-PI)!
    // - ScaleX flips sign (+1.0 -> -3.0): at alpha = 0.5 magnitude lerps 1 -> 3 (= 2.0)
    //   and sign flips to -2.0 without collapsing through zero.
    // - SlotRgb & SlotAlpha & SlotAttachment override slot states.
    let clip_layer = build_clip(
        "layer",
        1.0,
        vec![
            Timeline2D::BoneRotate {
                bone: 2,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [-2.97])]).unwrap(),
            },
            Timeline2D::BoneScaleX {
                bone: 2,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [-3.0])]).unwrap(),
            },
            Timeline2D::BoneScaleY {
                bone: 2,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [4.0])]).unwrap(),
            },
            Timeline2D::SlotRgb {
                slot: 1,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [1.0, 0.8, 0.2])]).unwrap(),
            },
            Timeline2D::SlotAlpha {
                slot: 1,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [0.4])]).unwrap(),
            },
            Timeline2D::SlotAttachment {
                slot: 0,
                curve: SteppedCurve2D::from_keys(vec![SteppedKey2D::new(0.0, Some("boot_alt".to_owned()))]).unwrap(),
            },
        ],
    );

    // Additive clip on Track 2 adds BoneTranslate, BoneShearX/Y, BoneScaleY (+0.5), and SlotRgb2.
    let clip_add = build_clip(
        "add",
        1.0,
        vec![
            Timeline2D::BoneTranslate {
                bone: 2,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [1.5, -2.5])]).unwrap(),
            },
            Timeline2D::BoneScaleY {
                bone: 2,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [1.5])]).unwrap(),
            },
            Timeline2D::BoneShearX {
                bone: 2,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [0.1])]).unwrap(),
            },
            Timeline2D::BoneShearY {
                bone: 2,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [0.3])]).unwrap(),
            },
            Timeline2D::SlotRgb2 {
                slot: 1,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [1.0, 1.0, 1.0, 0.2, 0.1, 0.0])]).unwrap(),
            },
        ],
    );

    // Multi-turn spin clip (0 -> TAU) with shortest_rotation = false at alpha = 0.5 -> PI!
    let clip_spin = build_clip(
        "spin",
        1.0,
        vec![Timeline2D::BoneRotate {
            bone: 1,
            curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [0.0]), Keyframe2D::linear(1.0, [TAU])]).unwrap(),
        }],
    );

    let mut clips = HashMap::new();
    clips.insert(clip_base_id, clip_base);
    clips.insert(clip_layer_id, clip_layer);
    clips.insert(clip_add_id, clip_add);
    clips.insert(clip_spin_id, clip_spin);

    let mut mixer = TrackMixer2D::new();
    mixer
        .set_animation(
            0,
            clip_base_id,
            TrackPlayOptions2D::default().with_loop_mode(LoopMode::Loop),
        )
        .unwrap();
    mixer
        .set_animation(
            1,
            clip_layer_id,
            TrackPlayOptions2D::default()
                .with_mix_blend(TrackMixBlend::Replace)
                .with_alpha(0.5),
        )
        .unwrap();
    mixer
        .set_animation(
            2,
            clip_add_id,
            TrackPlayOptions2D::default().with_mix_blend(TrackMixBlend::Add),
        )
        .unwrap();
    mixer
        .set_animation(
            3,
            clip_spin_id,
            TrackPlayOptions2D::default()
                .with_shortest_rotation(false)
                .with_alpha(0.5),
        )
        .unwrap();

    let mut pose = SkeletonPose2D::new(&skel);
    let mut deform = DeformState2D::new();
    let mut cstate = SkeletonConstraintState2D::new(&skel);

    mixer.step_and_apply(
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

    let torso = pose.bone_local_pose(2).unwrap();
    // Torso setup pos is (0, 10); Track 0 adds (6, 4) -> (6, 14); Track 2 adds (1.5, -2.5) -> (7.5, 11.5).
    assert_vec2_close(torso.trs.position.to_glam(), Vec2::new(7.5, 11.5), 1e-4);
    // Shortest arc midpoint between +2.97 and -2.97 lands at +/-PI!
    assert_close(torso.trs.rotation.abs(), PI, 1e-3);
    // ScaleX opposite-sign blend (+1 -> -3 at alpha 0.5) -> -2.0;
    // ScaleY (2 -> 4 at 0.5 = 3.0) + Add (1.5 - 1.0 = +0.5) -> 3.5.
    assert_vec2_close(torso.trs.scale.to_glam(), Vec2::new(-2.0, 3.5), 1e-4);
    assert_vec2_close(torso.shear.to_glam(), Vec2::new(0.3, 0.1), 1e-4);
    assert_eq!(pose.bone_inherit_mode(3), Some(BoneInheritMode::NoScale));

    // Multi-turn spin at t = 0.5 is PI, scaled by alpha = 0.5 -> PI / 2; step another 0.5s to t = 1.0 (TAU * 0.5 = PI)!
    assert_close(pose.bone_local_pose(1).unwrap().trs.rotation, PI * 0.5, 1e-4);

    // Slot 0 swapped to boot_alt, draw order reversed, sequence at t=0.5 / 0.2 = step 2 -> frame 2.
    assert_eq!(pose.slot(0).unwrap().attachment.as_deref(), Some("boot_alt"));
    assert_eq!(pose.draw_order(), &[3, 2, 1, 0]);
    assert_eq!(pose.slot(2).unwrap().sequence_index, Some(2));
    // Slot 1 light RGBA: Track 0 (0.2, 0.4, 0.6, 0.8) -> Track 1 @ 0.5 (0.6, 0.6, 0.4, 0.6);
    // Track 2 Add has setup (1, 1, 1) so adds 0.
    let s1 = pose.slot(1).unwrap();
    assert_close(s1.color.r(), 0.6, 1e-4);
    assert_close(s1.color.g(), 0.6, 1e-4);
    assert_close(s1.color.b(), 0.4, 1e-4);
    assert_close(s1.color.a(), 0.6, 1e-4);
    // Dark RGB: Track 0 (0.1, 0.2, 0.3) + Track 2 Add (0.2 - 0, 0.1 - 0, 0.0 - 0) = (0.3, 0.3, 0.3).
    let dark = s1.dark_color.expect("dark color active");
    assert_close(dark.r(), 0.3, 1e-4);
    assert_close(dark.g(), 0.3, 1e-4);
    assert_close(dark.b(), 0.3, 1e-4);

    // Verify First vs Replace on step_and_apply_onto over a procedural pre-pose!
    let mut proc_mixer = TrackMixer2D::new();
    let proc_clip_id = asset_id(14);
    clips.insert(
        proc_clip_id,
        build_clip(
            "proc",
            1.0,
            vec![
                Timeline2D::BoneTranslateX {
                    bone: 1,
                    curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [10.0])]).unwrap(),
                },
                Timeline2D::BoneTranslateY {
                    bone: 1,
                    curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [10.0])]).unwrap(),
                },
            ],
        ),
    );
    // Pre-pose bone 1 to (20.0, 20.0) (setup is (0.0, -10.0)).
    pose.reset_to_setup_pose(&skel);
    pose.set_bone_local_pose(
        1,
        BonePose2D::new(
            NodePose2D::new(Vector2::new(20.0, 20.0), 0.0, Vector2::ONE),
            Vector2::ZERO,
        ),
    );
    // Track 0 with First @ alpha 0.5 resets from setup: X = 0 + 10*0.5 = 5.0, Y = -10 + 10*0.5 = -5.0!
    proc_mixer
        .set_animation(
            0,
            proc_clip_id,
            TrackPlayOptions2D::default()
                .with_mix_blend(TrackMixBlend::First)
                .with_alpha(0.5),
        )
        .unwrap();
    proc_mixer.step_and_apply_onto(
        &skel,
        &mut pose,
        &mut deform,
        &mut cstate,
        &TrackMixerApplyContext2D::default(),
        |id| clips.get(&id),
    );
    assert_vec2_close(
        pose.bone_local_pose(1).unwrap().trs.position.to_glam(),
        Vec2::new(5.0, -5.0),
        1e-4,
    );

    // With Replace @ alpha 0.5, blends over procedural (20, 20) toward target (10, 0) -> (15, 10)!
    pose.set_bone_local_pose(
        1,
        BonePose2D::new(
            NodePose2D::new(Vector2::new(20.0, 20.0), 0.0, Vector2::ONE),
            Vector2::ZERO,
        ),
    );
    proc_mixer
        .set_animation(
            0,
            proc_clip_id,
            TrackPlayOptions2D::default()
                .with_mix_blend(TrackMixBlend::Replace)
                .with_alpha(0.5),
        )
        .unwrap();
    proc_mixer.step_and_apply_onto(
        &skel,
        &mut pose,
        &mut deform,
        &mut cstate,
        &TrackMixerApplyContext2D::default(),
        |id| clips.get(&id),
    );
    assert_vec2_close(
        pose.bone_local_pose(1).unwrap().trs.position.to_glam(),
        Vec2::new(15.0, 10.0),
        1e-4,
    );
}

#[test]
fn deform_timelines_blend_across_tracks_and_drive_both_mesh_vertices_and_deformable_path_constraints() {
    let skel = rig_for_tracks();
    let ffd_base_id = asset_id(20);
    let ffd_add_id = asset_id(21);

    // Track 0 bends both chest_mesh (slot 1, 4 verts) and guide_path (slot 3, 6 control verts, lifting path Y by +30)!
    let ffd_base = build_clip(
        "ffd_base",
        1.0,
        vec![
            Timeline2D::Deform(DeformTimeline2D {
                slot: 1,
                skin: None,
                attachment: "chest_mesh".to_owned(),
                vertex_count: 4,
                keys: vec![DeformKey2D {
                    time: 0.0,
                    offset: 0,
                    deltas: vec![Vec2::new(2.0, 0.0), Vec2::new(4.0, 0.0), Vec2::ZERO, Vec2::ZERO],
                    curve: ScalarCurveSegment2D::Linear,
                }],
            }),
            Timeline2D::Deform(DeformTimeline2D {
                slot: 3,
                skin: None,
                attachment: "guide_path".to_owned(),
                vertex_count: 6,
                keys: vec![DeformKey2D {
                    time: 0.0,
                    offset: 0,
                    deltas: vec![Vec2::new(0.0, 30.0); 6],
                    curve: ScalarCurveSegment2D::Linear,
                }],
            }),
        ],
    );
    // Track 1 adds (+1, +5) onto vertex 1 of chest_mesh via TrackMixBlend::Add.
    let ffd_add = build_clip(
        "ffd_add",
        1.0,
        vec![Timeline2D::Deform(DeformTimeline2D {
            slot: 1,
            skin: None,
            attachment: "chest_mesh".to_owned(),
            vertex_count: 4,
            keys: vec![DeformKey2D {
                time: 0.0,
                offset: 1,
                deltas: vec![Vec2::new(1.0, 5.0)],
                curve: ScalarCurveSegment2D::Linear,
            }],
        })],
    );

    let clips = HashMap::from([(ffd_base_id, ffd_base), (ffd_add_id, ffd_add)]);
    let mut mixer = TrackMixer2D::new();
    mixer
        .set_animation(0, ffd_base_id, TrackPlayOptions2D::default())
        .unwrap();
    mixer
        .set_animation(
            1,
            ffd_add_id,
            TrackPlayOptions2D::default().with_mix_blend(TrackMixBlend::Add),
        )
        .unwrap();

    let mut pose = SkeletonPose2D::new(&skel);
    let mut deform = DeformState2D::new();
    let mut cstate = SkeletonConstraintState2D::new(&skel);
    mixer.step_and_apply(
        &skel,
        &mut pose,
        &mut deform,
        &mut cstate,
        &TrackMixerApplyContext2D::default(),
        |id| clips.get(&id),
    );

    // Deformable Path constraint on bone 5 (percent = 0.5 along [0..100] lifted by Y = +30) lands at (50, 30)!
    assert_vec2_close(
        pose.bone_world_affine(5).unwrap().translation,
        Vec2::new(50.0, 30.0),
        1e-2,
    );

    // Deform chest_mesh vertices (on torso bone 2 at world (0, 10)):
    // local v0=(0,0)+(2,0)=(2,0) -> world (2, 10); local v1=(10,0)+(4+1, 5)=(15,5) -> world (15, 15).
    let Some(ResolvedAttachment2D::Mesh { vertices, .. }) = skel.default_attachment(1, "chest_mesh") else {
        panic!("expected chest_mesh");
    };
    let mut world_verts = Vec::new();
    assert!(pose.deform_vertices(2, vertices, deform.offsets(1, "chest_mesh"), &mut world_verts));
    assert_vec2_close(world_verts[0], Vec2::new(2.0, 10.0), 1e-4);
    assert_vec2_close(world_verts[1], Vec2::new(15.0, 15.0), 1e-4);
}

#[test]
fn constraint_timelines_animate_ik_transform_path_single_and_global_physics_and_physics_reset() {
    let skel = rig_for_tracks();
    let clip_id = asset_id(30);

    // Animates IK mix 0 -> 1 (aiming arm bone 3 from world (10,10) to ik_goal at (10,25), +90 deg),
    // Transform mix_x 0 -> 1 (shifting leg bone 1 X by +20), PathPosition 0.5 -> 1.0 (moving bone 5 to X=100),
    // global Physics Wind to 200, and triggers a PhysicsConstraintReset at t = 0.5s!
    let clip = build_clip(
        "constraints",
        1.0,
        vec![
            Timeline2D::IKConstraint(IKConstraintTimeline2D {
                constraint: 0,
                keys: vec![IKConstraintKey2D {
                    time: 0.0,
                    mix: 1.0,
                    softness: 0.0,
                    bend_direction: 1,
                    compress: false,
                    stretch: true,
                    curve: CurveSegment2D::Linear,
                }],
            }),
            Timeline2D::TransformConstraint {
                constraint: 0,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [0.0, 1.0, 0.0, 0.0, 0.0, 0.0])]).unwrap(),
            },
            Timeline2D::PathConstraintPosition {
                constraint: 0,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [1.0])]).unwrap(),
            },
            Timeline2D::PathConstraintSpacing {
                constraint: 0,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [0.0])]).unwrap(),
            },
            Timeline2D::PathConstraintMix {
                constraint: 0,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [1.0, 1.0, 1.0])]).unwrap(),
            },
            Timeline2D::PhysicsConstraint {
                constraint: None,
                channel: PhysicsChannel2D::Wind,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [200.0])]).unwrap(),
            },
            Timeline2D::PhysicsConstraintReset(PhysicsConstraintResetTimeline2D {
                constraint: Some(0),
                times: vec![0.5],
            }),
        ],
    );

    let clips = HashMap::from([(clip_id, clip)]);
    let mut mixer = TrackMixer2D::new();
    mixer.set_animation(0, clip_id, TrackPlayOptions2D::default()).unwrap();

    let mut pose = SkeletonPose2D::new(&skel);
    let mut deform = DeformState2D::new();
    let mut cstate = SkeletonConstraintState2D::new(&skel);

    // Step 1: 0.0 -> 0.2s (does not cross reset at 0.5s): wind 200 drives pendant spring X > 0!
    mixer.step_and_apply(
        &skel,
        &mut pose,
        &mut deform,
        &mut cstate,
        &TrackMixerApplyContext2D {
            delta_seconds: 0.2,
            ..TrackMixerApplyContext2D::default()
        },
        |id| clips.get(&id),
    );
    // IK aimed arm tip at (10, 25):
    let arm_tip = pose
        .bone_world_affine(3)
        .unwrap()
        .transform_point2(Vec2::new(15.0, 0.0));
    assert_vec2_close(arm_tip, Vec2::new(10.0, 25.0), 1e-3);
    // Transform shifted leg X to +20:
    assert_close(pose.bone_local_pose(1).unwrap().trs.position.x, 20.0, 1e-4);
    // Path moved rider to X = 100:
    assert_vec2_close(
        pose.bone_world_affine(5).unwrap().translation,
        Vec2::new(100.0, 0.0),
        1e-2,
    );
    let spring_before_reset = cstate.physics_states[0].translation_offset().x;
    assert!(
        spring_before_reset > 0.5,
        "wind 200 must build spring offset: {spring_before_reset}"
    );

    // Step 2: 0.2 -> 0.5s crosses PhysicsConstraintReset at t = 0.5s (with dt_sim = 0 on pose check after reset):
    // First cross 0.5s with small dt = 0.3s -> reset clears accumulated state from step 1 BEFORE solving step 2,
    // and seeking/crossing with tiny step leaves offset near zero compared to an unreset trajectory!
    let mut unreset_state = cstate.clone();
    mixer.step_and_apply(
        &skel,
        &mut pose,
        &mut deform,
        &mut cstate,
        &TrackMixerApplyContext2D {
            delta_seconds: 0.301,
            ..TrackMixerApplyContext2D::default()
        },
        |id| clips.get(&id),
    );
    // Without reset, continuing from `unreset_state` for 0.301s accumulates much larger displacement:
    crate::skeleton::evaluate_pose_with_constraints(
        &skel,
        &mut pose,
        &mut unreset_state,
        &crate::skeleton::SkeletonConstraintContext2D {
            delta_seconds: 0.301,
            ..crate::skeleton::SkeletonConstraintContext2D::default()
        },
    );
    assert!(
        cstate.physics_states[0].translation_offset().x < unreset_state.physics_states[0].translation_offset().x * 0.5,
        "crossing physics reset timestamp at 0.5s must clear prior spring momentum"
    );
}

#[test]
fn crossfade_mix_table_hold_previous_empty_animation_and_follow_on_queue_preserve_continuity() {
    let skel = rig_for_tracks();
    let clip_a_id = asset_id(40);
    let clip_b_id = asset_id(41);

    // Clip A keys leg X = +20, torso X = +10, and swaps slot 0 to "boot_alt".
    let clip_a = build_clip(
        "clip_a",
        1.0,
        vec![
            Timeline2D::BoneTranslateX {
                bone: 1,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [20.0])]).unwrap(),
            },
            Timeline2D::BoneTranslateX {
                bone: 2,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [10.0])]).unwrap(),
            },
            Timeline2D::SlotAttachment {
                slot: 0,
                curve: SteppedCurve2D::from_keys(vec![SteppedKey2D::new(0.0, Some("boot_alt".to_owned()))]).unwrap(),
            },
        ],
    );
    // Clip B keys ONLY torso X = +30 (leg X and slot 0 are NOT keyed by Clip B!).
    let clip_b = build_clip(
        "clip_b",
        1.0,
        vec![Timeline2D::BoneTranslateX {
            bone: 2,
            curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [30.0])]).unwrap(),
        }],
    );
    let clips = HashMap::from([(clip_a_id, clip_a), (clip_b_id, clip_b)]);

    // 1. Standard crossfade (hold_previous = false) via `(clip_a, clip_b)` mix table (0.4s Linear)
    // and mix_attachment_threshold = 0.6:
    let mut mixer = TrackMixer2D::new();
    mixer
        .set_mix(
            clip_a_id,
            clip_b_id,
            AnimationFade {
                seconds: 0.4,
                curve: Ease::Linear,
            },
        )
        .unwrap();
    mixer
        .set_animation(0, clip_a_id, TrackPlayOptions2D::default())
        .unwrap();

    // Queue Clip B with automatic delay (1.0 - 0.4 = 0.6s) and mix_attachment_threshold = 0.6,
    // followed by an empty animation fade-out (0.2s) after 0.5s of Clip B!
    mixer
        .queue_animation(
            0,
            clip_b_id,
            None,
            TrackPlayOptions2D::default().with_mix_attachment_threshold(0.6),
        )
        .unwrap();
    mixer
        .queue_empty_animation(
            0,
            AnimationFade {
                seconds: 0.2,
                curve: Ease::Linear,
            },
            Some(0.5),
        )
        .unwrap();

    let mut pose = SkeletonPose2D::new(&skel);
    let mut deform = DeformState2D::new();
    let mut cstate = SkeletonConstraintState2D::new(&skel);

    // Advance 0.8s in one step: crosses trigger 0.6s with 0.2s remainder -> Clip B is at mix = 0.2 / 0.4 = 0.5!
    mixer.step_and_apply(
        &skel,
        &mut pose,
        &mut deform,
        &mut cstate,
        &TrackMixerApplyContext2D {
            delta_seconds: 0.8,
            ..TrackMixerApplyContext2D::default()
        },
        |id| clips.get(&id),
    );
    // At mix = 0.5:
    // - Keyed torso X blends 10 -> 30 at 0.5 = 20.0.
    // - Unkeyed leg X (hold_previous = false) fades back toward setup 0: 20 * (1 - 0.5) = 10.0.
    // - Outgoing slot 0 attachment ("boot_alt") is STILL active because mix (0.5) <= mix_attachment_threshold (0.6)!
    assert_close(pose.bone_local_pose(2).unwrap().trs.position.x, 20.0, 1e-4);
    assert_close(pose.bone_local_pose(1).unwrap().trs.position.x, 10.0, 1e-4);
    assert_eq!(pose.slot(0).unwrap().attachment.as_deref(), Some("boot_alt"));

    // Compare hold_previous = true at the same 50% crossfade point: unkeyed leg X stays held at 20.0!
    let mut hold_mixer = TrackMixer2D::new();
    hold_mixer
        .set_animation(0, clip_a_id, TrackPlayOptions2D::default())
        .unwrap();
    hold_mixer
        .set_animation(
            0,
            clip_b_id,
            TrackPlayOptions2D::default()
                .with_fade(AnimationFade {
                    seconds: 0.4,
                    curve: Ease::Linear,
                })
                .with_hold_previous(true),
        )
        .unwrap();
    let mut hold_pose = SkeletonPose2D::new(&skel);
    hold_mixer.step_and_apply(
        &skel,
        &mut hold_pose,
        &mut deform,
        &mut cstate,
        &TrackMixerApplyContext2D {
            delta_seconds: 0.2,
            ..TrackMixerApplyContext2D::default()
        },
        |id| clips.get(&id),
    );
    assert_close(hold_pose.bone_local_pose(1).unwrap().trs.position.x, 20.0, 1e-4);

    // Advance original `mixer` by 0.4s: Clip B reaches 0.2 + 0.3 = 0.5s trigger,
    // then steps 0.1s into the 0.2s empty fade (50% faded out).
    mixer.step_and_apply(
        &skel,
        &mut pose,
        &mut deform,
        &mut cstate,
        &TrackMixerApplyContext2D {
            delta_seconds: 0.4,
            ..TrackMixerApplyContext2D::default()
        },
        |id| clips.get(&id),
    );
    assert_close(pose.bone_local_pose(2).unwrap().trs.position.x, 15.0, 1e-4);

    // Finish remaining 0.15s of empty fade-out -> pose is cleanly back at setup (0.0) and empty track auto-prunes!
    mixer.step_and_apply(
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
    assert_close(pose.bone_local_pose(2).unwrap().trs.position.x, 0.0, 1e-4);
    assert_eq!(mixer.active_track_count(), 0);
}

#[test]
fn bone_mask_partial_body_layering_tag_event_thresholds_reverse_playback_and_snapshots() {
    let skel = rig_for_tracks();
    let run_id = asset_id(50);
    let attack_id = asset_id(51);

    // Full-body run clip on Track 0 with point tag "step" at 0.3s and range tag "stance" [0.2, 0.8].
    let run_clip = AnimationClip2D::from_stored(StoredAnimationClip2D {
        version: ANIMATION_CLIP_2D_FORMAT_VERSION,
        name: "run".to_owned(),
        skeleton: asset_id(1),
        duration: 1.0,
        timelines: vec![
            Timeline2D::BoneTranslateX {
                bone: 1,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [12.0])]).unwrap(),
            },
            Timeline2D::BoneTranslateX {
                bone: 2,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [4.0])]).unwrap(),
            },
        ],
        tags: vec![
            animation_tag_new("step".to_owned(), 0.3, 0.3, TagPayload::None),
            animation_tag_new("stance".to_owned(), 0.2, 0.8, TagPayload::None),
        ],
        sync_markers: Vec::new(),
    })
    .unwrap();

    // Full-body attack clip on Track 1 (authored with leg X = -99 and leg slot attachment = "boot_alt"
    // PLUS torso X = +24 and arm X = +8, and reverse-crossed point tag "swing" at 0.7s).
    let attack_clip = AnimationClip2D::from_stored(StoredAnimationClip2D {
        version: ANIMATION_CLIP_2D_FORMAT_VERSION,
        name: "attack".to_owned(),
        skeleton: asset_id(1),
        duration: 1.0,
        timelines: vec![
            Timeline2D::BoneTranslateX {
                bone: 1,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [-99.0])]).unwrap(),
            },
            Timeline2D::SlotAttachment {
                slot: 0,
                curve: SteppedCurve2D::from_keys(vec![SteppedKey2D::new(0.0, Some("boot_alt".to_owned()))]).unwrap(),
            },
            Timeline2D::BoneTranslateX {
                bone: 2,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [24.0])]).unwrap(),
            },
            Timeline2D::BoneTranslateX {
                bone: 3,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [0.0]), Keyframe2D::linear(1.0, [8.0])]).unwrap(),
            },
        ],
        tags: vec![animation_tag_new("swing".to_owned(), 0.7, 0.7, TagPayload::None)],
        sync_markers: Vec::new(),
    })
    .unwrap();

    let clips = HashMap::from([(run_id, run_clip), (attack_id, attack_clip)]);

    // Upper-body BoneMask: root=0, leg(1)=0.0, torso(2)=0.5, arm(3)=1.0, others=1.0.
    let upper_mask = bone_mask_from_weights(vec![0.0, 0.0, 0.5, 1.0, 1.0, 1.0, 1.0]);
    let owner = playback_owner_from_raw(42);

    let mut mixer = TrackMixer2D::new();
    mixer
        .set_animation(
            0,
            run_id,
            TrackPlayOptions2D::default()
                .with_loop_mode(LoopMode::Loop)
                .with_event_threshold(0.6),
        )
        .unwrap();
    mixer
        .set_animation(
            1,
            attack_id,
            TrackPlayOptions2D::default()
                .with_bone_mask(upper_mask)
                .with_reverse(true)
                .with_owner(owner),
        )
        .unwrap();

    let mut pose = SkeletonPose2D::new(&skel);
    let mut deform = DeformState2D::new();
    let mut cstate = SkeletonConstraintState2D::new(&skel);

    // Step 0.4s:
    // - Track 0 advances 0.0 -> 0.4s: crosses "step" (Enter+Exit) and enters "stance" (Enter).
    // - Track 1 (reverse = true) advances 1.0 -> 0.6s: crosses "swing" at 0.7s backwards (Enter+Exit)!
    let events_1 = mixer.step_and_apply(
        &skel,
        &mut pose,
        &mut deform,
        &mut cstate,
        &TrackMixerApplyContext2D {
            delta_seconds: 0.4,
            ..TrackMixerApplyContext2D::default()
        },
        |id| clips.get(&id),
    );

    // BoneMask verification:
    // - Leg bone 1 (mask 0.0) keeps Track 0's +12.0 (ignores Track 1's -99.0) and leg slot 0 keeps "boot"!
    // - Torso bone 2 (mask 0.5) blends Track 0 (+4.0) toward Track 1 (+24.0) at 0.5 -> +14.0!
    // - Arm bone 3 (mask 1.0) at reverse t = 0.6s has setup(10) + 8*0.6 = 14.8!
    assert_close(pose.bone_local_pose(1).unwrap().trs.position.x, 12.0, 1e-4);
    assert_eq!(pose.slot(0).unwrap().attachment.as_deref(), Some("boot"));
    assert_close(pose.bone_local_pose(2).unwrap().trs.position.x, 14.0, 1e-4);
    assert_close(pose.bone_local_pose(3).unwrap().trs.position.x, 14.8, 1e-4);

    assert!(
        events_1
            .iter()
            .any(|e| e.track == 0 && e.tag_name == "step" && e.event_type == TagEventType::Enter)
    );
    assert!(
        events_1
            .iter()
            .any(|e| e.track == 0 && e.tag_name == "stance" && e.event_type == TagEventType::Enter)
    );
    assert!(
        events_1
            .iter()
            .any(|e| e.track == 1 && e.tag_name == "swing" && e.event_type == TagEventType::Enter)
    );

    // Capture deterministic mixer + spring-physics snapshots right at t = 0.4s!
    let snapshot = mixer.capture_snapshot();
    let physics_snapshot = cstate.capture_physics_snapshot();

    // Advance original mixer by 0.7s (Track 0 wraps 0.4 -> 1.1s, Track 1 finishes reverse 0.6 -> -0.1s):
    let mut pose_orig = SkeletonPose2D::new(&skel);
    let events_orig = mixer.step_and_apply(
        &skel,
        &mut pose_orig,
        &mut deform,
        &mut cstate,
        &TrackMixerApplyContext2D {
            delta_seconds: 0.7,
            ..TrackMixerApplyContext2D::default()
        },
        |id| clips.get(&id),
    );
    assert!(mixer.track(1).unwrap().just_completed());

    // Restore mixer + spring-physics snapshots and step the exact same 0.7s -> poses and events match identically!
    let mut restored = TrackMixer2D::new();
    restored.restore_snapshot(snapshot).unwrap();
    assert!(cstate.restore_physics_snapshot(&physics_snapshot));
    let mut pose_restored = SkeletonPose2D::new(&skel);
    let events_restored = restored.step_and_apply(
        &skel,
        &mut pose_restored,
        &mut deform,
        &mut cstate,
        &TrackMixerApplyContext2D {
            delta_seconds: 0.7,
            ..TrackMixerApplyContext2D::default()
        },
        |id| clips.get(&id),
    );
    assert_eq!(pose_orig.local_poses(), pose_restored.local_poses());
    assert_eq!(events_orig, events_restored);

    // Crossfading Track 0 to an empty animation over 0.2s drops outgoing weight below event_threshold (0.6)
    // once mix >= 0.4 (t >= 0.08s), suppressing Track 0's "step" point tag at 0.3s and exiting "stance"!
    restored
        .set_empty_animation(
            0,
            AnimationFade {
                seconds: 0.2,
                curve: Ease::Linear,
            },
        )
        .unwrap();
    // At cursor 1.1s (wrapped 0.1s), stepping 0.15s moves cursor 1.1 -> 1.25 (enter "stance" suppressed because
    // mix = 0.15 / 0.2 = 0.75 -> outgoing weight 0.25 <= event_threshold 0.6) and stepping past 1.3s suppresses "step"!
    let suppressed = restored.step_and_apply(
        &skel,
        &mut pose_restored,
        &mut deform,
        &mut cstate,
        &TrackMixerApplyContext2D {
            delta_seconds: 0.25,
            ..TrackMixerApplyContext2D::default()
        },
        |id| clips.get(&id),
    );
    assert!(
        !suppressed.iter().any(|e| e.track == 0 && e.tag_name == "step"),
        "outgoing clip below event_threshold must not fire point tags: {suppressed:?}"
    );

    // clear_owned hard-clears Track 1 owned by `owner`.
    let _ = restored.clear_owned(owner, AnimationFade::default());
    assert!(restored.track(1).is_none());
}

#[test]
fn a_play_that_names_no_fade_takes_the_mix_table_and_a_named_cut_beats_it() {
    let skel = rig_for_tracks();
    let (from, to) = (asset_id(50), asset_id(51));
    let torso_at = |x: f32| {
        build_clip(
            "torso",
            1.0,
            vec![Timeline2D::BoneTranslateX {
                bone: 2,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [x])]).unwrap(),
            }],
        )
    };
    let clips = HashMap::from([(from, torso_at(10.0)), (to, torso_at(30.0))]);
    let torso_halfway = |fade: Option<AnimationFade>| {
        let mut mixer = TrackMixer2D::new();
        let mix = AnimationFade {
            seconds: 0.4,
            curve: Ease::Linear,
        };
        mixer.set_mix(from, to, mix).unwrap();
        mixer.set_animation(0, from, TrackPlayOptions2D::default()).unwrap();
        let options = TrackPlayOptions {
            fade,
            ..TrackPlayOptions::default()
        };
        mixer.set_animation(0, to, options.to_internal()).unwrap();
        let mut pose = SkeletonPose2D::new(&skel);
        mixer.step_and_apply(
            &skel,
            &mut pose,
            &mut DeformState2D::new(),
            &mut SkeletonConstraintState2D::new(&skel),
            &TrackMixerApplyContext2D {
                delta_seconds: 0.2,
                ..TrackMixerApplyContext2D::default()
            },
            |id| clips.get(&id),
        );
        pose.bone_local_pose(2).unwrap().trs.position.x
    };
    assert_close(torso_halfway(None), 20.0, 1e-4);
    assert_close(torso_halfway(Some(AnimationFade::default())), 30.0, 1e-4);
}
