use super::*;

fn skeleton() -> Skeleton {
    Skeleton::new(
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

fn binding(bone: u16, weight: f32) -> RagdollBone {
    RagdollBone {
        bone_index: bone,
        body: Entity::new(bone as u32, 1),
        body_from_bone: BoneTransform::IDENTITY,
        physics_weight: weight,
    }
}

fn targets(mapping: &RagdollMapping, skeleton: &Skeleton, global: Mat4) -> Vec<RagdollBodyTarget> {
    let mut targets = Vec::new();
    mapping
        .body_targets_into(
            skeleton,
            &skeleton.rest_pose,
            global,
            &mut Vec::new(),
            &mut targets,
        )
        .unwrap();
    targets
}

fn blend(
    skeleton: &Skeleton,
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

#[test]
fn rigid_offsets_round_trip_under_a_transformed_scaled_controller() {
    let skeleton = skeleton();
    let global = Mat4::from_scale_rotation_translation(
        Vec3::splat(2.0),
        Quat::from_rotation_y(0.6),
        Vec3::new(3.0, 4.0, 5.0),
    );
    let mut bone = binding(1, 1.0);
    bone.body_from_bone.translation = Vec3::new(0.3, 0.5, -0.2);
    bone.body_from_bone.rotation = Quat::from_rotation_z(0.4);
    let targets = targets(&RagdollMapping { bones: vec![bone] }, &skeleton, global);
    let target = targets[0].world_from_body;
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
fn per_bone_weights_reconstruct_against_blended_parents_not_authored_mapping_order() {
    let skeleton = skeleton();
    let poses = [
        (Entity::new(0, 1), Vec3::X * 4.0, Quat::IDENTITY),
        (Entity::new(1, 1), Vec3::new(8.0, 3.0, 0.0), Quat::IDENTITY),
    ];
    let mapping = RagdollMapping {
        bones: vec![binding(1, 0.5), binding(0, 1.0)],
    };
    let forward = blend(
        &skeleton,
        &targets(&mapping, &skeleton, Mat4::IDENTITY),
        Mat4::IDENTITY,
        &poses,
    );
    let reverse = RagdollMapping {
        bones: mapping.bones.into_iter().rev().collect(),
    };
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
    let mapping = RagdollMapping {
        bones: vec![binding(0, 0.0), binding(1, 1.0)],
    };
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
    for bones in [
        vec![binding(3, 0.0)],
        vec![binding(0, f32::NAN)],
        vec![binding(0, -0.1)],
        vec![binding(0, 1.1)],
        vec![binding(0, 0.0), binding(0, 1.0)],
    ] {
        assert!(RagdollMapping { bones }.validate(&skeleton).is_err());
    }
    let mut duplicate = binding(1, 1.0);
    duplicate.body = Entity::new(0, 1);
    assert!(matches!(
        RagdollMapping {
            bones: vec![binding(0, 1.0), duplicate]
        }
        .validate(&skeleton),
        Err(RagdollError::DuplicateBody(_))
    ));
    let mut scaled_offset = binding(0, 1.0);
    scaled_offset.body_from_bone.scale = Vec3::splat(2.0);
    assert!(matches!(
        RagdollMapping {
            bones: vec![scaled_offset]
        }
        .validate(&skeleton),
        Err(RagdollError::Offset(0))
    ));
}

#[test]
fn invalid_pose_or_sheared_physics_frame_fails_before_publication() {
    let skeleton = skeleton();
    let mapping = RagdollMapping {
        bones: vec![binding(0, 1.0)],
    };
    assert!(
        mapping
            .body_targets_into(
                &skeleton,
                &[],
                Mat4::IDENTITY,
                &mut Vec::new(),
                &mut Vec::new()
            )
            .is_err()
    );
    let mut shear = Mat4::IDENTITY;
    shear.y_axis.x = 0.5;
    assert!(
        mapping
            .body_targets_into(
                &skeleton,
                &skeleton.rest_pose,
                shear,
                &mut Vec::new(),
                &mut Vec::new()
            )
            .is_err()
    );
    let mut pose = skeleton.rest_pose.clone();
    pose[1].rotation = Quat::from_xyzw(0.0, 0.0, 0.0, 0.0);
    assert!(
        mapping
            .body_targets_into(
                &skeleton,
                &pose,
                Mat4::IDENTITY,
                &mut Vec::new(),
                &mut Vec::new()
            )
            .is_err()
    );
}
