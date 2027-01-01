use acacia_core::engine::ToGlam;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

use acacia_core::{Color, NodePose2D, Vector2};
#[cfg(feature = "render")]
use acacia_ecs::{Transform2D, WorldTransform2D};
use glam::{Affine2, Vec2};

use super::{asset_id, sample_stored_skeleton};
use crate::skeleton::{
    Attachment2D, BoneInheritMode, BonePose2D, PointAttachment2D, ResolvedAttachment2D, RuntimeSkinData2D, Skeleton2D,
    SkeletonPose2D, Skin2D, StoredSkin2D, StoredSkinEntry2D, UpdateOp2D, compute_bone_world_affine,
    effective_slot_color,
};

fn assert_vec2_close(actual: Vec2, expected: Vec2) {
    let diff = (actual - expected).abs();
    assert!(
        diff.x < 1e-4 && diff.y < 1e-4,
        "expected {expected:?}, got {actual:?} (diff {diff:?})"
    );
}

fn assert_affine_close(actual: Affine2, expected: Affine2) {
    assert_vec2_close(actual.matrix2.x_axis, expected.matrix2.x_axis);
    assert_vec2_close(actual.matrix2.y_axis, expected.matrix2.y_axis);
    assert_vec2_close(actual.translation, expected.translation);
}

#[test]
fn bone_pose_to_affine_matches_node_pose_and_applies_shear() {
    let trs = NodePose2D::new(Vector2::new(12.0, -5.0), 0.35, Vector2::new(2.0, 3.0));
    let unsheared = BonePose2D::new(trs, Vector2::ZERO);
    assert_affine_close(unsheared.to_affine(), trs.to_matrix().to_glam());

    let sheared = BonePose2D::new(
        NodePose2D::new(Vector2::ZERO, 0.0, Vector2::ONE),
        Vector2::new(0.25, -0.15),
    );
    let m = sheared.to_affine().matrix2;
    assert_vec2_close(m.x_axis, Vec2::new(0.25_f32.cos(), 0.25_f32.sin()));
    assert_vec2_close(m.y_axis, Vec2::new((FRAC_PI_2 - 0.15).cos(), (FRAC_PI_2 - 0.15).sin()));
}

#[test]
fn compute_bone_world_affine_implements_all_five_inherit_modes_and_flips() {
    let parent = NodePose2D::new(Vector2::new(10.0, 20.0), FRAC_PI_2, Vector2::new(2.0, 4.0))
        .to_matrix()
        .to_glam();
    let child = BonePose2D::new(
        NodePose2D::new(Vector2::new(3.0, 1.0), 0.0, Vector2::ONE),
        Vector2::ZERO,
    );

    let expected_pos = parent.transform_point2(Vec2::new(3.0, 1.0));
    assert_vec2_close(expected_pos, Vec2::new(6.0, 26.0));

    let normal = compute_bone_world_affine(child, BoneInheritMode::Normal, Some(parent), false, false);
    assert_affine_close(normal, parent * child.to_affine());

    let only_trans = compute_bone_world_affine(child, BoneInheritMode::OnlyTranslation, Some(parent), false, false);
    assert_vec2_close(only_trans.translation, expected_pos);
    assert_vec2_close(only_trans.matrix2.x_axis, Vec2::X);
    assert_vec2_close(only_trans.matrix2.y_axis, Vec2::Y);

    // Parent rotated +90 deg with local scale (2, 4) stretches world X by 4 and world Y by 2
    // with zero world rotation and positive determinant.
    let no_rot_ref = compute_bone_world_affine(
        child,
        BoneInheritMode::NoRotationOrReflection,
        Some(parent),
        false,
        false,
    );
    assert_vec2_close(no_rot_ref.translation, expected_pos);
    assert_vec2_close(no_rot_ref.matrix2.x_axis, Vec2::new(4.0, 0.0));
    assert_vec2_close(no_rot_ref.matrix2.y_axis, Vec2::new(0.0, 2.0));

    // Reflected parent with negative scale (-3, 5) at 0 deg:
    // NoScale preserves X-reflection at unit length (-1, 1); NoScaleOrReflection strips reflection.
    let reflected_parent = NodePose2D::new(Vector2::ZERO, 0.0, Vector2::new(-3.0, 5.0))
        .to_matrix()
        .to_glam();
    let no_scale = compute_bone_world_affine(child, BoneInheritMode::NoScale, Some(reflected_parent), false, false);
    assert_vec2_close(no_scale.matrix2.x_axis, Vec2::new(-1.0, 0.0));
    assert_vec2_close(no_scale.matrix2.y_axis, Vec2::new(0.0, 1.0));

    let no_scale_no_ref = compute_bone_world_affine(
        child,
        BoneInheritMode::NoScaleOrReflection,
        Some(reflected_parent),
        false,
        false,
    );
    assert!(no_scale_no_ref.matrix2.determinant() > 0.0);
    assert_vec2_close(no_scale_no_ref.matrix2.x_axis, Vec2::new(-1.0, 0.0));
    assert_vec2_close(no_scale_no_ref.matrix2.y_axis, Vec2::new(0.0, -1.0));

    // Skeleton root flip_x mirrors X translation and X row.
    let root_pose = BonePose2D::new(
        NodePose2D::new(Vector2::new(5.0, 7.0), FRAC_PI_4, Vector2::ONE),
        Vector2::ZERO,
    );
    let flipped_root = compute_bone_world_affine(root_pose, BoneInheritMode::Normal, None, true, false);
    assert_vec2_close(flipped_root.translation, Vec2::new(-5.0, 7.0));
    assert!(flipped_root.matrix2.determinant() < 0.0);
}

