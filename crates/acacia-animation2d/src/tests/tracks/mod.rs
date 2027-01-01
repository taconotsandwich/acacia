use acacia_animation_core::TagPayload;
use acacia_animation_core::engine::animation_tag_new;
use acacia_core::{AssetId, Color, NodePose2D, Vector2};
use glam::Vec2;
use uuid::Uuid;

use crate::skeleton::{
    Attachment2D, BoneData2D, BoneInheritMode, BonePose2D, IKConstraintData2D, MeshAttachment2D, PathAttachment2D,
    PathConstraintData2D, PathPositionMode, PathRotateMode, PathSpacingMode, PhysicsConstraintData2D,
    PointAttachment2D, RegionAttachment2D, SKELETON2D_FORMAT_VERSION, Skeleton2D, SlotBlendMode, SlotData2D,
    StoredSkeleton2D, StoredSkin2D, StoredSkinEntry2D, TransformConstraintData2D, VertexVertices2D, decode_skeleton_2d,
};
#[cfg(any(feature = "authoring", feature = "render"))]
use crate::tracks::encode_animation_clip_2d;
use crate::tracks::{
    ANIMATION_CLIP_2D_FORMAT_VERSION, AnimationClip2D, AnimationClip2DValidationError, Curve2D, CurveSegment2D,
    DeformKey2D, DeformTimeline2D, IKConstraintKey2D, IKConstraintTimeline2D, Keyframe2D, PhysicsChannel2D,
    PhysicsConstraintResetTimeline2D, ScalarCurveSegment2D, SequenceKeyValue2D, SequenceMode2D, SequenceTimeline2D,
    SteppedCurve2D, SteppedKey2D, StoredAnimationClip2D, Timeline2D, decode_animation_clip_2d, evaluate_sequence_frame,
};

mod mixer;
mod queue_scale;

pub(super) fn asset_id(n: u128) -> AssetId {
    AssetId::from_uuid(Uuid::from_u128(n))
}

pub(super) fn assert_close(actual: f32, expected: f32, tol: f32) {
    assert!(
        (actual - expected).abs() <= tol,
        "expected {expected}, got {actual} (diff {}, tol {tol})",
        (actual - expected).abs()
    );
}

pub(super) fn assert_vec2_close(actual: Vec2, expected: Vec2, tol: f32) {
    let diff = (actual - expected).abs();
    assert!(
        diff.x <= tol && diff.y <= tol,
        "expected {expected:?}, got {actual:?} (diff {diff:?}, tol {tol})"
    );
}

