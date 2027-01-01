use acacia_core::engine::ToGlam;
mod path_physics;

use acacia_core::{NodePose2D, Vector2};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

use acacia_core::acacia_math::delta_angle;
use glam::Vec2;

use super::asset_id;
use crate::skeleton::{
    BoneData2D, BoneInheritMode, BonePose2D, IKConstraintData2D, IKConstraintOverride2D, SKELETON2D_FORMAT_VERSION,
    Skeleton2D, SkeletonConstraintContext2D, SkeletonConstraintState2D, SkeletonPose2D, StoredSkeleton2D, StoredSkin2D,
    TransformConstraintData2D, evaluate_pose_with_constraints,
};

pub(super) fn assert_vec2_close(actual: Vec2, expected: Vec2, tol: f32) {
    let diff = (actual - expected).abs();
    assert!(
        diff.x <= tol && diff.y <= tol,
        "expected {expected:?}, got {actual:?} (diff {diff:?}, tol {tol})"
    );
}

fn minimal_chain_skeleton(ik: Vec<IKConstraintData2D>, transform: Vec<TransformConstraintData2D>) -> Skeleton2D {
    Skeleton2D::from_stored(StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "ik_rig".to_owned(),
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
                name: "upper".to_owned(),
                parent: Some(0),
                length: 10.0,
                setup: BonePose2D::IDENTITY,
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "lower".to_owned(),
                parent: Some(1),
                length: 10.0,
                setup: BonePose2D::new(
                    NodePose2D::new(Vector2::new(10.0, 0.0), 0.0, Vector2::ONE),
                    Vector2::ZERO,
                ),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "target".to_owned(),
                parent: Some(0),
                length: 0.0,
                setup: BonePose2D::new(
                    NodePose2D::new(Vector2::new(12.0, 6.0), 0.0, Vector2::ONE),
                    Vector2::ZERO,
                ),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
        ],
        slots: vec![],
        default_skin: StoredSkin2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "default".to_owned(),
            skeleton: asset_id(10),
            bones: vec![],
            ik_constraints: vec![],
            transform_constraints: vec![],
            path_constraints: vec![],
            physics_constraints: vec![],
            entries: vec![],
        },
        ik_constraints: ik,
        transform_constraints: transform,
        path_constraints: vec![],
        physics_constraints: vec![],
        named_skins: vec![],
        named_clips: vec![],
    })
    .unwrap()
}

