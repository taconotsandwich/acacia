use super::*;
use glam::Vec3;

fn approx_eq_mat4(a: &Mat4, b: &Mat4) -> bool {
    let a_cols = a.to_cols_array();
    let b_cols = b.to_cols_array();
    a_cols
        .iter()
        .zip(b_cols.iter())
        .all(|(x, y)| (x - y).abs() < 1e-5)
}

fn make_identity_skeleton(bone_count: usize, parent_indices: Vec<i16>) -> Skeleton {
    Skeleton::new(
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
        assert!(
            dual_len < 1e-5,
            "bone {i} dual should be near zero, got {dual:?}"
        );
    }
}

#[test]
fn skin_codec_round_trips_bind_correction() {
    let skin = Skin {
        skeleton_id: AssetId::new(),
        influences: vec![SkinInfluence {
            joints: [0, 1, 2, 3],
            weights: [0.4, 0.3, 0.2, 0.1],
        }],
        bind_correction: vec![Mat4::from_rotation_z(0.25)],
    };

    let bytes = crate::asset_codec::encode(&skin).expect("encode skin");
    let decoded: Skin = crate::asset_codec::decode(&bytes).expect("decode skin");

    assert_eq!(decoded.skeleton_id, skin.skeleton_id);
    assert_eq!(decoded.influences, skin.influences);
    assert!(approx_eq_mat4(
        &decoded.bind_correction[0],
        &skin.bind_correction[0]
    ));
}
