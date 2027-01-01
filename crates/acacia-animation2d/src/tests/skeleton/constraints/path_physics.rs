use std::f32::consts::FRAC_PI_2;

use acacia_core::{Color, NodePose2D, Vector2};
use glam::Vec2;

use super::assert_vec2_close;
use crate::skeleton::tests::{asset_id, sample_stored_skeleton};
use crate::skeleton::{
    Attachment2D, BoneData2D, BoneInheritMode, BonePose2D, PathAttachment2D, PathConstraintData2D, PathPositionMode,
    PathRotateMode, PathSpacingMode, PhysicsConstraintData2D, PhysicsConstraintOverride2D, SKELETON2D_FORMAT_VERSION,
    Skeleton2D, SkeletonConstraintContext2D, SkeletonConstraintState2D, SkeletonPose2D, SlotBlendMode, SlotData2D,
    StoredSkeleton2D, StoredSkin2D, StoredSkinEntry2D, VertexVertices2D, evaluate_pose_with_constraints,
};

#[test]
fn path_constraint_samples_deformed_acacia_spline2d_at_arc_length_and_tangent() {
    let skel = Skeleton2D::from_stored(StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "path_rig".to_owned(),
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
                name: "follower_a".to_owned(),
                parent: Some(0),
                length: 20.0,
                setup: BonePose2D::IDENTITY,
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "follower_b".to_owned(),
                parent: Some(0),
                length: 20.0,
                setup: BonePose2D::IDENTITY,
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
        ],
        slots: vec![SlotData2D {
            name: "rail".to_owned(),
            bone: 0,
            attachment: Some("track".to_owned()),
            color: Color::WHITE,
            dark_color: None,
            blend_mode: SlotBlendMode::Normal,
        }],
        default_skin: StoredSkin2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "default".to_owned(),
            skeleton: asset_id(20),
            bones: vec![],
            ik_constraints: vec![],
            transform_constraints: vec![],
            path_constraints: vec![],
            physics_constraints: vec![],
            entries: vec![StoredSkinEntry2D {
                slot: 0,
                name: "track".to_owned(),
                attachment: Attachment2D::Path(PathAttachment2D {
                    vertices: VertexVertices2D::Local(vec![
                        Vector2::new(-10.0, 10.0),
                        Vector2::new(0.0, 10.0),
                        Vector2::new(33.0, 10.0),
                        Vector2::new(67.0, 10.0),
                        Vector2::new(100.0, 10.0),
                        Vector2::new(110.0, 10.0),
                    ]),
                    lengths: vec![100.0],
                    closed: false,
                    constant_speed: true,
                }),
            }],
        },
        ik_constraints: vec![],
        transform_constraints: vec![],
        path_constraints: vec![PathConstraintData2D {
            name: "follow_rail".to_owned(),
            order: 0,
            skin_required: false,
            bones: vec![1, 2],
            target_slot: 0,
            position_mode: PathPositionMode::Percent,
            spacing_mode: PathSpacingMode::Fixed,
            rotate_mode: PathRotateMode::Tangent,
            offset_rotation: 0.0,
            position: 0.25,
            spacing: 30.0,
            mix_rotate: 1.0,
            mix_x: 1.0,
            mix_y: 1.0,
        }],
        physics_constraints: vec![],
        named_skins: vec![],
        named_clips: vec![],
    })
    .unwrap();

    let mut pose = SkeletonPose2D::new(&skel);
    let mut state = SkeletonConstraintState2D::new(&skel);
    evaluate_pose_with_constraints(&skel, &mut pose, &mut state, &SkeletonConstraintContext2D::default());

    let wa = pose.bone_world_affine(1).unwrap();
    let wb = pose.bone_world_affine(2).unwrap();
    assert_vec2_close(wa.translation, Vec2::new(25.0, 10.0), 1e-2);
    assert_vec2_close(wb.translation, Vec2::new(55.0, 10.0), 1e-2);
    assert_vec2_close(wa.matrix2.x_axis, Vec2::X, 1e-3);
}