#[test]
fn one_bone_and_two_bone_ik_reach_targets_respect_bend_direction_stretch_and_softness() {
    let skel_1 = minimal_chain_skeleton(
        vec![IKConstraintData2D {
            name: "aim".to_owned(),
            order: 0,
            skin_required: false,
            bones: vec![1],
            target: 3,
            bend_direction: 1,
            compress: false,
            stretch: true,
            uniform: false,
            softness: 0.0,
            mix: 1.0,
        }],
        vec![],
    );
    let mut pose_1 = SkeletonPose2D::new(&skel_1);
    pose_1.set_bone_local_pose(
        3,
        BonePose2D::new(
            NodePose2D::new(Vector2::new(0.0, 20.0), 0.0, Vector2::ONE),
            Vector2::ZERO,
        ),
    );
    let mut state_1 = SkeletonConstraintState2D::new(&skel_1);
    evaluate_pose_with_constraints(
        &skel_1,
        &mut pose_1,
        &mut state_1,
        &SkeletonConstraintContext2D::default(),
    );
    let tip_1 = pose_1
        .bone_world_affine(1)
        .unwrap()
        .transform_point2(Vec2::new(10.0, 0.0));
    assert_vec2_close(tip_1, Vec2::new(0.0, 20.0), 1e-3);

    let skel_2 = minimal_chain_skeleton(
        vec![IKConstraintData2D {
            name: "limb".to_owned(),
            order: 0,
            skin_required: false,
            bones: vec![1, 2],
            target: 3,
            bend_direction: 1,
            compress: false,
            stretch: false,
            uniform: false,
            softness: 0.0,
            mix: 1.0,
        }],
        vec![],
    );
    let mut pose_pos = SkeletonPose2D::new(&skel_2);
    let mut state_2 = SkeletonConstraintState2D::new(&skel_2);
    evaluate_pose_with_constraints(
        &skel_2,
        &mut pose_pos,
        &mut state_2,
        &SkeletonConstraintContext2D::default(),
    );
    let tip_pos = pose_pos
        .bone_world_affine(2)
        .unwrap()
        .transform_point2(Vec2::new(10.0, 0.0));
    assert_vec2_close(tip_pos, Vec2::new(12.0, 6.0), 1e-3);
    let elbow_pos = pose_pos.bone_world_affine(2).unwrap().translation;

    state_2.ik_overrides[0] = Some(IKConstraintOverride2D {
        mix: 1.0,
        softness: 0.0,
        bend_direction: -1,
        compress: false,
        stretch: false,
    });
    let mut pose_neg = SkeletonPose2D::new(&skel_2);
    evaluate_pose_with_constraints(
        &skel_2,
        &mut pose_neg,
        &mut state_2,
        &SkeletonConstraintContext2D::default(),
    );
    let tip_neg = pose_neg
        .bone_world_affine(2)
        .unwrap()
        .transform_point2(Vec2::new(10.0, 0.0));
    assert_vec2_close(tip_neg, Vec2::new(12.0, 6.0), 1e-3);
    let elbow_neg = pose_neg.bone_world_affine(2).unwrap().translation;
    assert!(
        (elbow_pos - elbow_neg).length() > 5.0,
        "opposite bend directions must mirror elbow"
    );

    state_2.ik_overrides[0] = Some(IKConstraintOverride2D {
        mix: 1.0,
        softness: 4.0,
        bend_direction: 1,
        compress: false,
        stretch: false,
    });
    let mut pose_soft = SkeletonPose2D::new(&skel_2);
    pose_soft.set_bone_local_pose(
        3,
        BonePose2D::new(
            NodePose2D::new(Vector2::new(19.0, 0.0), 0.0, Vector2::ONE),
            Vector2::ZERO,
        ),
    );
    evaluate_pose_with_constraints(
        &skel_2,
        &mut pose_soft,
        &mut state_2,
        &SkeletonConstraintContext2D::default(),
    );
    let tip_soft = pose_soft
        .bone_world_affine(2)
        .unwrap()
        .transform_point2(Vec2::new(10.0, 0.0));
    assert!(
        tip_soft.x > 16.0 && tip_soft.x < 19.0,
        "softness must damp near full extension: {tip_soft:?}"
    );
}