pub(super) fn rig_for_tracks() -> Skeleton2D {
    Skeleton2D::from_stored(StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "mixer_rig".to_owned(),
        bones: vec![
            BoneData2D {
                name: "root".to_owned(),
                parent: None,
                length: 0.0,
                setup: BonePose2D::IDENTITY,
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "leg".to_owned(),
                parent: Some(0),
                length: 20.0,
                setup: BonePose2D::new(
                    NodePose2D::new(Vector2::new(0.0, -10.0), 0.0, Vector2::ONE),
                    Vector2::ZERO,
                ),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "torso".to_owned(),
                parent: Some(0),
                length: 30.0,
                setup: BonePose2D::new(
                    NodePose2D::new(Vector2::new(0.0, 10.0), 0.0, Vector2::ONE),
                    Vector2::ZERO,
                ),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "arm".to_owned(),
                parent: Some(2),
                length: 15.0,
                setup: BonePose2D::new(
                    NodePose2D::new(Vector2::new(10.0, 0.0), 0.0, Vector2::ONE),
                    Vector2::ZERO,
                ),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "ik_goal".to_owned(),
                parent: Some(0),
                length: 0.0,
                setup: BonePose2D::new(
                    NodePose2D::new(Vector2::new(10.0, 25.0), 0.0, Vector2::ONE),
                    Vector2::ZERO,
                ),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "path_rider".to_owned(),
                parent: Some(0),
                length: 10.0,
                setup: BonePose2D::IDENTITY,
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "pendant".to_owned(),
                parent: Some(2),
                length: 8.0,
                setup: BonePose2D::IDENTITY,
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
        ],
        slots: vec![
            SlotData2D {
                name: "leg_slot".to_owned(),
                bone: 1,
                attachment: Some("boot".to_owned()),
                color: Color::WHITE,
                dark_color: None,
                blend_mode: SlotBlendMode::Normal,
            },
            SlotData2D {
                name: "torso_slot".to_owned(),
                bone: 2,
                attachment: Some("chest_mesh".to_owned()),
                color: Color::WHITE,
                dark_color: Some(Color::BLACK),
                blend_mode: SlotBlendMode::Normal,
            },
            SlotData2D {
                name: "arm_slot".to_owned(),
                bone: 3,
                attachment: Some("fx_strip".to_owned()),
                color: Color::WHITE,
                dark_color: None,
                blend_mode: SlotBlendMode::Additive,
            },
            SlotData2D {
                name: "rail_slot".to_owned(),
                bone: 0,
                attachment: Some("guide_path".to_owned()),
                color: Color::WHITE,
                dark_color: None,
                blend_mode: SlotBlendMode::Normal,
            },
        ],
        default_skin: StoredSkin2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "default".to_owned(),
            skeleton: asset_id(1),
            bones: vec![],
            ik_constraints: vec![],
            transform_constraints: vec![],
            path_constraints: vec![],
            physics_constraints: vec![],
            entries: vec![
                StoredSkinEntry2D {
                    slot: 0,
                    name: "boot".to_owned(),
                    attachment: Attachment2D::Point(PointAttachment2D {
                        position: Vector2::ZERO,
                        rotation: 0.0,
                    }),
                },
                StoredSkinEntry2D {
                    slot: 0,
                    name: "boot_alt".to_owned(),
                    attachment: Attachment2D::Point(PointAttachment2D {
                        position: Vector2::new(1.0, 0.0),
                        rotation: 0.0,
                    }),
                },
                StoredSkinEntry2D {
                    slot: 1,
                    name: "chest_mesh".to_owned(),
                    attachment: Attachment2D::Mesh(MeshAttachment2D {
                        sprite: asset_id(200),
                        uvs: vec![Vector2::ZERO, Vector2::UNIT_X, Vector2::ONE, Vector2::UNIT_Y],
                        vertices: VertexVertices2D::Local(vec![
                            Vector2::new(0.0, 0.0),
                            Vector2::new(10.0, 0.0),
                            Vector2::new(10.0, 10.0),
                            Vector2::new(0.0, 10.0),
                        ]),
                        indices: vec![0, 1, 2, 0, 2, 3],
                        hull_vertex_count: 4,
                        color: Color::WHITE,
                        parent_mesh: None,
                        deform_inherit: true,
                        sequence_frames: vec![],
                    }),
                },
                StoredSkinEntry2D {
                    slot: 2,
                    name: "fx_strip".to_owned(),
                    attachment: Attachment2D::Region(RegionAttachment2D {
                        sprite: asset_id(201),
                        offset: Vector2::ZERO,
                        rotation: 0.0,
                        scale: Vector2::ONE,
                        size: Vector2::new(8.0, 8.0),
                        color: Color::WHITE,
                        sequence_frames: vec![asset_id(210), asset_id(211), asset_id(212), asset_id(213)],
                    }),
                },
                StoredSkinEntry2D {
                    slot: 2,
                    name: "sword".to_owned(),
                    attachment: Attachment2D::Point(PointAttachment2D {
                        position: Vector2::new(12.0, 0.0),
                        rotation: 0.0,
                    }),
                },
                StoredSkinEntry2D {
                    slot: 3,
                    name: "guide_path".to_owned(),
                    attachment: Attachment2D::Path(PathAttachment2D {
                        vertices: VertexVertices2D::Local(vec![
                            Vector2::new(-10.0, 0.0),
                            Vector2::new(0.0, 0.0),
                            Vector2::new(33.3333, 0.0),
                            Vector2::new(66.6667, 0.0),
                            Vector2::new(100.0, 0.0),
                            Vector2::new(110.0, 0.0),
                        ]),
                        lengths: vec![100.0],
                        closed: false,
                        constant_speed: true,
                    }),
                },
            ],
        },
        ik_constraints: vec![IKConstraintData2D {
            name: "arm_aim".to_owned(),
            order: 1,
            skin_required: false,
            bones: vec![3],
            target: 4,
            bend_direction: 1,
            compress: false,
            stretch: true,
            uniform: false,
            softness: 0.0,
            mix: 0.0,
        }],
        transform_constraints: vec![TransformConstraintData2D {
            name: "leg_copy_root".to_owned(),
            order: 0,
            skin_required: false,
            bones: vec![1],
            target: 0,
            offset: BonePose2D::new(
                NodePose2D::new(Vector2::new(20.0, 0.0), 0.0, Vector2::ONE),
                Vector2::ZERO,
            ),
            local: true,
            relative: true,
            mix_rotate: 0.0,
            mix_x: 0.0,
            mix_y: 0.0,
            mix_scale_x: 0.0,
            mix_scale_y: 0.0,
            mix_shear_y: 0.0,
        }],
        path_constraints: vec![PathConstraintData2D {
            name: "ride_guide".to_owned(),
            order: 2,
            skin_required: false,
            bones: vec![5],
            target_slot: 3,
            position_mode: PathPositionMode::Percent,
            spacing_mode: PathSpacingMode::Length,
            rotate_mode: PathRotateMode::Tangent,
            offset_rotation: 0.0,
            position: 0.5,
            spacing: 0.0,
            mix_rotate: 1.0,
            mix_x: 1.0,
            mix_y: 1.0,
        }],
        physics_constraints: vec![PhysicsConstraintData2D {
            name: "pendant_spring".to_owned(),
            order: 3,
            skin_required: false,
            bone: 6,
            inertia: 1.0,
            strength: 10.0,
            damping: 0.2,
            mass_inverse: 1.0,
            wind: 50.0,
            gravity: 0.0,
            mix: 1.0,
            limit: 100.0,
            x: 1.0,
            y: 0.0,
            rotate: 0.0,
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
        }],
        named_skins: vec![],
        named_clips: vec![],
    })
    .expect("valid test rig")
}