#[test]
fn path_constraint_handles_ancestor_and_descendant_with_unlisted_intermediate_bone() {
    let skel = Skeleton2D::from_stored(StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "path_hier".to_owned(),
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
                name: "b1".to_owned(),
                parent: Some(0),
                length: 10.0,
                setup: BonePose2D::IDENTITY,
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "b2_unlisted".to_owned(),
                parent: Some(1),
                length: 10.0,
                setup: BonePose2D::new(
                    NodePose2D::new(Vector2::new(15.0, 5.0), 0.3, Vector2::ONE),
                    Vector2::ZERO,
                ),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "b3".to_owned(),
                parent: Some(2),
                length: 10.0,
                setup: BonePose2D::new(
                    NodePose2D::new(Vector2::new(10.0, 0.0), 0.0, Vector2::ONE),
                    Vector2::ZERO,
                ),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
        ],
        slots: vec![SlotData2D {
            name: "rail".to_owned(),
            bone: 0,
            attachment: Some("track".to_owned()),
            color: Color::WHITE,
            dark_color: None,
            blend_mode: SlotBlendMode::Normal,
        }],
        default_skin: StoredSkin2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "default".to_owned(),
            skeleton: asset_id(31),
            bones: vec![],
            ik_constraints: vec![],
            transform_constraints: vec![],
            path_constraints: vec![],
            physics_constraints: vec![],
            entries: vec![StoredSkinEntry2D {
                slot: 0,
                name: "track".to_owned(),
                attachment: Attachment2D::Path(PathAttachment2D {
                    vertices: VertexVertices2D::Local(vec![
                        Vector2::new(-10.0, 10.0),
                        Vector2::new(0.0, 10.0),
                        Vector2::new(33.0, 10.0),
                        Vector2::new(67.0, 10.0),
                        Vector2::new(100.0, 10.0),
                        Vector2::new(110.0, 10.0),
                    ]),
                    lengths: vec![100.0],
                    closed: false,
                    constant_speed: true,
                }),
            }],
        },
        ik_constraints: vec![],
        transform_constraints: vec![],
        path_constraints: vec![PathConstraintData2D {
            name: "follow_rail".to_owned(),
            order: 0,
            skin_required: false,
            bones: vec![1, 3],
            target_slot: 0,
            position_mode: PathPositionMode::Fixed,
            spacing_mode: PathSpacingMode::Fixed,
            rotate_mode: PathRotateMode::Tangent,
            offset_rotation: 0.0,
            position: 20.0,
            spacing: 40.0,
            mix_rotate: 1.0,
            mix_x: 1.0,
            mix_y: 1.0,
        }],
        physics_constraints: vec![],
        named_skins: vec![],
        named_clips: vec![],
    })
    .unwrap();

    let mut pose = SkeletonPose2D::new(&skel);
    let mut state = SkeletonConstraintState2D::new(&skel);
    evaluate_pose_with_constraints(&skel, &mut pose, &mut state, &SkeletonConstraintContext2D::default());

    assert_vec2_close(
        pose.bone_world_affine(1).unwrap().translation,
        Vec2::new(20.0, 10.0),
        1e-2,
    );
    assert_vec2_close(
        pose.bone_world_affine(3).unwrap().translation,
        Vec2::new(60.0, 10.0),
        1e-2,
    );
}