#[test]
fn ik_constraint_covers_compress_uniform_partial_mix_and_flipped_parent() {
    // 1. 1-bone IK with compress=true, uniform=true, target at distance 5 (rest length 10) -> scale (0.5, 0.5).
    let skel_compress = minimal_chain_skeleton(
        vec![IKConstraintData2D {
            name: "compress_uniform".to_owned(),
            order: 0,
            skin_required: false,
            bones: vec![1],
            target: 3,
            bend_direction: 1,
            compress: true,
            stretch: true,
            uniform: true,
            softness: 0.0,
            mix: 1.0,
        }],
        vec![],
    );
    let mut pose_c = SkeletonPose2D::new(&skel_compress);
    pose_c.set_bone_local_pose(
        3,
        BonePose2D::new(
            NodePose2D::new(Vector2::new(0.0, 5.0), 0.0, Vector2::ONE),
            Vector2::ZERO,
        ),
    );
    let mut state_c = SkeletonConstraintState2D::new(&skel_compress);
    evaluate_pose_with_constraints(
        &skel_compress,
        &mut pose_c,
        &mut state_c,
        &SkeletonConstraintContext2D::default(),
    );
    let b1_local = pose_c.bone_local_pose(1).unwrap();
    assert_vec2_close(b1_local.trs.scale.to_glam(), Vec2::splat(0.5), 1e-4);
    assert!((b1_local.trs.rotation - FRAC_PI_2).abs() < 1e-4);

    // 2. Partial mix = 0.5 aims halfway (+45 deg instead of +90 deg) and scales halfway (0.75).
    state_c.ik_overrides[0] = Some(IKConstraintOverride2D {
        mix: 0.5,
        softness: 0.0,
        bend_direction: 1,
        compress: true,
        stretch: true,
    });
    let mut pose_half = SkeletonPose2D::new(&skel_compress);
    pose_half.set_bone_local_pose(
        3,
        BonePose2D::new(
            NodePose2D::new(Vector2::new(0.0, 5.0), 0.0, Vector2::ONE),
            Vector2::ZERO,
        ),
    );
    evaluate_pose_with_constraints(
        &skel_compress,
        &mut pose_half,
        &mut state_c,
        &SkeletonConstraintContext2D::default(),
    );
    let b1_half = pose_half.bone_local_pose(1).unwrap();
    assert!((b1_half.trs.rotation - FRAC_PI_4).abs() < 1e-4);
    assert_vec2_close(b1_half.trs.scale.to_glam(), Vec2::splat(0.75), 1e-4);

    // 3. 2-bone IK under flipped skeleton (flip_x = true) and reflected root scale (-1, 1):
    // target local (12, 6) flips to world (-12, 6), and lower bone tip lands at (-12, 6).
    let skel_2 = minimal_chain_skeleton(
        vec![IKConstraintData2D {
            name: "flipped_limb".to_owned(),
            order: 0,
            skin_required: false,
            bones: vec![1, 2],
            target: 3,
            bend_direction: 1,
            compress: false,
            stretch: false,
            uniform: false,
            softness: 0.0,
            mix: 1.0,
        }],
        vec![],
    );
    let mut pose_flip = SkeletonPose2D::new(&skel_2);
    pose_flip.set_flip(true, false);
    let mut state_2 = SkeletonConstraintState2D::new(&skel_2);
    evaluate_pose_with_constraints(
        &skel_2,
        &mut pose_flip,
        &mut state_2,
        &SkeletonConstraintContext2D::default(),
    );
    let tip_flip = pose_flip
        .bone_world_affine(2)
        .unwrap()
        .transform_point2(Vec2::new(10.0, 0.0));
    assert_vec2_close(tip_flip, Vec2::new(-12.0, 6.0), 1e-3);
}

#[test]
fn transform_constraint_blends_world_and_local_poses() {
    let skel = minimal_chain_skeleton(
        vec![],
        vec![TransformConstraintData2D {
            name: "copy_target".to_owned(),
            order: 0,
            skin_required: false,
            bones: vec![1],
            target: 3,
            offset: BonePose2D::new(
                NodePose2D::new(Vector2::new(2.0, -1.0), 0.0, Vector2::ZERO),
                Vector2::ZERO,
            ),
            local: false,
            relative: false,
            mix_rotate: 1.0,
            mix_x: 1.0,
            mix_y: 1.0,
            mix_scale_x: 0.0,
            mix_scale_y: 0.0,
            mix_shear_y: 0.0,
        }],
    );
    let mut pose = SkeletonPose2D::new(&skel);
    pose.set_bone_local_pose(
        3,
        BonePose2D::new(
            NodePose2D::new(Vector2::new(20.0, 10.0), FRAC_PI_2, Vector2::ONE),
            Vector2::ZERO,
        ),
    );
    let mut state = SkeletonConstraintState2D::new(&skel);
    evaluate_pose_with_constraints(&skel, &mut pose, &mut state, &SkeletonConstraintContext2D::default());

    let w1 = pose.bone_world_affine(1).unwrap();
    assert_vec2_close(w1.translation, Vec2::new(21.0, 12.0), 1e-3);
    assert_vec2_close(w1.matrix2.x_axis, Vec2::new(0.0, 1.0), 1e-3);
}

