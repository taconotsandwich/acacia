use super::*;
use glam::Vec3;

fn approx_eq_mat4(a: &Mat4, b: &Mat4) -> bool {
    let a_cols = a.to_cols_array();
    let b_cols = b.to_cols_array();
    a_cols.iter().zip(b_cols.iter()).all(|(x, y)| (x - y).abs() < 1e-5)
}

fn make_identity_skeleton(bone_count: usize, parent_indices: Vec<i16>) -> Skeleton3D {
    Skeleton3D::new(
        (0..bone_count).map(|i| format!("Bone{i}")).collect(),
        parent_indices,
        vec![BoneTransform::IDENTITY; bone_count],
        vec![Mat4::IDENTITY; bone_count],
    )
}

#[test]
fn test_skinning_identity() {
    // Rest pose with identity inverse_bind should produce identity matrices.
    let skel = make_identity_skeleton(3, vec![-1, 0, 1]);
    let locals = vec![BoneTransform::IDENTITY; 3];
    let result = compute_skinning_matrices(&skel, &locals);

    assert_eq!(result.len(), 3);
    for (i, m) in result.iter().enumerate() {
        assert!(
            approx_eq_mat4(m, &Mat4::IDENTITY),
            "bone {i} should be identity, got {m:?}"
        );
    }
}