#[test]
fn path_constraint_covers_chain_chain_scale_length_percent_proportional_closed_and_parametric() {
    let build_path_skel = |path_att: PathAttachment2D, constraint: PathConstraintData2D| {
        Skeleton2D::from_stored(StoredSkeleton2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "path_modes".to_owned(),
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
                    name: "b1".to_owned(),
                    parent: Some(0),
                    length: 20.0,
                    setup: BonePose2D::IDENTITY,
                    inherit: BoneInheritMode::Normal,
                    skin_required: false,
                },
                BoneData2D {
                    name: "b2".to_owned(),
                    parent: Some(0),
                    length: 30.0,
                    setup: BonePose2D::IDENTITY,
                    inherit: BoneInheritMode::Normal,
                    skin_required: false,
                },
            ],
            slots: vec![SlotData2D {
                name: "rail".to_owned(),
                bone: 0,
                attachment: Some("track".to_owned()),
                color: Color::WHITE,
                dark_color: None,
                blend_mode: SlotBlendMode::Normal,
            }],
            default_skin: StoredSkin2D {
                version: SKELETON2D_FORMAT_VERSION,
                name: "default".to_owned(),
                skeleton: asset_id(40),
                bones: vec![],
                ik_constraints: vec![],
                transform_constraints: vec![],
                path_constraints: vec![],
                physics_constraints: vec![],
                entries: vec![StoredSkinEntry2D {
                    slot: 0,
                    name: "track".to_owned(),
                    attachment: Attachment2D::Path(path_att),
                }],
            },
            ik_constraints: vec![],
            transform_constraints: vec![],
            path_constraints: vec![constraint],
            physics_constraints: vec![],
            named_skins: vec![],
            named_clips: vec![],
        })
        .unwrap()
    };

    // 1. Right-angle L-path (0,0) -> (40,0) -> (40,40) (total length 80):
    // Chain + Length spacing (b1 length 20 + spacing 20 = 40): b1 at (0,0) aims along chord to (40,0) (0 rad),
    // ChainScale stretches b1 scale.x from length 20 to chord 40 -> scale.x == 2.0!
    let l_path = PathAttachment2D {
        vertices: VertexVertices2D::Local(vec![
            Vector2::ZERO,
            Vector2::ZERO,
            Vector2::new(13.3333, 0.0),
            Vector2::new(26.6667, 0.0),
            Vector2::new(40.0, 0.0),
            Vector2::new(40.0, 13.3333),
            Vector2::new(40.0, 26.6667),
            Vector2::new(40.0, 40.0),
            Vector2::new(40.0, 40.0),
        ]),
        lengths: vec![40.0, 40.0],
        closed: false,
        constant_speed: true,
    };

    let skel_chain_scale = build_path_skel(
        l_path.clone(),
        PathConstraintData2D {
            name: "chain_scale_len".to_owned(),
            order: 0,
            skin_required: false,
            bones: vec![1, 2],
            target_slot: 0,
            position_mode: PathPositionMode::Fixed,
            spacing_mode: PathSpacingMode::Length,
            rotate_mode: PathRotateMode::ChainScale,
            offset_rotation: 0.0,
            position: 0.0,
            spacing: 20.0,
            mix_rotate: 1.0,
            mix_x: 1.0,
            mix_y: 1.0,
        },
    );
    let mut pose = SkeletonPose2D::new(&skel_chain_scale);
    let mut state = SkeletonConstraintState2D::new(&skel_chain_scale);
    evaluate_pose_with_constraints(
        &skel_chain_scale,
        &mut pose,
        &mut state,
        &SkeletonConstraintContext2D::default(),
    );
    assert_vec2_close(pose.bone_world_affine(1).unwrap().translation, Vec2::ZERO, 1e-2);
    assert_vec2_close(
        pose.bone_world_affine(2).unwrap().translation,
        Vec2::new(40.0, 0.0),
        1e-2,
    );
    assert!((pose.bone_local_pose(1).unwrap().trs.scale.x - 2.0).abs() < 1e-2);
    assert!((pose.bone_world_affine(2).unwrap().matrix2.x_axis.to_angle() - FRAC_PI_2).abs() < 1e-2);

    // 2. Chain (without scale) + Percent spacing (spacing = 0.5 -> 40 units along 80-unit L-path):
    // b1 starts at 0.25 (20, 0) and aims at 0.75 (40, 20) -> chord (20, 20) at +45 deg, keeping scale.x == 1.0.
    let skel_chain_pct = build_path_skel(
        l_path.clone(),
        PathConstraintData2D {
            name: "chain_pct".to_owned(),
            order: 0,
            skin_required: false,
            bones: vec![1, 2],
            target_slot: 0,
            position_mode: PathPositionMode::Percent,
            spacing_mode: PathSpacingMode::Percent,
            rotate_mode: PathRotateMode::Chain,
            offset_rotation: 0.0,
            position: 0.25,
            spacing: 0.5,
            mix_rotate: 1.0,
            mix_x: 1.0,
            mix_y: 1.0,
        },
    );
    let mut pose_pct = SkeletonPose2D::new(&skel_chain_pct);
    let mut state_pct = SkeletonConstraintState2D::new(&skel_chain_pct);
    evaluate_pose_with_constraints(
        &skel_chain_pct,
        &mut pose_pct,
        &mut state_pct,
        &SkeletonConstraintContext2D::default(),
    );
    assert_vec2_close(
        pose_pct.bone_world_affine(1).unwrap().translation,
        Vec2::new(20.0, 0.0),
        1e-2,
    );
    assert_vec2_close(
        pose_pct.bone_world_affine(2).unwrap().translation,
        Vec2::new(40.0, 20.0),
        1e-2,
    );
    assert!((pose_pct.bone_local_pose(1).unwrap().trs.scale.x - 1.0).abs() < 1e-4);
    assert!(
        (pose_pct.bone_world_affine(1).unwrap().matrix2.x_axis.to_angle() - core::f32::consts::FRAC_PI_4).abs() < 1e-2
    );

    // 3. Proportional spacing: bone lengths 20 and 30 (sum 50) over total length 100 -> scale 2.0,
    // so b1 at 0 advances by 20 * 2.0 = 40, placing b2 at 40 along a 100-unit straight path!
    let straight_100 = PathAttachment2D {
        vertices: VertexVertices2D::Local(vec![
            Vector2::ZERO,
            Vector2::ZERO,
            Vector2::new(1.0, 0.0),
            Vector2::new(10.0, 0.0),
            Vector2::new(100.0, 0.0),
            Vector2::new(100.0, 0.0),
        ]),
        lengths: vec![100.0],
        closed: false,
        constant_speed: true,
    };
    let skel_prop = build_path_skel(
        straight_100.clone(),
        PathConstraintData2D {
            name: "prop".to_owned(),
            order: 0,
            skin_required: false,
            bones: vec![1, 2],
            target_slot: 0,
            position_mode: PathPositionMode::Fixed,
            spacing_mode: PathSpacingMode::Proportional,
            rotate_mode: PathRotateMode::Tangent,
            offset_rotation: 0.0,
            position: 0.0,
            spacing: 1.0,
            mix_rotate: 1.0,
            mix_x: 1.0,
            mix_y: 1.0,
        },
    );
    let mut pose_prop = SkeletonPose2D::new(&skel_prop);
    let mut state_prop = SkeletonConstraintState2D::new(&skel_prop);
    evaluate_pose_with_constraints(
        &skel_prop,
        &mut pose_prop,
        &mut state_prop,
        &SkeletonConstraintContext2D::default(),
    );
    assert_vec2_close(
        pose_prop.bone_world_affine(2).unwrap().translation,
        Vec2::new(40.0, 0.0),
        1e-2,
    );

    // 4. constant_speed = false (parametric): asymmetric handles [0, 1, 10, 100] evaluated at u = 0.5
    // give cubic value 0.125*0 + 0.375*1 + 0.375*10 + 0.125*100 = 16.625 (distinct from constant-speed 50.0!).
    let mut asym_parametric = straight_100;
    asym_parametric.constant_speed = false;
    let skel_param = build_path_skel(
        asym_parametric,
        PathConstraintData2D {
            name: "param".to_owned(),
            order: 0,
            skin_required: false,
            bones: vec![1],
            target_slot: 0,
            position_mode: PathPositionMode::Percent,
            spacing_mode: PathSpacingMode::Fixed,
            rotate_mode: PathRotateMode::Tangent,
            offset_rotation: 0.0,
            position: 0.5,
            spacing: 0.0,
            mix_rotate: 1.0,
            mix_x: 1.0,
            mix_y: 1.0,
        },
    );
    let mut pose_param = SkeletonPose2D::new(&skel_param);
    let mut state_param = SkeletonConstraintState2D::new(&skel_param);
    evaluate_pose_with_constraints(
        &skel_param,
        &mut pose_param,
        &mut state_param,
        &SkeletonConstraintContext2D::default(),
    );
    assert_vec2_close(
        pose_param.bone_world_affine(1).unwrap().translation,
        Vec2::new(16.625, 0.0),
        1e-2,
    );

    // 5. Closed path wraps position 1.25 around the perimeter to match 0.25!
    let closed_square = PathAttachment2D {
        vertices: VertexVertices2D::Local(vec![
            Vector2::ZERO,
            Vector2::ZERO,
            Vector2::ZERO,
            Vector2::new(20.0, 0.0),
            Vector2::new(20.0, 0.0),
            Vector2::new(20.0, 0.0),
            Vector2::new(20.0, 20.0),
            Vector2::new(20.0, 20.0),
            Vector2::new(20.0, 20.0),
            Vector2::new(0.0, 20.0),
            Vector2::new(0.0, 20.0),
            Vector2::new(0.0, 20.0),
        ]),
        lengths: vec![20.0, 20.0, 20.0, 20.0],
        closed: true,
        constant_speed: true,
    };
    let skel_closed = build_path_skel(
        closed_square,
        PathConstraintData2D {
            name: "closed_wrap".to_owned(),
            order: 0,
            skin_required: false,
            bones: vec![1],
            target_slot: 0,
            position_mode: PathPositionMode::Percent,
            spacing_mode: PathSpacingMode::Fixed,
            rotate_mode: PathRotateMode::Tangent,
            offset_rotation: 0.0,
            position: 1.25,
            spacing: 0.0,
            mix_rotate: 1.0,
            mix_x: 1.0,
            mix_y: 1.0,
        },
    );
    let mut pose_closed = SkeletonPose2D::new(&skel_closed);
    let mut state_closed = SkeletonConstraintState2D::new(&skel_closed);
    evaluate_pose_with_constraints(
        &skel_closed,
        &mut pose_closed,
        &mut state_closed,
        &SkeletonConstraintContext2D::default(),
    );
    assert_vec2_close(
        pose_closed.bone_world_affine(1).unwrap().translation,
        Vec2::new(20.0, 0.0),
        1e-2,
    );
}