#[test]
fn transform_constraint_covers_local_relative_scale_and_shear() {
    // 1. Local absolute (local: true, relative: false) with mix 0.5 across pos, rot, scale, shear.y.
    let skel_local_abs = minimal_chain_skeleton(
        vec![],
        vec![TransformConstraintData2D {
            name: "local_abs".to_owned(),
            order: 0,
            skin_required: false,
            bones: vec![1],
            target: 3,
            offset: BonePose2D::new(
                NodePose2D::new(Vector2::new(4.0, -2.0), 0.2, Vector2::new(1.0, 2.0)),
                Vector2::new(0.0, 0.4),
            ),
            local: true,
            relative: false,
            mix_rotate: 0.5,
            mix_x: 0.5,
            mix_y: 0.5,
            mix_scale_x: 0.5,
            mix_scale_y: 0.5,
            mix_shear_y: 0.5,
        }],
    );
    let mut pose = SkeletonPose2D::new(&skel_local_abs);
    pose.set_bone_local_pose(
        3,
        BonePose2D::new(
            NodePose2D::new(Vector2::new(10.0, 6.0), 0.6, Vector2::new(2.0, 1.0)),
            Vector2::new(0.0, 0.2),
        ),
    );
    let mut state = SkeletonConstraintState2D::new(&skel_local_abs);
    evaluate_pose_with_constraints(
        &skel_local_abs,
        &mut pose,
        &mut state,
        &SkeletonConstraintContext2D::default(),
    );
    let l1 = pose.bone_local_pose(1).unwrap();
    // Bone 1 started at pos (0,0), rot 0, scale (1,1), shear (0,0);
    // target+offset is pos (14,4), rot 0.8, scale (3,3), shear.y 0.6.
    // At mix 0.5 -> pos (7,2), rot 0.4, scale (2,2), shear.y 0.3.
    assert_vec2_close(l1.trs.position.to_glam(), Vec2::new(7.0, 2.0), 1e-4);
    assert!((l1.trs.rotation - 0.4).abs() < 1e-4);
    assert_vec2_close(l1.trs.scale.to_glam(), Vec2::new(2.0, 2.0), 1e-4);
    assert!((l1.shear.y - 0.3).abs() < 1e-4);

    // 2. Local relative (local: true, relative: true) adds pos/rot/shear and multiplies scale delta.
    let skel_local_rel = minimal_chain_skeleton(
        vec![],
        vec![TransformConstraintData2D {
            name: "local_rel".to_owned(),
            order: 0,
            skin_required: false,
            bones: vec![2],
            target: 3,
            offset: BonePose2D::new(
                NodePose2D::new(Vector2::new(1.0, 2.0), 0.1, Vector2::ZERO),
                Vector2::new(0.0, 0.15),
            ),
            local: true,
            relative: true,
            mix_rotate: 1.0,
            mix_x: 1.0,
            mix_y: 1.0,
            mix_scale_x: 1.0,
            mix_scale_y: 1.0,
            mix_shear_y: 1.0,
        }],
    );
    let mut pose_rel = SkeletonPose2D::new(&skel_local_rel);
    pose_rel.set_bone_local_pose(
        2,
        BonePose2D::new(
            NodePose2D::new(Vector2::new(10.0, 5.0), 0.2, Vector2::new(2.0, 3.0)),
            Vector2::new(0.0, 0.05),
        ),
    );
    pose_rel.set_bone_local_pose(
        3,
        BonePose2D::new(
            NodePose2D::new(Vector2::new(3.0, -1.0), 0.4, Vector2::new(1.5, 2.0)),
            Vector2::new(0.0, 0.1),
        ),
    );
    let mut state_rel = SkeletonConstraintState2D::new(&skel_local_rel);
    evaluate_pose_with_constraints(
        &skel_local_rel,
        &mut pose_rel,
        &mut state_rel,
        &SkeletonConstraintContext2D::default(),
    );
    let l2 = pose_rel.bone_local_pose(2).unwrap();
    assert_vec2_close(l2.trs.position.to_glam(), Vec2::new(14.0, 6.0), 1e-4);
    assert!((l2.trs.rotation - 0.7).abs() < 1e-4);
    assert_vec2_close(l2.trs.scale.to_glam(), Vec2::new(3.0, 6.0), 1e-4);
    assert!((l2.shear.y - 0.3).abs() < 1e-4);

    // 3. World relative (local: false, relative: true) adds world pos/rot/shear and multiplies world scale.
    let skel_world_rel = minimal_chain_skeleton(
        vec![],
        vec![TransformConstraintData2D {
            name: "world_rel".to_owned(),
            order: 0,
            skin_required: false,
            bones: vec![1],
            target: 3,
            offset: BonePose2D::new(NodePose2D::new(Vector2::ZERO, 0.0, Vector2::ZERO), Vector2::ZERO),
            local: false,
            relative: true,
            mix_rotate: 1.0,
            mix_x: 1.0,
            mix_y: 1.0,
            mix_scale_x: 1.0,
            mix_scale_y: 1.0,
            mix_shear_y: 1.0,
        }],
    );
    let mut pose_wrel = SkeletonPose2D::new(&skel_world_rel);
    pose_wrel.set_bone_local_pose(
        1,
        BonePose2D::new(
            NodePose2D::new(Vector2::new(5.0, 2.0), 0.1, Vector2::new(2.0, 1.5)),
            Vector2::new(0.0, 0.05),
        ),
    );
    pose_wrel.set_bone_local_pose(
        3,
        BonePose2D::new(
            NodePose2D::new(Vector2::new(10.0, -3.0), 0.25, Vector2::new(1.5, 2.0)),
            Vector2::new(0.0, 0.15),
        ),
    );
    let mut state_wrel = SkeletonConstraintState2D::new(&skel_world_rel);
    evaluate_pose_with_constraints(
        &skel_world_rel,
        &mut pose_wrel,
        &mut state_wrel,
        &SkeletonConstraintContext2D::default(),
    );
    let w1 = pose_wrel.bone_world_affine(1).unwrap();
    assert_vec2_close(w1.translation, Vec2::new(15.0, -1.0), 1e-3);
    assert!((w1.matrix2.x_axis.to_angle() - 0.35).abs() < 1e-3);
    assert!((w1.matrix2.x_axis.length() - 3.0).abs() < 1e-3);
    assert!((w1.matrix2.y_axis.length() - 3.0).abs() < 1e-3);
}

