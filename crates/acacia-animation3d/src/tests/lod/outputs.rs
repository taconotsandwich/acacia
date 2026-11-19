use super::*;
use glam::Quat;

#[test]
fn compact_palette_matches_full_hierarchy_with_omitted_roots_and_nonuniform_scale() {
    let mut skeleton = skeleton();
    skeleton.parent_indices[2] = -1;
    for (bone, pose) in skeleton.rest_pose.iter_mut().enumerate() {
        pose.rotation = Quat::from_rotation_z(0.2 * bone as f32);
        pose.scale = Vec3::new(1.0, 1.0 + bone as f32 * 0.2, 0.8);
    }
    skeleton.inverse_bind_matrices =
        crate::skinning::compute_skinning_matrices(&skeleton, &skeleton.rest_pose)
            .into_iter()
            .map(|matrix| matrix.inverse())
            .collect();
    for required in [vec![3], vec![4], vec![]] {
        let lod = SkeletonLod::compile(&skeleton, required).unwrap();
        let mut compact = lod.skeleton().rest_pose.clone();
        for pose in &mut compact {
            pose.translation += Vec3::X;
            pose.rotation *= Quat::from_rotation_y(-0.5);
        }
        let mut expanded = Vec::new();
        lod.expand(&compact, &mut expanded);
        let reference = crate::skinning::compute_skinning_matrices(&skeleton, &expanded);
        let mut models = Vec::new();
        let mut palette = Vec::new();
        lod.skinning_matrices_into(&compact, &mut models, &mut palette);
        assert_eq!(models.len(), lod.bones().len());
        assert_eq!(palette.len(), skeleton.bone_count as usize);
        for (actual, reference) in palette.iter().zip(&reference) {
            assert!(actual.abs_diff_eq(*reference, 3e-5));
        }
        let allocation = models.as_ptr();
        let palette_allocation = palette.as_ptr();
        lod.skinning_matrices_into(&compact, &mut models, &mut palette);
        assert_eq!(allocation, models.as_ptr());
        assert_eq!(palette_allocation, palette.as_ptr());
    }
}

#[test]
fn omitted_socket_follows_evaluated_ancestor_with_its_rest_local_chain() {
    let skeleton = skeleton();
    let lod = SkeletonLod::compile(&skeleton, [0]).unwrap();
    let compact = vec![BoneTransform {
        translation: Vec3::X * 5.0,
        rotation: Quat::from_rotation_z(0.7),
        ..BoneTransform::IDENTITY
    }];
    let mut expanded = Vec::new();
    lod.expand(&compact, &mut expanded);
    let expected =
        compact[0].to_mat4() * skeleton.rest_pose[1].to_mat4() * skeleton.rest_pose[3].to_mat4();
    assert!(
        crate::skinning::compute_model_space_bone(&skeleton, &expanded, 3)
            .abs_diff_eq(expected, 1e-6)
    );
}