#[test]
fn physics_constraint_integrates_only_on_caller_step_and_responds_to_motion_and_gravity() {
    let skel = Skeleton2D::from_stored(sample_stored_skeleton()).unwrap();
    let mut pose = SkeletonPose2D::new(&skel);
    let mut state = SkeletonConstraintState2D::new(&skel);

    evaluate_pose_with_constraints(&skel, &mut pose, &mut state, &SkeletonConstraintContext2D::default());
    assert_eq!(state.physics_states[0].translation_offset(), Vec2::ZERO);

    pose.set_bone_local_pose(
        1,
        BonePose2D::new(
            NodePose2D::new(Vector2::new(20.0, 12.0), 0.1, Vector2::ONE),
            Vector2::ZERO,
        ),
    );
    evaluate_pose_with_constraints(
        &skel,
        &mut pose,
        &mut state,
        &SkeletonConstraintContext2D {
            delta_seconds: 1.0 / 30.0,
            ..SkeletonConstraintContext2D::default()
        },
    );
    let off = state.physics_states[0].translation_offset();
    assert!(
        off.x < -1e-3,
        "positive bone motion must induce opposite inertial X lag, got {off:?}"
    );
    assert!(
        off.y < -1e-4,
        "negative gravity must pull Y offset downward, got {off:?}"
    );

    state.reset_physics();
    assert_eq!(state.physics_states[0].translation_offset(), Vec2::ZERO);
}