#[test]
fn pose_instance_tracks_skin_required_activity_draw_order_and_attachment_fallback() {
    let mut stored = sample_stored_skeleton();
    // Remove bone 5 and ik_constraint 0 from default_skin so they only activate when equipped.
    stored.default_skin.bones.clear();
    stored.default_skin.ik_constraints.clear();
    let skeleton = Skeleton2D::from_stored(stored).unwrap();

    let mut pose = SkeletonPose2D::new(&skeleton);
    assert_eq!(pose.bone_count(), 6);
    assert_eq!(pose.slot_count(), 4);
    assert!(!pose.is_bone_active(5), "skin_required bone 5 must start inactive");
    assert!(!pose.is_ik_active(0), "skin_required IK 0 must start inactive");
    assert!(pose.is_physics_active(0), "default_skin still lists physics 0");

    // Mutating inactive bone 5 does not change its world affine until a skin enables it.
    let setup_bone5 = pose.bone_world_affine(5).unwrap();
    assert!(pose.set_bone_local_pose(
        5,
        BonePose2D::new(
            NodePose2D::new(Vector2::new(99.0, 0.0), 0.0, Vector2::ONE),
            Vector2::ZERO
        )
    ));
    let mut invoked_ops = Vec::new();
    pose.evaluate_world_transforms_with(&skeleton, |_, op| invoked_ops.push(op));
    assert_affine_close(pose.bone_world_affine(5).unwrap(), setup_bone5);
    assert!(
        !invoked_ops.contains(&UpdateOp2D::IK(0)),
        "inactive IK constraint must not invoke solver callback"
    );

    // Equip a named skin that requires bone 5 and overrides slot 2's 'bow' attachment.
    let cape_skin = Skin2D::from_stored(
        &StoredSkin2D {
            version: 0,
            name: "cape_pack".to_owned(),
            skeleton: asset_id(1),
            bones: vec![5],
            ik_constraints: vec![0],
            transform_constraints: vec![],
            path_constraints: vec![],
            physics_constraints: vec![],
            entries: vec![StoredSkinEntry2D {
                slot: 2,
                name: "bow".to_owned(),
                attachment: Attachment2D::Point(PointAttachment2D {
                    position: Vector2::new(7.0, 3.0),
                    rotation: 0.5,
                }),
            }],
        },
        None,
    )
    .unwrap();

    pose.refresh_skin_activity(&skeleton, Some(&cape_skin), None);
    assert!(pose.is_bone_active(5));
    assert!(pose.is_ik_active(0));

    invoked_ops.clear();
    pose.evaluate_world_transforms_with(&skeleton, |_, op| invoked_ops.push(op));
    assert!(invoked_ops.contains(&UpdateOp2D::IK(0)));
    assert!(pose.bone_world_affine(5).unwrap().translation.x > 50.0);

    // Runtime skin overrides active skin, which overrides default skin.
    let mut custom = RuntimeSkinData2D::new(asset_id(1));
    let override_skin = Skin2D::from_stored(
        &StoredSkin2D {
            version: 0,
            name: "custom_override".to_owned(),
            skeleton: asset_id(1),
            bones: vec![],
            ik_constraints: vec![],
            transform_constraints: vec![],
            path_constraints: vec![],
            physics_constraints: vec![],
            entries: vec![StoredSkinEntry2D {
                slot: 2,
                name: "bow".to_owned(),
                attachment: Attachment2D::Point(PointAttachment2D {
                    position: Vector2::new(42.0, 0.0),
                    rotation: 0.0,
                }),
            }],
        },
        None,
    )
    .unwrap();
    custom.add_skin(&override_skin).unwrap();

    match pose.resolve_slot_attachment(&skeleton, 2, Some(&cape_skin), Some(&custom)) {
        Some(ResolvedAttachment2D::Point(pt)) => assert_vec2_close(pt.position.to_glam(), Vec2::new(42.0, 0.0)),
        other => panic!("expected runtime skin point override, got {other:?}"),
    }
    match pose.resolve_slot_attachment(&skeleton, 2, Some(&cape_skin), None) {
        Some(ResolvedAttachment2D::Point(pt)) => assert_vec2_close(pt.position.to_glam(), Vec2::new(7.0, 3.0)),
        other => panic!("expected active skin point override, got {other:?}"),
    }
    assert!(matches!(
        pose.resolve_slot_attachment(&skeleton, 2, None, None),
        Some(ResolvedAttachment2D::Region { .. })
    ));

    // Draw order validation.
    assert!(!pose.set_draw_order(&[0, 1, 2]));
    assert!(!pose.set_draw_order(&[0, 1, 1, 3]));
    assert!(!pose.set_draw_order(&[0, 1, 2, 9]));
    assert!(pose.set_draw_order(&[3, 2, 1, 0]));
    assert_eq!(pose.draw_order(), &[3, 2, 1, 0]);

    pose.reset_to_setup_pose(&skeleton);
    assert_eq!(pose.draw_order(), &[0, 1, 2, 3]);
}