#[test]
fn bezier_linear_and_stepped_curves_handle_vertical_tangents_s_curves_and_extrapolation_clamping() {
    // Vertical start tangent (cx1 == t0 == 0.0) and vertical end tangent (cx2 == t1 == 1.0)
    // must evaluate monotonically without zero-division, plus S-curve (cx1 = 1.8, cx2 = 1.2 on [1, 2]).
    let curve = Curve2D::<2>::new(vec![
        Keyframe2D::bezier(0.2, [10.0, -5.0], [[0.2, 10.0, 1.0, 20.0], [0.4, 0.0, 0.8, 5.0]]),
        Keyframe2D::bezier(1.0, [20.0, 5.0], [[1.8, 20.0, 1.2, 40.0], [1.0, 5.0, 2.0, 15.0]]),
        Keyframe2D::stepped(2.0, [40.0, 15.0]),
        Keyframe2D::linear(3.0, [60.0, 25.0]),
    ])
    .expect("valid 2-channel curve");

    assert_eq!(curve.len(), 4);
    assert!(!curve.is_empty());
    assert_eq!(curve.sample_if_active(0.1), None);
    assert_eq!(curve.sample(0.0), [10.0, -5.0]);
    assert_eq!(curve.sample(0.2), [10.0, -5.0]);

    let mid_0 = curve.sample(0.6);
    assert!(
        mid_0[0] > 10.0 && mid_0[0] < 20.0,
        "monotonic Bezier channel 0: {mid_0:?}"
    );
    assert!(
        mid_0[1] > -5.0 && mid_0[1] < 5.0,
        "monotonic Bezier channel 1: {mid_0:?}"
    );

    // At inflection midpoint t = 1.5 of symmetric S-curve [1.0..2.0, cx1=1.8, cx2=1.2], u = 0.5 -> value = 30.0.
    let mid_s = curve.sample(1.5);
    assert_close(mid_s[0], 30.0, 1e-3);

    // Stepped segment [2.0, 3.0) holds [40.0, 15.0] until t = 3.0.
    assert_eq!(curve.sample(2.0), [40.0, 15.0]);
    assert_eq!(curve.sample(2.99), [40.0, 15.0]);
    assert_eq!(curve.sample(3.0), [60.0, 25.0]);
    assert_eq!(curve.sample(10.0), [60.0, 25.0]);
}