#[test]
fn physics_loses_no_movement_across_step_subdivisions() {
    let skel = Skeleton2D::from_stored(sample_stored_skeleton()).unwrap();

    let run_subdivided = |steps: usize| -> Vec2 {
        let mut pose = SkeletonPose2D::new(&skel);
        let mut state = SkeletonConstraintState2D::new(&skel);
        evaluate_pose_with_constraints(&skel, &mut pose, &mut state, &SkeletonConstraintContext2D::default());
        let dt = 0.1 / steps as f32;
        for i in 1..=steps {
            let x = 20.0 * (i as f32 / steps as f32);
            pose.set_bone_local_pose(
                1,
                BonePose2D::new(NodePose2D::new(Vector2::new(x, 12.0), 0.1, Vector2::ONE), Vector2::ZERO),
            );
            evaluate_pose_with_constraints(
                &skel,
                &mut pose,
                &mut state,
                &SkeletonConstraintContext2D {
                    delta_seconds: dt,
                    ..SkeletonConstraintContext2D::default()
                },
            );
        }
        state.physics_states[0].translation_offset()
    };

    let coarse = run_subdivided(6);
    let fine = run_subdivided(24);
    let ultra = run_subdivided(144);
    assert!(
        coarse.x < -0.1 && (coarse.x - fine.x).abs() <= coarse.x.abs() * 0.05,
        "6 vs 24 subdivisions diverged: 6={coarse:?}, 24={fine:?}"
    );
    assert!(
        (fine.x - ultra.x).abs() <= fine.x.abs() * 0.02,
        "24 vs 144 subdivisions diverged: 24={fine:?}, 144={ultra:?}"
    );
}

