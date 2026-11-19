use super::*;
use std::f32::consts::FRAC_PI_4;

mod validation;

fn approx_eq(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

fn bone_transform_approx_eq(a: &BoneTransform, b: &BoneTransform) -> bool {
    approx_eq(a.translation.x, b.translation.x)
        && approx_eq(a.translation.y, b.translation.y)
        && approx_eq(a.translation.z, b.translation.z)
        && approx_eq(a.scale.x, b.scale.x)
        && approx_eq(a.scale.y, b.scale.y)
        && approx_eq(a.scale.z, b.scale.z)
        // Quaternion sign ambiguity: q and -q represent the same rotation.
        && (approx_eq(a.rotation.x, b.rotation.x)
            && approx_eq(a.rotation.y, b.rotation.y)
            && approx_eq(a.rotation.z, b.rotation.z)
            && approx_eq(a.rotation.w, b.rotation.w)
            || approx_eq(a.rotation.x, -b.rotation.x)
                && approx_eq(a.rotation.y, -b.rotation.y)
                && approx_eq(a.rotation.z, -b.rotation.z)
                && approx_eq(a.rotation.w, -b.rotation.w))
}

#[test]
fn test_bone_transform_identity() {
    let bt = BoneTransform::IDENTITY;
    let mat = bt.to_mat4();
    let roundtrip = BoneTransform::from_mat4(&mat);
    assert!(bone_transform_approx_eq(&bt, &roundtrip));
}

#[test]
fn test_bone_transform_trs_roundtrip() {
    let bt = BoneTransform {
        translation: Vec3::new(1.0, 2.0, 3.0),
        rotation: Quat::from_rotation_y(FRAC_PI_4),
        scale: Vec3::new(2.0, 0.5, 1.5),
    };
    let mat = bt.to_mat4();
    let roundtrip = BoneTransform::from_mat4(&mat);
    assert!(
        bone_transform_approx_eq(&bt, &roundtrip),
        "expected {bt:?}, got {roundtrip:?}"
    );
}

fn make_test_skeleton() -> Skeleton {
    Skeleton::new(
        vec![
            "Root".into(),
            "Spine".into(),
            "Head".into(),
            "LeftArm".into(),
        ],
        vec![-1, 0, 1, 1],
        vec![BoneTransform::IDENTITY; 4],
        vec![Mat4::IDENTITY; 4],
    )
}

#[test]
fn test_skeleton_bone_index_lookup() {
    let skel = make_test_skeleton();
    assert_eq!(skel.bone_index("Root"), Some(0));
    assert_eq!(skel.bone_index("Spine"), Some(1));
    assert_eq!(skel.bone_index("Head"), Some(2));
    assert_eq!(skel.bone_index("LeftArm"), Some(3));
    assert_eq!(skel.bone_index("Missing"), None);
}

#[test]
fn test_skeleton_validate_parent_ordering() {
    let valid = make_test_skeleton();
    assert!(valid.validate_parent_ordering());

    // Create an invalid skeleton where bone 1's parent is bone 2 (forward reference).
    let invalid = Skeleton::new(
        vec!["A".into(), "B".into(), "C".into()],
        vec![-1, 2, 0],
        vec![BoneTransform::IDENTITY; 3],
        vec![Mat4::IDENTITY; 3],
    );
    assert!(!invalid.validate_parent_ordering());
}

#[test]
fn test_bone_count_matches_arrays() {
    let skel = make_test_skeleton();
    assert_eq!(skel.bone_count as usize, skel.bone_names.len());
    assert_eq!(skel.bone_count as usize, skel.parent_indices.len());
    assert_eq!(skel.bone_count as usize, skel.rest_pose.len());
    assert_eq!(skel.bone_count as usize, skel.inverse_bind_matrices.len());
}