#[test]
fn sequence_frame_evaluation_covers_all_seven_modes_and_empty_strips() {
    assert_eq!(evaluate_sequence_frame(SequenceMode2D::Loop, 0, 0.1, 0.0, 0.5, 0), None);
    assert_eq!(
        evaluate_sequence_frame(SequenceMode2D::PingPong, 0, 0.1, 0.0, 0.5, 1),
        Some(0)
    );
    assert_eq!(
        evaluate_sequence_frame(SequenceMode2D::PingPongReverse, 0, 0.1, 0.0, 0.5, 1),
        Some(0)
    );

    // 4 frames (indices 0, 1, 2, 3) at 0.25s per frame starting at key_time = 1.0:
    assert_eq!(
        evaluate_sequence_frame(SequenceMode2D::Hold, 2, 0.25, 1.0, 5.0, 4),
        Some(2)
    );
    assert_eq!(
        evaluate_sequence_frame(SequenceMode2D::Once, 1, 0.25, 1.0, 1.30, 4),
        Some(2)
    );
    assert_eq!(
        evaluate_sequence_frame(SequenceMode2D::Once, 1, 0.25, 1.0, 3.0, 4),
        Some(3)
    );
    assert_eq!(
        evaluate_sequence_frame(SequenceMode2D::OnceReverse, 0, 0.25, 1.0, 1.30, 4),
        Some(2)
    );
    assert_eq!(
        evaluate_sequence_frame(SequenceMode2D::OnceReverse, 0, 0.25, 1.0, 3.0, 4),
        Some(0)
    );
    assert_eq!(
        evaluate_sequence_frame(SequenceMode2D::Loop, 0, 0.25, 1.0, 2.30, 4),
        Some(1)
    );
    assert_eq!(
        evaluate_sequence_frame(SequenceMode2D::LoopReverse, 0, 0.25, 1.0, 2.30, 4),
        Some(2)
    );

    // PingPong over 4 frames visits [0, 1, 2, 3, 2, 1, 0, ...]: step 4 -> frame 2; PingPongReverse -> 3 - 2 = 1.
    assert_eq!(
        evaluate_sequence_frame(SequenceMode2D::PingPong, 0, 0.25, 1.0, 2.05, 4),
        Some(2)
    );
    assert_eq!(
        evaluate_sequence_frame(SequenceMode2D::PingPongReverse, 0, 0.25, 1.0, 2.05, 4),
        Some(1)
    );
}

#[test]
fn deform_timeline_interpolates_sparse_offsets_with_linear_stepped_and_normalized_bezier_curves() {
    let deform = DeformTimeline2D {
        slot: 1,
        skin: None,
        attachment: "chest_mesh".to_owned(),
        vertex_count: 4,
        keys: vec![
            DeformKey2D {
                time: 0.2,
                offset: 1,
                deltas: vec![Vec2::new(4.0, 0.0), Vec2::new(0.0, 8.0)],
                curve: ScalarCurveSegment2D::Linear,
            },
            DeformKey2D {
                time: 0.6,
                offset: 2,
                deltas: vec![Vec2::new(0.0, 16.0), Vec2::new(-6.0, 0.0)],
                curve: ScalarCurveSegment2D::bezier_1d(0.6, 0.0, 1.0, 1.0),
            },
            DeformKey2D {
                time: 1.0,
                offset: 0,
                deltas: vec![Vec2::new(2.0, 2.0)],
                curve: ScalarCurveSegment2D::Stepped,
            },
            DeformKey2D {
                time: 1.4,
                offset: 0,
                deltas: vec![Vec2::new(10.0, 10.0)],
                curve: ScalarCurveSegment2D::Linear,
            },
        ],
    };
    assert_close(deform.validate().expect("valid deform"), 1.4, 1e-6);

    let mut buf = Vec::new();
    assert!(!deform.sample_into(0.1, &mut buf), "inactive prior to first key");

    // Midpoint t = 0.4 between key 0 (offset 1: [4,0], [0,8]) and key 1 (offset 2: [0,16], [-6,0]):
    // v0 = (0,0), v1 = (2,0), v2 = (0,12), v3 = (-3,0).
    assert!(deform.sample_into(0.4, &mut buf));
    assert_vec2_close(buf[0], Vec2::ZERO, 1e-5);
    assert_vec2_close(buf[1], Vec2::new(2.0, 0.0), 1e-5);
    assert_vec2_close(buf[2], Vec2::new(0.0, 12.0), 1e-5);
    assert_vec2_close(buf[3], Vec2::new(-3.0, 0.0), 1e-5);

    // Normalized Bezier segment [0.6, 1.0] at midpoint t = 0.8 blends between key 1 and key 2.
    assert!(deform.sample_into(0.8, &mut buf));
    assert!(buf[0].x > 0.0 && buf[0].x < 2.0);
    assert!(buf[2].y > 0.0 && buf[2].y < 16.0);

    // Stepped segment [1.0, 1.4) holds key 2 ([2,2], 0, 0, 0).
    assert!(deform.sample_into(1.35, &mut buf));
    assert_vec2_close(buf[0], Vec2::new(2.0, 2.0), 1e-5);
    assert_vec2_close(buf[1], Vec2::ZERO, 1e-5);
}