#[test]
fn test_skinning_with_parent() {
    // 2-bone chain: root translated by (1,0,0), child translated by (0,2,0).
    // Model-space of child = root * child = translate(1,2,0).
    // With identity inverse_bind, skinning matrix = model-space.
    let skel = make_identity_skeleton(2, vec![-1, 0]);

    let locals = vec![
        BoneTransform {
            translation: Vec3::new(1.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
        BoneTransform {
            translation: Vec3::new(0.0, 2.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    ];

    let result = compute_skinning_matrices(&skel, &locals);
    assert_eq!(result.len(), 2);

    // Root: translate(1,0,0)
    let expected_root = Mat4::from_translation(Vec3::new(1.0, 0.0, 0.0));
    assert!(
        approx_eq_mat4(&result[0], &expected_root),
        "root mismatch: {:?}",
        result[0]
    );

    // Child: translate(1,0,0) * translate(0,2,0) = translate(1,2,0)
    let expected_child = Mat4::from_translation(Vec3::new(1.0, 2.0, 0.0));
    assert!(
        approx_eq_mat4(&result[1], &expected_child),
        "child mismatch: {:?}",
        result[1]
    );
}

#[test]
fn retained_skinning_vectors_reuse_their_allocations() {
    let skeleton = make_identity_skeleton(3, vec![-1, 0, 1]);
    let mut locals = vec![BoneTransform::IDENTITY; 3];
    let mut model_space = Vec::new();
    let mut output = Vec::new();

    compute_skinning_matrices_into(&skeleton, &locals, &mut model_space, &mut output);
    let model_space_allocation = model_space.as_ptr();
    let output_allocation = output.as_ptr();

    locals[0].translation = Vec3::X;
    compute_skinning_matrices_into(&skeleton, &locals, &mut model_space, &mut output);

    assert_eq!(model_space.as_ptr(), model_space_allocation);
    assert_eq!(output.as_ptr(), output_allocation);
    assert!(approx_eq_mat4(&output[2], &Mat4::from_translation(Vec3::X)));
}

#[test]
fn test_model_space_single_bone() {
    // compute_model_space_bone should match the model-space portion of the
    // full skinning computation (before inverse bind multiply).
    let skel = make_identity_skeleton(3, vec![-1, 0, 1]);

    let locals = vec![
        BoneTransform {
            translation: Vec3::new(1.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
        BoneTransform {
            translation: Vec3::new(0.0, 2.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
        BoneTransform {
            translation: Vec3::new(0.0, 0.0, 3.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    ];

    let model_bone2 = compute_model_space_bone(&skel, &locals, 2);
    // Expected: translate(1,0,0) * translate(0,2,0) * translate(0,0,3) = translate(1,2,3)
    let expected = Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0));
    assert!(
        approx_eq_mat4(&model_bone2, &expected),
        "model space bone 2 mismatch: {model_bone2:?}"
    );

    // Also verify it matches the full computation (identity inverse_bind).
    let full = compute_skinning_matrices(&skel, &locals);
    assert!(
        approx_eq_mat4(&model_bone2, &full[2]),
        "single bone should match full computation"
    );
}

#[test]
fn test_dual_quat_identity() {
    // Rest pose with identity inverse_bind should produce (IDENTITY, zero dual) pairs.
    let skel = make_identity_skeleton(2, vec![-1, 0]);
    let locals = vec![BoneTransform::IDENTITY; 2];
    let result = compute_skinning_dual_quats(&skel, &locals);

    assert_eq!(result.len(), 2);
    for (i, (real, dual)) in result.iter().enumerate() {
        let real_diff = (*real - Quat::IDENTITY).length_squared();
        assert!(
            real_diff < 1e-5 || (*real + Quat::IDENTITY).length_squared() < 1e-5,
            "bone {i} real should be identity, got {real:?}"
        );
        // Dual should be (0,0,0,0) for zero translation.
        let dual_len = dual.length_squared();
        assert!(dual_len < 1e-5, "bone {i} dual should be near zero, got {dual:?}");
    }
}

#[test]
fn skin_codec_round_trips_influences_and_bind_correction() {
    let list = (0..6)
        .map(|joint| acacia_core::SkinInfluence {
            joint,
            weight: f32::from(joint + 1),
        })
        .chain([acacia_core::SkinInfluence { joint: 9, weight: 1.0 }])
        .collect();
    let skin = Skin3D {
        skeleton_id: AssetId::new(),
        influences: SkinInfluences::new(vec![6, 0, 1], list).unwrap(),
        bind_correction: vec![Mat4::from_rotation_z(0.25)],
    };

    let bytes = crate::asset_codec::encode(&skin).expect("encode skin");
    let decoded: Skin3D = crate::asset_codec::decode(&bytes).expect("decode skin");

    assert_eq!(decoded.skeleton_id, skin.skeleton_id);
    assert_eq!(decoded.influences, skin.influences);
    assert_eq!(decoded.influences.vertex(0).unwrap().len(), 6);
    assert!(approx_eq_mat4(&decoded.bind_correction[0], &skin.bind_correction[0]));
}

/// A skin as the four-joint shape stored it: four joint indices and four
/// weights for every vertex.
#[derive(serde::Serialize)]
struct FourJointSkin {
    skeleton_id: AssetId,
    influences: Vec<FourJointInfluence>,
    bind_correction: Vec<Mat4>,
}

#[derive(serde::Serialize)]
struct FourJointInfluence {
    joint0: u16,
    joint1: u16,
    joint2: u16,
    joint3: u16,
    weight0: f32,
    weight1: f32,
    weight2: f32,
    weight3: f32,
}

fn four_joint(joints: [u16; 4], weights: [f32; 4]) -> FourJointInfluence {
    FourJointInfluence {
        joint0: joints[0],
        joint1: joints[1],
        joint2: joints[2],
        joint3: joints[3],
        weight0: weights[0],
        weight1: weights[1],
        weight2: weights[2],
        weight3: weights[3],
    }
}

#[test]
fn four_joint_skin_bytes_fail_to_load_as_a_deserialize_error() {
    let zero = four_joint([0; 4], [0.0; 4]);
    let rigid = four_joint([3, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]);
    let blended = four_joint([1, 2, 4, 3], [0.4, 0.3, 0.2, 0.1]);
    let skins = [
        FourJointSkin {
            skeleton_id: AssetId::new(),
            influences: vec![four_joint([0; 4], [0.0; 4])],
            bind_correction: Vec::new(),
        },
        FourJointSkin {
            skeleton_id: AssetId::new(),
            influences: vec![zero, rigid, blended],
            bind_correction: vec![Mat4::IDENTITY, Mat4::from_rotation_z(0.25)],
        },
        FourJointSkin {
            skeleton_id: AssetId::new(),
            influences: (0..64)
                .map(|vertex| four_joint([vertex, vertex + 1, 0, 0], [0.75, 0.25, 0.0, 0.0]))
                .collect(),
            bind_correction: Vec::new(),
        },
    ];

    for old in &skins {
        let bytes = acacia_binary::typed_payload::encode(Skin3D::TYPE_NAME, old).expect("encode the old shape");
        assert!(matches!(
            crate::asset_codec::decode::<Skin3D>(&bytes),
            Err(acacia_binary::BinaryError::Deserialize(_))
        ));
        assert!(matches!(
            Skin3DLoader.load(&bytes, &mut LoadContext::new(AssetId::new())),
            Err(AssetError::Deserialize(_))
        ));
    }
}
