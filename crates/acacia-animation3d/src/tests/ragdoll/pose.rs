use super::*;
use acacia_core::engine::EntityBits;

fn skeleton() -> Skeleton3D {
    Skeleton3D::new(
        vec!["root".into(), "child".into(), "socket".into()],
        vec![-1, 0, 1],
        vec![
            BoneTransform::IDENTITY,
            BoneTransform {
                translation: Vec3::Y,
                ..BoneTransform::IDENTITY
            },
            BoneTransform {
                translation: Vec3::Y,
                ..BoneTransform::IDENTITY
            },
        ],
        vec![Mat4::IDENTITY; 3],
    )
}

fn binding(bone: u16, weight: f32) -> RagdollBoneBinding {
    RagdollBoneBinding {
        bone_index: bone,
        body: Entity::new(bone as u32, 1),
        physics_weight: weight,
    }
}

/// A mapping of `bones` that recovers on its first weighted row, each body
/// placed and worked out as sitting on its bone's frame.
fn mapping(bones: Vec<RagdollBoneBinding>) -> RagdollMapping3D {
    let root = bones
        .iter()
        .find(|binding| binding.physics_weight > 0.0)
        .map_or(0, |binding| binding.bone_index);
    let mut mapping = RagdollMapping3D::default()
        .with_recovery_root_bone(root)
        .with_bones(bones);
    mapping.restore_body_placements(vec![Some(Mat4::IDENTITY); mapping.bones().len()]);
    mapping.set_body_offsets(vec![BoneTransform::IDENTITY; mapping.bones().len()]);
    mapping
}

fn authored(root: u16, bones: Vec<RagdollBoneBinding>) -> RagdollMapping3D {
    RagdollMapping3D::default()
        .with_recovery_root_bone(root)
        .with_bones(bones)
}

fn targets(mapping: &RagdollMapping3D, skeleton: &Skeleton3D, global: Mat4) -> Vec<RagdollBodyTarget> {
    let mut targets = Vec::new();
    mapping
        .body_targets_into(skeleton, &skeleton.rest_pose, global, &mut Vec::new(), &mut targets)
        .unwrap();
    targets
}

fn blend(
    skeleton: &Skeleton3D,
    targets: &[RagdollBodyTarget],
    global: Mat4,
    poses: &[(Entity, Vec3, Quat)],
) -> Vec<BoneTransform> {
    let mut output = Vec::new();
    blend_physics_pose_into(
        skeleton,
        &skeleton.rest_pose,
        global,
        targets,
        |body| {
            poses
                .iter()
                .find(|(entity, _, _)| *entity == body)
                .map(|(_, position, rotation)| (*position, *rotation))
        },
        &mut output,
        &mut Vec::new(),
    )
    .unwrap();
    output
}

fn scaled_controller() -> Mat4 {
    Mat4::from_scale_rotation_translation(Vec3::splat(2.0), Quat::from_rotation_y(0.6), Vec3::new(3.0, 4.0, 5.0))
}

#[test]
fn offsets_worked_out_from_the_rest_pose_round_trip_under_a_transformed_scaled_controller() {
    let skeleton = skeleton();
    let global = scaled_controller();
    let bone = binding(1, 1.0);
    let offset = BoneTransform {
        translation: Vec3::new(0.3, 0.5, -0.2),
        rotation: Quat::from_rotation_z(0.4),
        scale: Vec3::ONE,
    };
    let placed =
        global * crate::skinning::compute_model_space_bone(&skeleton, &skeleton.rest_pose, 1) * offset.to_mat4();
    let mut mapping = authored(1, vec![bone]);
    assert!(!mapping.has_body_placements());
    assert!(!mapping.has_body_offsets());

    mapping
        .place_bodies(Some(global), |body| (body == bone.body).then_some(placed))
        .unwrap();
    assert!(
        mapping.body_placements()[0]
            .unwrap()
            .abs_diff_eq(global.inverse() * placed, 1e-5)
    );
    assert!(mapping.has_body_placements());
    let offsets = mapping.rest_body_offsets(&skeleton).unwrap();
    assert_eq!(offsets.len(), 1);
    assert!(offsets[0].to_mat4().abs_diff_eq(offset.to_mat4(), 1e-5));
    assert_eq!(offsets[0].scale, Vec3::ONE);
    mapping.set_body_offsets(offsets);
    assert!(mapping.has_body_offsets());

    let targets = targets(&mapping, &skeleton, global);
    let target = targets[0].world_from_body;
    assert!(target.to_mat4().abs_diff_eq(placed, 1e-5));
    let output = blend(
        &skeleton,
        &targets,
        global,
        &[(bone.body, target.translation, target.rotation)],
    );
    for (actual, expected) in output.iter().zip(&skeleton.rest_pose) {
        assert!(actual.to_mat4().abs_diff_eq(expected.to_mat4(), 1e-5));
    }
}