#[test]
fn clip_validation_refuses_malformed_versions_unsorted_keys_out_of_range_handles_colors_and_tags() {
    let base = StoredAnimationClip2D {
        version: ANIMATION_CLIP_2D_FORMAT_VERSION,
        name: "idle".to_owned(),
        skeleton: asset_id(1),
        duration: 1.0,
        timelines: vec![Timeline2D::BoneRotate {
            bone: 0,
            curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [0.0]), Keyframe2D::linear(1.0, [1.0])]).unwrap(),
        }],
        tags: vec![animation_tag_new("hit".to_owned(), 0.5, 0.5, TagPayload::None)],
        sync_markers: Vec::new(),
    };
    assert!(AnimationClip2D::from_stored(base.clone()).is_ok());

    let mut bad_ver = base.clone();
    bad_ver.version = 1;
    assert_eq!(
        AnimationClip2D::from_stored(bad_ver).unwrap_err(),
        AnimationClip2DValidationError::UnsupportedVersion(1)
    );

    let mut empty_name = base.clone();
    empty_name.name.clear();
    assert_eq!(
        AnimationClip2D::from_stored(empty_name).unwrap_err(),
        AnimationClip2DValidationError::EmptyName
    );

    let mut neg_dur = base.clone();
    neg_dur.duration = -0.5;
    assert_eq!(
        AnimationClip2D::from_stored(neg_dur).unwrap_err(),
        AnimationClip2DValidationError::InvalidDuration(-0.5)
    );

    // Unsorted timestamps and out-of-range Bezier X handle rejected at curve validation.
    assert!(Curve2D::<1>::new(vec![Keyframe2D::linear(0.5, [0.0]), Keyframe2D::linear(0.5, [1.0])]).is_err());
    assert!(
        Curve2D::<1>::new(vec![
            Keyframe2D::bezier(0.2, [0.0], [[0.1, 0.0, 0.5, 1.0]]),
            Keyframe2D::linear(1.0, [1.0]),
        ])
        .is_err()
    );

    // Timeline exceeding clip duration rejected.
    let mut past_end = base.clone();
    past_end.duration = 0.5;
    assert!(matches!(
        AnimationClip2D::from_stored(past_end).unwrap_err(),
        AnimationClip2DValidationError::TimelineExceedsDuration { index: 0, .. }
    ));

    // Slot color > 1.0 rejected.
    let mut bad_color = base.clone();
    bad_color.timelines = vec![Timeline2D::SlotAlpha {
        slot: 0,
        curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [1.2])]).unwrap(),
    }];
    assert!(matches!(
        AnimationClip2D::from_stored(bad_color).unwrap_err(),
        AnimationClip2DValidationError::Timeline { index: 0, .. }
    ));

    // Invalid draw-order permutation (duplicate slot 0) rejected.
    let mut bad_order = base.clone();
    bad_order.timelines = vec![Timeline2D::DrawOrder {
        curve: SteppedCurve2D::from_keys(vec![SteppedKey2D::new(0.0, Some(vec![0, 0, 2]))]).unwrap(),
    }];
    assert!(matches!(
        AnimationClip2D::from_stored(bad_order).unwrap_err(),
        AnimationClip2DValidationError::Timeline { index: 0, .. }
    ));

    // Deform sparse range exceeding vertex_count rejected.
    let mut bad_deform = base.clone();
    bad_deform.timelines = vec![Timeline2D::Deform(DeformTimeline2D {
        slot: 1,
        skin: None,
        attachment: "chest_mesh".to_owned(),
        vertex_count: 4,
        keys: vec![DeformKey2D {
            time: 0.0,
            offset: 3,
            deltas: vec![Vec2::ONE, Vec2::ONE],
            curve: ScalarCurveSegment2D::Linear,
        }],
    })];
    assert!(matches!(
        AnimationClip2D::from_stored(bad_deform).unwrap_err(),
        AnimationClip2DValidationError::Timeline { index: 0, .. }
    ));

    // IK bend_direction = 0 rejected.
    let mut bad_ik = base.clone();
    bad_ik.timelines = vec![Timeline2D::IKConstraint(IKConstraintTimeline2D {
        constraint: 0,
        keys: vec![IKConstraintKey2D {
            time: 0.0,
            mix: 1.0,
            softness: 0.0,
            bend_direction: 0,
            compress: false,
            stretch: false,
            curve: CurveSegment2D::Linear,
        }],
    })];
    assert!(matches!(
        AnimationClip2D::from_stored(bad_ik).unwrap_err(),
        AnimationClip2DValidationError::Timeline { index: 0, .. }
    ));

    // Tag past clip duration rejected.
    let mut bad_tag = base;
    bad_tag.tags = vec![animation_tag_new("late".to_owned(), 0.2, 1.5, TagPayload::None)];
    assert!(matches!(
        AnimationClip2D::from_stored(bad_tag).unwrap_err(),
        AnimationClip2DValidationError::InvalidTag { index: 0, .. }
    ));
}

