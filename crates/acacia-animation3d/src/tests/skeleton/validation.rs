use super::*;
use acacia_core::{Asset, AssetId};
use acacia_loader::{AssetServer, HandleState};

#[test]
fn loader_and_lod_reject_the_same_malformed_hierarchies() {
    let mutations: [fn(&mut Skeleton); 8] = [
        |skeleton| skeleton.bone_count += 1,
        |skeleton| {
            skeleton.bone_names.pop();
        },
        |skeleton| {
            skeleton.parent_indices.pop();
        },
        |skeleton| {
            skeleton.rest_pose.pop();
        },
        |skeleton| {
            skeleton.inverse_bind_matrices.pop();
        },
        |skeleton| skeleton.parent_indices[0] = -2,
        |skeleton| skeleton.parent_indices[1] = 1,
        |skeleton| skeleton.parent_indices[1] = 3,
    ];
    for mutate in mutations {
        let mut skeleton = make_test_skeleton();
        mutate(&mut skeleton);
        let error = skeleton.validate().unwrap_err();
        assert!(matches!(
            SkeletonLod::compile(&skeleton, [0]),
            Err(BoneLodError::Skeleton(_))
        ));
        let id = AssetId::new();
        let mut server = AssetServer::new();
        server.register_loader(SkeletonLoader);
        crate::test_assets::add_asset_catalog(
            &mut server,
            &[(
                &format!("project://assets/{id}.acaciadata"),
                id,
                Skeleton::TYPE_NAME,
            )],
        );
        let handle =
            server.load_from_bytes::<Skeleton>(id, &crate::asset_codec::encode(&skeleton).unwrap());
        assert_eq!(handle.state(), HandleState::Failed);
        assert!(
            handle
                .error()
                .unwrap()
                .to_string()
                .contains(&error.to_string())
        );
    }
}

#[test]
fn invalid_negative_parent_is_not_a_root() {
    let mut skeleton = make_test_skeleton();
    skeleton.parent_indices[0] = -2;
    assert!(!skeleton.validate_parent_ordering());
    assert_eq!(
        skeleton.validate(),
        Err(SkeletonError::Parent {
            bone: 0,
            parent: -2
        })
    );
    assert!(
        Skeleton::new(Vec::new(), Vec::new(), Vec::new(), Vec::new())
            .validate()
            .is_ok()
    );
}

#[test]
fn unsigned_leaf_indices_survive_loading_lod_and_socket_traversal() {
    // Parent references are signed for the -1 root sentinel. A leaf's own u16
    // index need not fit i16 when its parent is still representable.
    let count = i16::MAX as usize + 2;
    let leaf = (count - 1) as u16;
    let mut skeleton = Skeleton::new(
        vec!["bone".into(); count],
        vec![0; count],
        vec![BoneTransform::IDENTITY; count],
        vec![Mat4::IDENTITY; count],
    );
    skeleton.parent_indices[0] = -1;
    skeleton.rest_pose[0].translation = Vec3::X * 3.0;
    skeleton.rest_pose[leaf as usize].translation = Vec3::Y;
    skeleton.validate().unwrap();
    let mut server = AssetServer::new();
    server.register_loader(SkeletonLoader);
    let handle = crate::test_assets::load(&mut server, AssetId::new(), &skeleton);
    let loaded = handle.get().unwrap();
    let lod = SkeletonLod::compile(&loaded, [leaf]).unwrap();
    assert_eq!(lod.bones(), [0, leaf]);
    let expected = Mat4::from_translation(Vec3::new(3.0, 1.0, 0.0));
    assert_eq!(
        crate::skinning::compute_model_space_bone(&loaded, &loaded.rest_pose, leaf),
        expected
    );
    let mut palette = Vec::new();
    lod.skinning_matrices_into(&lod.skeleton().rest_pose, &mut Vec::new(), &mut palette);
    assert_eq!(palette[leaf as usize], expected);
}