#[test]
fn a_body_needs_its_bones_world_scale_and_a_rigid_placement_for_an_offset() {
    let skeleton = skeleton();
    let global = scaled_controller();
    let bone = binding(1, 1.0);
    let rest = global * crate::skinning::compute_model_space_bone(&skeleton, &skeleton.rest_pose, 1);
    let mut sheared = Mat4::IDENTITY;
    sheared.y_axis.x = 0.5;
    for placed in [
        Mat4::from_translation(rest.w_axis.truncate()),
        rest * Mat4::from_scale(Vec3::new(1.0, 2.0, 1.0)),
        rest * sheared,
    ] {
        let mut mapping = authored(1, vec![bone]);
        mapping.place_bodies(Some(global), |_| Some(placed)).unwrap();
        let derived = mapping.rest_body_offsets(&skeleton);
        assert!(matches!(derived, Err(RagdollError::Offset(1))), "{derived:?}");
    }
    let mut mapping = authored(1, vec![bone]);
    for global in [Some(sheared), None] {
        assert!(matches!(
            mapping.place_bodies(global, |_| Some(rest)),
            Err(RagdollError::Transform(_))
        ));
        assert_eq!(mapping.body_placements(), [None]);
    }
}

#[test]
fn each_row_keeps_the_placement_of_the_first_try_that_finds_its_body() {
    let skeleton = skeleton();
    let first = binding(0, 1.0);
    let later = binding(1, 1.0);
    let mut mapping = authored(0, vec![first, later]);
    let at = |x: f32| Mat4::from_translation(Vec3::X * x);
    let result = mapping.place_bodies(Some(Mat4::IDENTITY), |body| (body == first.body).then_some(at(1.0)));
    assert!(matches!(result, Err(RagdollError::Body(body)) if body == later.body));
    assert_eq!(mapping.body_placements(), [Some(at(1.0)), None]);
    assert!(!mapping.has_body_placements());
    let result = mapping.rest_body_offsets(&skeleton);
    assert!(matches!(result, Err(RagdollError::Body(body)) if body == later.body));

    mapping.place_bodies(Some(Mat4::IDENTITY), |_| Some(at(2.0))).unwrap();
    assert_eq!(mapping.body_placements(), [Some(at(1.0)), Some(at(2.0))]);
    assert!(mapping.has_body_placements());

    let mut unassigned = binding(1, 1.0);
    unassigned.body = Entity::PLACEHOLDER;
    let mut mapping = authored(0, vec![first, unassigned]);
    assert!(matches!(
        mapping.place_bodies(Some(Mat4::IDENTITY), |_| Some(Mat4::IDENTITY)),
        Err(RagdollError::MissingBody(1))
    ));
    assert_eq!(mapping.body_placements(), [Some(Mat4::IDENTITY), None]);
}

#[test]
fn restored_placements_replace_the_rows_and_drop_the_frames() {
    let mut mapping = mapping(vec![binding(0, 1.0), binding(1, 1.0)]);
    assert!(mapping.has_body_offsets());
    mapping.restore_body_placements(vec![None, Some(Mat4::IDENTITY)]);
    assert_eq!(mapping.body_placements(), [None, Some(Mat4::IDENTITY)]);
    assert!(!mapping.has_body_placements());
    assert!(!mapping.has_body_offsets());
    mapping.restore_body_placements(Vec::new());
    assert!(mapping.body_placements().is_empty());
    assert!(!mapping.has_body_placements());
}

#[test]
fn a_mapping_drives_no_body_before_its_offsets_are_worked_out() {
    let skeleton = skeleton();
    let unworked = authored(0, vec![binding(0, 1.0)]);
    let mut targets = Vec::new();
    let result = unworked.body_targets_into(
        &skeleton,
        &skeleton.rest_pose,
        Mat4::IDENTITY,
        &mut Vec::new(),
        &mut targets,
    );
    assert!(matches!(result, Err(RagdollError::Offset(0))));
    assert!(targets.is_empty());
    let mut bodies = mapping(vec![binding(0, 1.0)]);
    bodies.set_bone_body(0, Entity::new(9, 1));
    assert!(!bodies.has_body_placements());
    assert!(!bodies.has_body_offsets());
    assert_eq!(bodies.bones()[0].body, Entity::new(9, 1));
    let rows = mapping(vec![binding(0, 1.0)]).with_bones(vec![binding(1, 1.0)]);
    assert!(!rows.has_body_placements());
    assert!(!rows.has_body_offsets());
}