#[test]
fn physics_channel_recovers_after_non_finite_overflow() {
    let mut stored = sample_stored_skeleton();
    // Unbounded limit = 0.0 so infinite velocity/offset cannot hide behind +/-limit clamping.
    stored.physics_constraints[0].limit = 0.0;
    let skel = Skeleton2D::from_stored(stored).unwrap();

    let mut pose = SkeletonPose2D::new(&skel);
    let mut state = SkeletonConstraintState2D::new(&skel);
    evaluate_pose_with_constraints(&skel, &mut pose, &mut state, &SkeletonConstraintContext2D::default());

    for (wind, strength) in [(-10_000.0, 0.0), (-f32::MAX, f32::MAX)] {
        state.physics_overrides[0] = Some(PhysicsConstraintOverride2D {
            inertia: 1.0,
            strength,
            damping: 0.0,
            mass_inverse: 1.0,
            wind,
            gravity: 0.0,
            mix: 1.0,
        });
        evaluate_pose_with_constraints(
            &skel,
            &mut pose,
            &mut state,
            &SkeletonConstraintContext2D {
                delta_seconds: 0.1,
                ..SkeletonConstraintContext2D::default()
            },
        );
        assert!(state.physics_states[0].translation_offset().is_finite());
    }

    state.physics_overrides[0] = Some(PhysicsConstraintOverride2D {
        inertia: 0.5,
        strength: 50.0,
        damping: 0.5,
        mass_inverse: 1.0,
        wind: 20.0,
        gravity: -10.0,
        mix: 1.0,
    });
    evaluate_pose_with_constraints(
        &skel,
        &mut pose,
        &mut state,
        &SkeletonConstraintContext2D {
            delta_seconds: 0.05,
            ..SkeletonConstraintContext2D::default()
        },
    );
    let off = state.physics_states[0].translation_offset();
    assert!(
        off.is_finite() && off.x > 0.0 && off.y < 0.0,
        "expected finite recovery, got {off:?}"
    );
}