#[test]
fn pose_deforms_local_and_weighted_vertices_and_evaluates_regions_points_and_colors() {
    let skeleton = Skeleton2D::from_stored(sample_stored_skeleton()).unwrap();
    let mut pose = SkeletonPose2D::new(&skeleton);

    // Zero out rotations and set bone 1 at (10, 20), bone 2 at local (30, 0) -> world (40, 20).
    pose.set_bone_local_pose(
        1,
        BonePose2D::new(
            NodePose2D::new(Vector2::new(10.0, 20.0), 0.0, Vector2::ONE),
            Vector2::ZERO,
        ),
    );
    pose.set_bone_local_pose(
        2,
        BonePose2D::new(
            NodePose2D::new(Vector2::new(30.0, 0.0), 0.0, Vector2::ONE),
            Vector2::ZERO,
        ),
    );
    pose.evaluate_world_transforms(&skeleton);

    let quad = pose
        .compute_region_quad(1, Vec2::new(5.0, 0.0), 0.0, Vec2::ONE, Vec2::new(10.0, 4.0))
        .unwrap();
    assert_vec2_close(quad[0], Vec2::new(10.0, 18.0));
    assert_vec2_close(quad[2], Vec2::new(20.0, 22.0));

    let (pt_pos, pt_rot) = pose
        .compute_point_pose(
            2,
            PointAttachment2D {
                position: Vector2::new(5.0, -3.0),
                rotation: 0.5,
            },
        )
        .unwrap();
    assert_vec2_close(pt_pos, Vec2::new(45.0, 17.0));
    assert!((pt_rot - 0.5).abs() < 1e-4);

    // Weighted mesh on slot 1: vertex 0 has 0.75 * bone 1(bind (-10, 0)) + 0.25 * bone 2(bind (-5, 0)).
    // Bone 1 world (-10, 0) -> (0, 20); Bone 2 world (-5, 0) -> (35, 20).
    // 0.75 * 0 + 0.25 * 35 = 8.75, y = 20.
    let Some(ResolvedAttachment2D::Mesh { vertices, .. }) = pose.resolve_slot_attachment(&skeleton, 1, None, None)
    else {
        panic!("expected mesh on slot 1");
    };
    let mut deformed = Vec::new();
    assert!(pose.deform_vertices(1, vertices, None, &mut deformed));
    assert_eq!(deformed.len(), 4);
    assert_vec2_close(deformed[0], Vec2::new(8.75, 20.0));

    // Apply FFD offset (+4, +2) to bind entry 0 (weight 0.75 on bone 1 -> shifts world by (+3, +1.5)).
    let mut ffd = vec![Vec2::ZERO; vertices.bind_entry_count()];
    ffd[0] = Vec2::new(4.0, 2.0);
    assert!(pose.deform_vertices(1, vertices, Some(&ffd), &mut deformed));
    assert_vec2_close(deformed[0], Vec2::new(11.75, 21.5));

    // Reject wrong-length FFD slice.
    assert!(!pose.deform_vertices(1, vertices, Some(&[Vec2::ONE]), &mut deformed));

    // Local vertices on slot 0 clipping mask.
    let Some(ResolvedAttachment2D::Clipping(clip)) = pose.resolve_slot_attachment(&skeleton, 0, None, None) else {
        panic!("expected clipping attachment on slot 0");
    };
    assert!(pose.deform_vertices(1, &clip.vertices, None, &mut deformed));
    assert_eq!(deformed.len(), 3);
    assert_vec2_close(deformed[0], Vec2::new(-10.0, 0.0));

    let tinted = effective_slot_color(Color::new(0.5, 1.0, 0.25, 0.8), Color::new(0.4, 0.5, 1.0, 0.5));
    assert!((tinted.r() - 0.2).abs() < 1e-6);
    assert!((tinted.g() - 0.5).abs() < 1e-6);
    assert!((tinted.b() - 0.25).abs() < 1e-6);
    assert!((tinted.a() - 0.4).abs() < 1e-6);
}