#[cfg(any(feature = "authoring", feature = "render"))]
#[test]
fn animation_clip_2d_round_trips_through_typed_payload_codec_and_loader_tracks_skeleton_dependency() {
    let skel_id = asset_id(77);
    let stored = StoredAnimationClip2D {
        version: ANIMATION_CLIP_2D_FORMAT_VERSION,
        name: "combo_slash".to_owned(),
        skeleton: skel_id,
        duration: 1.2,
        timelines: vec![
            Timeline2D::BoneRotate {
                bone: 2,
                curve: Curve2D::new(vec![
                    Keyframe2D::bezier(0.0, [0.0], [[0.3, 0.0, 0.7, 1.0]]),
                    Keyframe2D::linear(1.0, [1.0]),
                ])
                .unwrap(),
            },
            Timeline2D::SlotRgba2 {
                slot: 1,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [1.0, 0.8, 0.6, 1.0, 0.2, 0.1, 0.0])]).unwrap(),
            },
            Timeline2D::Sequence(SequenceTimeline2D {
                slot: 2,
                attachment: "fx_strip".to_owned(),
                default_delay: 0.1,
                curve: SteppedCurve2D::from_keys(vec![SteppedKey2D::new(
                    0.0,
                    SequenceKeyValue2D {
                        mode: SequenceMode2D::Loop,
                        index: 0,
                        delay: 0.1,
                    },
                )])
                .unwrap(),
            }),
            Timeline2D::PhysicsConstraint {
                constraint: None,
                channel: PhysicsChannel2D::Wind,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [25.0])]).unwrap(),
            },
            Timeline2D::PhysicsConstraintReset(PhysicsConstraintResetTimeline2D {
                constraint: Some(0),
                times: vec![0.5, 1.0],
            }),
        ],
        tags: vec![animation_tag_new("slash_window".to_owned(), 0.2, 0.8, TagPayload::None)],
        sync_markers: Vec::new(),
    };

    let bytes = encode_animation_clip_2d(&stored).expect("valid clip encodes");
    assert!(
        decode_skeleton_2d(&bytes).is_err(),
        "wrong asset type envelope must fail"
    );

    let decoded = decode_animation_clip_2d(&bytes).expect("clip decodes");
    assert_eq!(decoded.name(), "combo_slash");
    assert_eq!(decoded.skeleton_id(), skel_id);
    assert_close(decoded.duration(), 1.2, 1e-6);
    assert_eq!(decoded.timelines().len(), 5);
    assert_eq!(decoded.tags().len(), 1);

    #[cfg(feature = "render")]
    {
        use crate::tracks::AnimationClip2DLoader;
        use acacia_loader::loader::{AssetLoader, LoadContext};

        let mut ctx = LoadContext::new(asset_id(88));
        let loaded = AnimationClip2DLoader.load(&bytes, &mut ctx).expect("loader succeeds");
        assert_eq!(loaded.name(), "combo_slash");
        assert_eq!(ctx.dependencies, vec![skel_id]);

        let mut unlinked = stored;
        unlinked.skeleton = AssetId::NIL;
        let unlinked_bytes = encode_animation_clip_2d(&unlinked).unwrap();
        let mut ctx_nil = LoadContext::new(asset_id(89));
        let _ = AnimationClip2DLoader.load(&unlinked_bytes, &mut ctx_nil).unwrap();
        assert!(ctx_nil.dependencies.is_empty());
    }
}