#[test]
fn world_transform_constraint_handles_ancestor_and_descendant_chains() {
    let make_hierarchy_skel = |constrained_bones: Vec<u16>| {
        Skeleton2D::from_stored(StoredSkeleton2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "hier".to_owned(),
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
                    setup: BonePose2D::new(
                        NodePose2D::new(Vector2::new(5.0, 0.0), 0.0, Vector2::ONE),
                        Vector2::ZERO,
                    ),
                    inherit: BoneInheritMode::Normal,
                    skin_required: false,
                },
                BoneData2D {
                    name: "b2".to_owned(),
                    parent: Some(1),
                    length: 10.0,
                    setup: BonePose2D::new(
                        NodePose2D::new(Vector2::new(10.0, 0.0), 0.3, Vector2::ONE),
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
                        NodePose2D::new(Vector2::new(10.0, 0.0), -0.2, Vector2::ONE),
                        Vector2::ZERO,
                    ),
                    inherit: BoneInheritMode::Normal,
                    skin_required: false,
                },
                BoneData2D {
                    name: "target".to_owned(),
                    parent: Some(0),
                    length: 0.0,
                    setup: BonePose2D::new(
                        NodePose2D::new(Vector2::new(30.0, 40.0), 0.4, Vector2::new(2.0, 3.0)),
                        Vector2::new(0.0, 0.2),
                    ),
                    inherit: BoneInheritMode::Normal,
                    skin_required: false,
                },
            ],
            slots: vec![],
            default_skin: StoredSkin2D {
                version: SKELETON2D_FORMAT_VERSION,
                name: "default".to_owned(),
                skeleton: asset_id(30),
                bones: vec![],
                ik_constraints: vec![],
                transform_constraints: vec![],
                path_constraints: vec![],
                physics_constraints: vec![],
                entries: vec![],
            },
            ik_constraints: vec![],
            transform_constraints: vec![TransformConstraintData2D {
                name: "match_target".to_owned(),
                order: 0,
                skin_required: false,
                bones: constrained_bones,
                target: 4,
                offset: BonePose2D::new(NodePose2D::new(Vector2::ZERO, 0.0, Vector2::ZERO), Vector2::ZERO),
                local: false,
                relative: false,
                mix_rotate: 1.0,
                mix_x: 1.0,
                mix_y: 1.0,
                mix_scale_x: 1.0,
                mix_scale_y: 1.0,
                mix_shear_y: 1.0,
            }],
            path_constraints: vec![],
            physics_constraints: vec![],
            named_skins: vec![],
            named_clips: vec![],
        })
        .unwrap()
    };

    for chain in [vec![1, 2], vec![1, 3]] {
        let skel = make_hierarchy_skel(chain.clone());
        let mut pose = SkeletonPose2D::new(&skel);
        let mut state = SkeletonConstraintState2D::new(&skel);
        evaluate_pose_with_constraints(&skel, &mut pose, &mut state, &SkeletonConstraintContext2D::default());
        let target_w = pose.bone_world_affine(4).unwrap();
        for &b in &chain {
            let bw = pose.bone_world_affine(b).unwrap();
            assert_vec2_close(bw.translation, target_w.translation, 1e-3);
            assert!(
                delta_angle(bw.matrix2.x_axis.to_angle(), 0.4).abs() < 1e-3,
                "chain {chain:?} bone {b} expected world rot 0.4, got {}",
                bw.matrix2.x_axis.to_angle()
            );
            assert!(
                (bw.matrix2.x_axis.length() - 2.0).abs() < 1e-3,
                "chain {chain:?} bone {b} expected world scale.x 2.0, got {}",
                bw.matrix2.x_axis.length()
            );
            assert!(
                (bw.matrix2.y_axis.length() - 3.0).abs() < 1e-3,
                "chain {chain:?} bone {b} expected world scale.y 3.0, got {}",
                bw.matrix2.y_axis.length()
            );
            let actual_shy = delta_angle(bw.matrix2.x_axis.to_angle() + FRAC_PI_2, bw.matrix2.y_axis.to_angle());
            assert!(
                (actual_shy - 0.2).abs() < 1e-3,
                "chain {chain:?} bone {b} expected world shear.y 0.2, got {actual_shy}"
            );
        }
    }
}