#[cfg(feature = "render")]
#[test]
fn pose_composes_bone_transforms_with_ecs_transform2d_and_preserves_y_flip() {
    let skeleton = Skeleton2D::from_stored(sample_stored_skeleton()).unwrap();
    let mut pose = SkeletonPose2D::new(&skeleton);
    pose.set_bone_local_pose(
        1,
        BonePose2D::new(
            NodePose2D::new(Vector2::new(10.0, 5.0), 0.2, Vector2::ONE),
            Vector2::ZERO,
        ),
    );
    pose.evaluate_world_transforms(&skeleton);

    let local_entity = Transform2D::identity()
        .with_local_position(Vector2::new(100.0, 200.0))
        .with_local_scale(Vector2::new(2.0, -2.0));
    let world_entity: WorldTransform2D = local_entity.to_world();

    let from_local = pose.bone_world_affine_from_local(1, &local_entity).unwrap();
    let from_world = pose.bone_world_affine_in_entity(1, &world_entity).unwrap();
    assert_affine_close(from_local, from_world);

    let node_pose = pose.bone_node_pose_in_entity(1, &world_entity).unwrap();
    assert_vec2_close(node_pose.position.to_glam(), Vec2::new(120.0, 190.0));
    assert!(node_pose.scale.y < 0.0, "entity Y-flip must remain on scale.y");
    assert!(node_pose.scale.x > 0.0);
}