#[test]
fn physics_constraint_covers_rotate_scale_x_shear_x_limit_global_flags_and_mix() {
    let make_phys_skel = |phys: PhysicsConstraintData2D| {
        Skeleton2D::from_stored(StoredSkeleton2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "phys_channels".to_owned(),
            bones: vec![
                BoneData2D {
                    name: "root".to_owned(),
                    parent: None,
                    length: 0.0,
                    setup: BonePose2D::new(
                        NodePose2D::new(Vector2::ZERO, FRAC_PI_2, Vector2::new(2.0, 2.0)),
                        Vector2::ZERO,
                    ),
                    inherit: BoneInheritMode::Normal,
                    skin_required: false,
                },
                BoneData2D {
                    name: "dangle".to_owned(),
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
            physics_constraints: vec![phys],
            named_skins: vec![],
            named_clips: vec![],
        })
        .unwrap()
    };

    // 1. Rotate, scale_x, shear_x channels + limit clamping (limit = 0.05) + global flags.
    let skel = make_phys_skel(PhysicsConstraintData2D {
        name: "all_channels".to_owned(),
        order: 0,
        skin_required: false,
        bone: 1,
        inertia: 1.0,
        strength: 0.0,
        damping: 0.0,
        mass_inverse: 1.0,
        wind: 100.0,
        gravity: 0.0,
        mix: 1.0,
        limit: 0.05,
        x: 1.0,
        y: 1.0,
        rotate: 1.0,
        scale_x: 1.0,
        shear_x: 1.0,
        tx_global: true,
        ty_global: true,
        rotate_global: true,
        scale_x_global: true,
        shear_x_global: true,
        wind_global: true,
        gravity_global: true,
        mix_global: false,
    });

    let mut pose = SkeletonPose2D::new(&skel);
    let mut state = SkeletonConstraintState2D::new(&skel);
    evaluate_pose_with_constraints(&skel, &mut pose, &mut state, &SkeletonConstraintContext2D::default());

    // Move root along +Y (which is bone 1's axial +X direction because root is rotated +90 deg!) and rotate root.
    pose.set_bone_local_pose(
        0,
        BonePose2D::new(
            NodePose2D::new(Vector2::new(0.0, 30.0), FRAC_PI_2 + 0.5, Vector2::new(2.0, 2.0)),
            Vector2::ZERO,
        ),
    );
    evaluate_pose_with_constraints(
        &skel,
        &mut pose,
        &mut state,
        &SkeletonConstraintContext2D {
            delta_seconds: 0.1,
            ..SkeletonConstraintContext2D::default()
        },
    );

    let ps = &state.physics_states[0];
    // Wind +100 over dt=0.1 exceeds limit=0.05 -> tx clamped exactly to +0.05!
    assert!((ps.translation_offset().x - 0.05).abs() < 1e-5);
    assert!(ps.rotation_offset().abs() > 1e-4 && ps.rotation_offset().abs() <= 0.05 + 1e-5);
    assert!(ps.scale_x_offset().abs() > 1e-4 && ps.scale_x_offset().abs() <= 0.05 + 1e-5);
    assert!(ps.shear_x_offset().abs() > 1e-4 && ps.shear_x_offset().abs() <= 0.05 + 1e-5);

    // tx_global = true shifts world X by +0.05 even though root is rotated +90 deg and scaled by 2.0!
    let w1_full = pose.bone_world_affine(1).unwrap();
    assert!((w1_full.translation.x - 0.05).abs() < 1e-4);

    // scale_x_global = true divides stretch by parent X-scale (2.0): local scale.x == 1.0 + offset / 2.0.
    let l1_full = pose.bone_local_pose(1).unwrap();
    assert!((l1_full.trs.scale.x - (1.0 + ps.scale_x_offset() * 0.5)).abs() < 1e-4);
    assert!((l1_full.shear.x - ps.shear_x_offset()).abs() < 1e-4);

    // 2. Partial override mix = 0.5 applies half the offset; mix_global = true ignores override mix and uses data.mix!
    pose.reset_bones_to_setup(&skel);
    state.physics_overrides[0] = Some(PhysicsConstraintOverride2D {
        mix: 0.5,
        ..PhysicsConstraintOverride2D::from_data(&skel.physics_constraints()[0])
    });
    evaluate_pose_with_constraints(&skel, &mut pose, &mut state, &SkeletonConstraintContext2D::default());
    assert!((pose.bone_world_affine(1).unwrap().translation.x - 0.025).abs() < 1e-4);

    let mut global_mix_phys = skel.physics_constraints()[0].clone();
    global_mix_phys.mix_global = true;
    global_mix_phys.mix = 0.8;
    let skel_gm = make_phys_skel(global_mix_phys);
    let mut pose_gm = SkeletonPose2D::new(&skel_gm);
    let mut state_gm = SkeletonConstraintState2D::new(&skel_gm);
    state_gm.physics_states[0] = state.physics_states[0].clone();
    state_gm.physics_overrides[0] = Some(PhysicsConstraintOverride2D {
        mix: 0.2,
        ..PhysicsConstraintOverride2D::from_data(&skel_gm.physics_constraints()[0])
    });
    evaluate_pose_with_constraints(
        &skel_gm,
        &mut pose_gm,
        &mut state_gm,
        &SkeletonConstraintContext2D::default(),
    );
    // mix_global = true uses authored data.mix (0.8 * 0.05 = 0.04) instead of override mix (0.2).
    assert!((pose_gm.bone_world_affine(1).unwrap().translation.x - 0.04).abs() < 1e-4);
}

#[test]
fn path_constraint_40_bone_chain_evaluates_each_bone_a_fixed_number_of_times() {
    let mut bones = Vec::with_capacity(41);
    bones.push(BoneData2D {
        name: "root".to_owned(),
        parent: None,
        length: 0.0,
        setup: BonePose2D::IDENTITY,
        inherit: BoneInheritMode::Normal,
        skin_required: false,
    });
    for i in 1..=40u16 {
        bones.push(BoneData2D {
            name: format!("b{i}"),
            parent: Some(i - 1),
            length: 2.5,
            setup: BonePose2D::new(
                NodePose2D::new(Vector2::new(2.5, 0.0), 0.0, Vector2::ONE),
                Vector2::ZERO,
            ),
            inherit: BoneInheritMode::Normal,
            skin_required: false,
        });
    }

    let skel = Skeleton2D::from_stored(StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "tail_40".to_owned(),
        bones,
        slots: vec![SlotData2D {
            name: "path_slot".to_owned(),
            bone: 0,
            color: Color::WHITE,
            dark_color: None,
            attachment: Some("guide".to_owned()),
            blend_mode: SlotBlendMode::Normal,
        }],
        default_skin: StoredSkin2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "default".to_owned(),
            skeleton: asset_id(60),
            bones: vec![],
            ik_constraints: vec![],
            transform_constraints: vec![],
            path_constraints: vec![],
            physics_constraints: vec![],
            entries: vec![StoredSkinEntry2D {
                slot: 0,
                name: "guide".to_owned(),
                attachment: Attachment2D::Path(PathAttachment2D {
                    closed: false,
                    constant_speed: true,
                    lengths: vec![100.0],
                    vertices: VertexVertices2D::Local(vec![
                        Vector2::new(-10.0, 0.0),
                        Vector2::new(0.0, 0.0),
                        Vector2::new(33.0, 0.0),
                        Vector2::new(66.0, 0.0),
                        Vector2::new(100.0, 0.0),
                        Vector2::new(110.0, 0.0),
                    ]),
                }),
            }],
        },
        ik_constraints: vec![],
        transform_constraints: vec![],
        path_constraints: vec![PathConstraintData2D {
            name: "tail_follow".to_owned(),
            order: 0,
            skin_required: false,
            bones: (1..=40u16).collect(),
            target_slot: 0,
            position_mode: PathPositionMode::Fixed,
            spacing_mode: PathSpacingMode::Length,
            rotate_mode: PathRotateMode::Tangent,
            offset_rotation: 0.0,
            position: 0.0,
            spacing: 0.0,
            mix_rotate: 1.0,
            mix_x: 1.0,
            mix_y: 1.0,
        }],
        physics_constraints: vec![],
        named_skins: vec![],
        named_clips: vec![],
    })
    .unwrap();

    let mut pose = SkeletonPose2D::new(&skel);
    let mut state = SkeletonConstraintState2D::new(&skel);
    pose.reset_bone_eval_counts();
    evaluate_pose_with_constraints(&skel, &mut pose, &mut state, &SkeletonConstraintContext2D::default());

    let counts = pose.bone_eval_counts();
    assert_eq!(counts[0], 1);
    assert_eq!(counts[1], 2);
    for (b, &count) in counts.iter().enumerate().take(41).skip(2) {
        assert_eq!(count, 4, "bone {b} should evaluate 4 times, got {count}");
    }
    let last_w = pose.bone_world_affine(40).unwrap();
    assert_vec2_close(last_w.translation, Vec2::new(97.5, 0.0), 1e-2);
}