#[test]
fn world_transform_40_bone_chain_and_siblings_evaluate_linearly() {
    let mut bones = Vec::with_capacity(42);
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
            length: 4.0,
            setup: BonePose2D::new(
                NodePose2D::new(Vector2::new(4.0, 0.0), 0.05, Vector2::ONE),
                Vector2::ZERO,
            ),
            inherit: BoneInheritMode::Normal,
            skin_required: false,
        });
    }
    bones.push(BoneData2D {
        name: "target".to_owned(),
        parent: Some(0),
        length: 0.0,
        setup: BonePose2D::new(
            NodePose2D::new(Vector2::new(20.0, 35.0), 0.4, Vector2::new(2.0, 1.5)),
            Vector2::new(0.0, 0.15),
        ),
        inherit: BoneInheritMode::Normal,
        skin_required: false,
    });

    let skel = Skeleton2D::from_stored(StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "rope_40".to_owned(),
        bones,
        slots: vec![],
        default_skin: StoredSkin2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "default".to_owned(),
            skeleton: asset_id(31),
            bones: vec![],
            ik_constraints: vec![],
            transform_constraints: vec![],
            path_constraints: vec![],
            physics_constraints: vec![],
            entries: vec![],
        },
        ik_constraints: vec![],
        transform_constraints: vec![TransformConstraintData2D {
            name: "match_all_40".to_owned(),
            order: 0,
            skin_required: false,
            bones: (1..=40u16).collect(),
            target: 41,
            offset: BonePose2D::new(NodePose2D::new(Vector2::ZERO, 0.0, Vector2::ZERO), Vector2::ZERO),
            local: false,
            relative: false,
            mix_rotate: 1.0,
            mix_x: 1.0,
            mix_y: 1.0,
            mix_scale_x: 1.0,
            mix_scale_y: 1.0,
            mix_shear_y: 1.0,
        }],
        path_constraints: vec![],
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

    let target_w = pose.bone_world_affine(41).unwrap();
    for b in 1..=40u16 {
        let bw = pose.bone_world_affine(b).unwrap();
        assert_vec2_close(bw.translation, target_w.translation, 1e-2);
        assert!(delta_angle(bw.matrix2.x_axis.to_angle(), 0.4).abs() < 1e-2);
        assert!((bw.matrix2.x_axis.length() - 2.0).abs() < 1e-2);
        assert!((bw.matrix2.y_axis.length() - 1.5).abs() < 1e-2);
    }

    // Also verify independent siblings [5, 2] reach the target cleanly.
    let sib_skel = Skeleton2D::from_stored(StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "siblings".to_owned(),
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
                name: "left_a".to_owned(),
                parent: Some(0),
                length: 10.0,
                setup: BonePose2D::new(
                    NodePose2D::new(Vector2::new(5.0, 0.0), 0.2, Vector2::ONE),
                    Vector2::ZERO,
                ),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "left_b".to_owned(),
                parent: Some(1),
                length: 10.0,
                setup: BonePose2D::new(
                    NodePose2D::new(Vector2::new(10.0, 0.0), 0.1, Vector2::ONE),
                    Vector2::ZERO,
                ),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "target".to_owned(),
                parent: Some(0),
                length: 0.0,
                setup: BonePose2D::new(
                    NodePose2D::new(Vector2::new(12.0, 18.0), -0.3, Vector2::splat(2.0)),
                    Vector2::ZERO,
                ),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "right_a".to_owned(),
                parent: Some(0),
                length: 10.0,
                setup: BonePose2D::new(
                    NodePose2D::new(Vector2::new(-5.0, 0.0), -0.2, Vector2::ONE),
                    Vector2::ZERO,
                ),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "right_b".to_owned(),
                parent: Some(4),
                length: 10.0,
                setup: BonePose2D::new(
                    NodePose2D::new(Vector2::new(10.0, 0.0), 0.3, Vector2::ONE),
                    Vector2::ZERO,
                ),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
        ],
        slots: vec![],
        default_skin: StoredSkin2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "default".to_owned(),
            skeleton: asset_id(32),
            bones: vec![],
            ik_constraints: vec![],
            transform_constraints: vec![],
            path_constraints: vec![],
            physics_constraints: vec![],
            entries: vec![],
        },
        ik_constraints: vec![],
        transform_constraints: vec![TransformConstraintData2D {
            name: "sib_match".to_owned(),
            order: 0,
            skin_required: false,
            bones: vec![5, 2],
            target: 3,
            offset: BonePose2D::new(NodePose2D::new(Vector2::ZERO, 0.0, Vector2::ZERO), Vector2::ZERO),
            local: false,
            relative: false,
            mix_rotate: 1.0,
            mix_x: 1.0,
            mix_y: 1.0,
            mix_scale_x: 1.0,
            mix_scale_y: 1.0,
            mix_shear_y: 0.0,
        }],
        path_constraints: vec![],
        physics_constraints: vec![],
        named_skins: vec![],
        named_clips: vec![],
    })
    .unwrap();
    let mut sib_pose = SkeletonPose2D::new(&sib_skel);
    let mut sib_state = SkeletonConstraintState2D::new(&sib_skel);
    evaluate_pose_with_constraints(
        &sib_skel,
        &mut sib_pose,
        &mut sib_state,
        &SkeletonConstraintContext2D::default(),
    );
    for b in [5u16, 2u16] {
        let bw = sib_pose.bone_world_affine(b).unwrap();
        assert_vec2_close(bw.translation, Vec2::new(12.0, 18.0), 1e-3);
        assert!(delta_angle(bw.matrix2.x_axis.to_angle(), -0.3).abs() < 1e-3);
        assert!((bw.matrix2.x_axis.length() - 2.0).abs() < 1e-3);
    }
}
