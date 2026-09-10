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
