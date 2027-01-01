use acacia_core::{Color, NodePose2D, SkinInfluence, SkinInfluences, Vector2};
use glam::Vec2;

use crate::skeleton::{
    Attachment2D, BoneData2D, BoneInheritMode, BonePose2D, IKConstraintData2D, PathAttachment2D, PathConstraintData2D,
    PathPositionMode, PathRotateMode, PathSpacingMode, SKELETON2D_FORMAT_VERSION, Skeleton2D,
    SkeletonConstraintContext2D, SkeletonConstraintState2D, SkeletonPose2D, Skin2D, SlotBlendMode, SlotData2D,
    StoredSkeleton2D, StoredSkin2D, StoredSkinEntry2D, VertexVertices2D, evaluate_pose_with_constraints,
};

use super::asset_id;

#[test]
fn named_skin_weighted_path_evaluates_unscheduled_and_constraint_driven_control_bones() {
    // `default_skin` has NO path attachment, so `Skeleton2D`'s static `update_plan`
    // schedules neither `ctrl_a` (child of IK-solved `ik_arm`) nor `ctrl_b` before `UpdateOp2D::Path(0)`.
    let skel = Skeleton2D::from_stored(StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "named_skin_weighted_path".to_owned(),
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
                name: "rider".to_owned(),
                parent: Some(0),
                length: 10.0,
                setup: BonePose2D::IDENTITY,
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "ik_arm".to_owned(),
                parent: Some(0),
                length: 20.0,
                setup: BonePose2D::IDENTITY,
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "ctrl_a".to_owned(),
                parent: Some(2),
                length: 0.0,
                setup: BonePose2D::new(
                    NodePose2D::new(Vector2::new(20.0, 0.0), 0.0, Vector2::ONE),
                    Vector2::ZERO,
                ),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "ctrl_b".to_owned(),
                parent: Some(0),
                length: 0.0,
                setup: BonePose2D::new(
                    NodePose2D::new(Vector2::new(30.0, 0.0), 0.0, Vector2::ONE),
                    Vector2::ZERO,
                ),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
            BoneData2D {
                name: "ik_target".to_owned(),
                parent: Some(0),
                length: 0.0,
                setup: BonePose2D::new(
                    NodePose2D::new(Vector2::new(0.0, 40.0), 0.0, Vector2::ONE),
                    Vector2::ZERO,
                ),
                inherit: BoneInheritMode::Normal,
                skin_required: false,
            },
        ],
        slots: vec![SlotData2D {
            name: "path_slot".to_owned(),
            bone: 0,
            attachment: Some("ribbon".to_owned()),
            color: Color::WHITE,
            dark_color: None,
            blend_mode: SlotBlendMode::Normal,
        }],
        default_skin: StoredSkin2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "default".to_owned(),
            skeleton: asset_id(1),
            bones: vec![],
            ik_constraints: vec![],
            transform_constraints: vec![],
            path_constraints: vec![],
            physics_constraints: vec![],
            entries: vec![],
        },
        ik_constraints: vec![IKConstraintData2D {
            name: "aim_arm".to_owned(),
            order: 0,
            skin_required: false,
            bones: vec![2],
            target: 5,
            bend_direction: 1,
            compress: false,
            stretch: false,
            uniform: false,
            softness: 0.0,
            mix: 1.0,
        }],
        transform_constraints: vec![],
        path_constraints: vec![PathConstraintData2D {
            name: "follow_ribbon".to_owned(),
            order: 1,
            skin_required: false,
            bones: vec![1],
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
        named_skins: vec![("ribbon_skin".to_owned(), asset_id(2))],
        named_clips: vec![],
    })
    .unwrap();

    let named_skin = Skin2D::from_stored(
        &StoredSkin2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "ribbon_skin".to_owned(),
            skeleton: asset_id(1),
            bones: vec![],
            ik_constraints: vec![],
            transform_constraints: vec![],
            path_constraints: vec![],
            physics_constraints: vec![],
            entries: vec![StoredSkinEntry2D {
                slot: 0,
                name: "ribbon".to_owned(),
                attachment: Attachment2D::Path(PathAttachment2D {
                    vertices: VertexVertices2D::Weighted {
                        influences: SkinInfluences::new(
                            vec![1; 6],
                            vec![
                                SkinInfluence { joint: 3, weight: 1.0 },
                                SkinInfluence { joint: 3, weight: 1.0 },
                                SkinInfluence { joint: 3, weight: 1.0 },
                                SkinInfluence { joint: 4, weight: 1.0 },
                                SkinInfluence { joint: 4, weight: 1.0 },
                                SkinInfluence { joint: 4, weight: 1.0 },
                            ],
                        )
                        .unwrap(),
                        bind_positions: vec![
                            Vector2::new(-5.0, 0.0),
                            Vector2::new(0.0, 0.0),
                            Vector2::new(10.0, 0.0),
                            Vector2::new(-10.0, 0.0),
                            Vector2::new(0.0, 0.0),
                            Vector2::new(5.0, 0.0),
                        ],
                    },
                    lengths: vec![30.0],
                    closed: false,
                    constant_speed: true,
                }),
            }],
        },
        None,
    )
    .unwrap();

    let mut pose = SkeletonPose2D::new(&skel);
    // Move `ctrl_b` (bone 4) to `(30, 20)`; IK (`order = 0`) rotates `ik_arm` (bone 2) +90 deg
    // toward `(0, 40)`, swinging `ctrl_a` (bone 3) from `(20, 0)` to `(0, 20)`.
    pose.set_bone_local_pose(
        4,
        BonePose2D::new(
            NodePose2D::new(Vector2::new(30.0, 20.0), 0.0, Vector2::ONE),
            Vector2::ZERO,
        ),
    );
    let mut state = SkeletonConstraintState2D::new(&skel);
    evaluate_pose_with_constraints(
        &skel,
        &mut pose,
        &mut state,
        &SkeletonConstraintContext2D {
            skin: Some(&named_skin),
            ..SkeletonConstraintContext2D::default()
        },
    );

    let rider_pos = pose.bone_world_affine(1).unwrap().translation;
    assert!(
        (rider_pos - Vec2::new(0.0, 20.0)).length() <= 1e-2,
        "expected rider on named-skin weighted path at (0, 20), got {rider_pos:?}"
    );
}