#[test]
fn per_bone_weights_reconstruct_against_blended_parents_not_authored_mapping_order() {
    let skeleton = skeleton();
    let poses = [
        (Entity::new(0, 1), Vec3::X * 4.0, Quat::IDENTITY),
        (Entity::new(1, 1), Vec3::new(8.0, 3.0, 0.0), Quat::IDENTITY),
    ];
    let mapping = mapping(vec![binding(1, 0.5), binding(0, 1.0)]);
    let forward = blend(
        &skeleton,
        &targets(&mapping, &skeleton, Mat4::IDENTITY),
        Mat4::IDENTITY,
        &poses,
    );
    let reverse = self::mapping(mapping.bones().iter().rev().copied().collect());
    let reverse = blend(
        &skeleton,
        &targets(&reverse, &skeleton, Mat4::IDENTITY),
        Mat4::IDENTITY,
        &poses,
    );
    assert_eq!(forward, reverse);
    assert_eq!(forward[0].translation, Vec3::X * 4.0);
    assert_eq!(forward[1].translation, Vec3::new(2.0, 2.0, 0.0));
    assert_eq!(forward[2], skeleton.rest_pose[2]);
    let world_socket = crate::skinning::compute_model_space_bone(&skeleton, &forward, 2);
    assert!(world_socket.abs_diff_eq(Mat4::from_translation(Vec3::new(6.0, 3.0, 0.0)), 1e-5));
}

#[test]
fn zero_weight_or_missing_body_keeps_animation_and_rejects_bad_bindings() {
    let skeleton = skeleton();
    let mapping = mapping(vec![binding(0, 0.0), binding(1, 1.0)]);
    let targets = targets(&mapping, &skeleton, Mat4::IDENTITY);
    assert_eq!(
        blend(
            &skeleton,
            &targets,
            Mat4::IDENTITY,
            &[(Entity::new(0, 1), Vec3::X * 99.0, Quat::IDENTITY)]
        ),
        skeleton.rest_pose
    );
    assert!(matches!(
        authored(0, vec![binding(3, 1.0)]).validate(&skeleton),
        Err(RagdollError::BoneIndex(3))
    ));
    for weight in [f32::NAN, -0.1, 1.1] {
        assert!(matches!(
            authored(0, vec![binding(0, weight)]).validate(&skeleton),
            Err(RagdollError::Weight(0))
        ));
    }
    assert!(matches!(
        authored(0, vec![binding(0, 0.0), binding(0, 1.0)]).validate(&skeleton),
        Err(RagdollError::DuplicateBone(0))
    ));
    let mut duplicate = binding(1, 1.0);
    duplicate.body = Entity::new(0, 1);
    assert!(matches!(
        authored(0, vec![binding(0, 1.0), duplicate]).validate(&skeleton),
        Err(RagdollError::DuplicateBody(_))
    ));
    let mut unassigned = binding(1, 1.0);
    unassigned.body = Entity::PLACEHOLDER;
    assert!(matches!(
        authored(0, vec![binding(0, 1.0), unassigned]).validate(&skeleton),
        Err(RagdollError::MissingBody(1))
    ));
}

#[test]
fn the_recovery_root_is_a_mapped_bone_with_nonzero_weight() {
    let skeleton = skeleton();
    let bones = vec![binding(0, 0.0), binding(1, 1.0)];
    assert!(authored(1, bones.clone()).validate(&skeleton).is_ok());
    for root in [0, 2] {
        assert!(matches!(
            authored(root, bones.clone()).validate(&skeleton),
            Err(RagdollError::Root(bone)) if bone == root
        ));
    }
    assert!(matches!(
        RagdollMapping3D::default().validate(&skeleton),
        Err(RagdollError::Root(0))
    ));
}

#[test]
fn invalid_pose_or_sheared_physics_frame_fails_before_publication() {
    let skeleton = skeleton();
    let mapping = mapping(vec![binding(0, 1.0)]);
    assert!(
        mapping
            .body_targets_into(&skeleton, &[], Mat4::IDENTITY, &mut Vec::new(), &mut Vec::new())
            .is_err()
    );
    let mut shear = Mat4::IDENTITY;
    shear.y_axis.x = 0.5;
    assert!(
        mapping
            .body_targets_into(&skeleton, &skeleton.rest_pose, shear, &mut Vec::new(), &mut Vec::new())
            .is_err()
    );
    let mut pose = skeleton.rest_pose.clone();
    pose[1].rotation = Quat::from_xyzw(0.0, 0.0, 0.0, 0.0);
    assert!(
        mapping
            .body_targets_into(&skeleton, &pose, Mat4::IDENTITY, &mut Vec::new(), &mut Vec::new())
            .is_err()
    );
}