#[test]
fn physics_mass_and_global_wind_timelines_scale_acceleration_and_respect_wind_global() {
    use std::collections::HashMap;

    use crate::skeleton::{SkeletonConstraintState2D, SkeletonPose2D};
    use crate::tracks::{DeformState2D, TrackMixer2D, TrackMixerApplyContext2D, TrackPlayOptions2D};

    let make_phys = |name: &str, bone: u16, wind_global: bool| PhysicsConstraintData2D {
        name: name.to_owned(),
        order: 0,
        skin_required: false,
        bone,
        inertia: 0.0,
        strength: 0.0,
        damping: 0.0,
        mass_inverse: 1.0,
        wind: 0.0,
        gravity: 0.0,
        mix: 1.0,
        limit: 1000.0,
        x: 1.0,
        y: 0.0,
        rotate: 0.0,
        scale_x: 0.0,
        shear_x: 0.0,
        tx_global: true,
        ty_global: false,
        rotate_global: false,
        scale_x_global: false,
        shear_x_global: false,
        wind_global,
        gravity_global: false,
        mix_global: false,
    };

    let skel = Skeleton2D::from_stored(StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "phys_mass_rig".to_owned(),
        bones: vec![
            BoneData2D {
                name: "root".to_owned(),
                parent: None,
                length: 0.0,
                setup: BonePose2D::IDENTITY,
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "cape".to_owned(),
                parent: Some(0),
                length: 10.0,
                setup: BonePose2D::IDENTITY,
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "bench".to_owned(),
                parent: Some(0),
                length: 10.0,
                setup: BonePose2D::IDENTITY,
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
        ],
        slots: vec![],
        default_skin: StoredSkin2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "default".to_owned(),
            skeleton: asset_id(50),
            bones: vec![],
            ik_constraints: vec![],
            transform_constraints: vec![],
            path_constraints: vec![],
            physics_constraints: vec![],
            entries: vec![],
        },
        ik_constraints: vec![],
        transform_constraints: vec![],
        path_constraints: vec![],
        physics_constraints: vec![make_phys("cape_phys", 1, true), make_phys("bench_phys", 2, false)],
        named_skins: vec![],
        named_clips: vec![],
    })
    .unwrap();

    let clip_id = asset_id(51);
    let clip = AnimationClip2D::from_stored(StoredAnimationClip2D {
        version: ANIMATION_CLIP_2D_FORMAT_VERSION,
        name: "gust".to_owned(),
        skeleton: asset_id(50),
        duration: 1.0,
        timelines: vec![
            Timeline2D::PhysicsConstraint {
                constraint: None,
                channel: PhysicsChannel2D::Wind,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [20.0])]).unwrap(),
            },
            Timeline2D::PhysicsConstraint {
                constraint: Some(0),
                channel: PhysicsChannel2D::Mass,
                curve: Curve2D::new(vec![Keyframe2D::linear(0.0, [0.25])]).unwrap(),
            },
        ],
        tags: vec![],
        sync_markers: Vec::new(),
    })
    .unwrap();
    let clips = HashMap::from([(clip_id, clip)]);

    let mut mixer = TrackMixer2D::new();
    mixer.set_animation(0, clip_id, TrackPlayOptions2D::default()).unwrap();
    let mut pose = SkeletonPose2D::new(&skel);
    let mut deform = DeformState2D::new();
    let mut cstate = SkeletonConstraintState2D::new(&skel);
    mixer.step_and_apply(
        &skel,
        &mut pose,
        &mut deform,
        &mut cstate,
        &TrackMixerApplyContext2D {
            delta_seconds: 0.1,
            ..TrackMixerApplyContext2D::default()
        },
        |id| clips.get(&id),
    );

    // `mass = 0.25` -> `mass_inverse = 4.0`; over dt = 0.1 with wind = 20, strength = 0, damping = 0:
    // accel = 20 * 4 = 80 -> vel = 8 -> offset = 0.5 * 8 * 0.1 = 0.4 (vs 0.1 if mass_inverse stayed 1.0!).
    assert_close(cstate.physics_states[0].translation_offset().x, 0.4, 1e-4);
    // `bench_phys` has `wind_global = false`, so the global (`constraint: None`) wind timeline must not move it!
    assert_close(cstate.physics_states[1].translation_offset().x, 0.0, 1e-6);
}
