use super::*;
use acacia_animation3d::BoneTransform;
use acacia_editor::state::AssetEntry;

fn skeleton() -> Skeleton3D {
    acacia_animation3d::engine::skeleton_new(
        vec!["root".into(), "left".into(), "right".into(), "tip".into(), "tip".into()],
        vec![-1, 0, 0, 1, 2],
        vec![BoneTransform::IDENTITY; 5],
        vec![Mat4::IDENTITY; 5],
    )
}

#[test]
fn rest_and_bind_are_independent_model_space_poses() {
    let mut source = skeleton();
    acacia_animation3d::engine::skeleton_rest_pose_mut(&mut source)[0].translation = Vec3::X;
    acacia_animation3d::engine::skeleton_rest_pose_mut(&mut source)[1].translation = Vec3::Y * 2.0;
    acacia_animation3d::engine::skeleton_inverse_bind_matrices_mut(&mut source)[1] =
        Mat4::from_translation(-Vec3::Z * 3.0);
    let before = acacia_animation3d::asset_codec::encode(&source).unwrap();
    let view = inspect_skeleton(&source).unwrap();
    assert_eq!(
        Mat4::from_cols_array(&view.bones[1].rest_model).w_axis.truncate(),
        Vec3::new(1.0, 2.0, 0.0)
    );
    assert_eq!(
        Mat4::from_cols_array(&view.bones[1].bind_model).w_axis.truncate(),
        Vec3::Z * 3.0
    );
    assert_eq!(view.bounds_min, [0.0, 0.0, 0.0]);
    assert_eq!(view.bounds_max, [1.0, 2.0, 3.0]);
    assert_eq!(before, acacia_animation3d::asset_codec::encode(&source).unwrap());
}

#[test]
fn duplicate_leaf_names_keep_distinct_paths_and_indices() {
    let view = inspect_skeleton(&skeleton()).unwrap();
    assert_eq!(view.bones[3].path, ["root", "left", "tip"]);
    assert_eq!(view.bones[4].path, ["root", "right", "tip"]);
    assert_eq!(view.bones[3].parent, Some(1));
    assert_eq!(view.bones[4].parent, Some(2));
}

#[test]
fn malformed_skeletons_explain_the_failure_without_indexing_invalid_arrays() {
    let mut source = skeleton();
    acacia_animation3d::engine::skeleton_parent_indices_mut(&mut source).pop();
    assert!(inspect_skeleton(&source).unwrap_err().contains("bone arrays"));
    let mut source = skeleton();
    acacia_animation3d::engine::skeleton_parent_indices_mut(&mut source)[1] = 3;
    assert!(inspect_skeleton(&source).unwrap_err().contains("invalid parent 3"));
    acacia_animation3d::engine::skeleton_parent_indices_mut(&mut source)[1] = -2;
    assert!(inspect_skeleton(&source).unwrap_err().contains("invalid parent -2"));
    let mut source = skeleton();
    acacia_animation3d::engine::skeleton_inverse_bind_matrices_mut(&mut source)[2] = Mat4::ZERO;
    assert!(inspect_skeleton(&source).unwrap_err().contains("Bone 2"));
    acacia_animation3d::engine::skeleton_inverse_bind_matrices_mut(&mut source)[2] = Mat4::IDENTITY;
    acacia_animation3d::engine::skeleton_rest_pose_mut(&mut source)[2].rotation =
        glam::Quat::from_xyzw(0.0, 0.0, 0.0, 0.0);
    assert!(inspect_skeleton(&source).unwrap_err().contains("non-unit quaternion"));
}

#[test]
fn very_small_finite_bind_scale_is_not_mistaken_for_singularity() {
    let mut source = skeleton();
    acacia_animation3d::engine::skeleton_inverse_bind_matrices_mut(&mut source)[0] =
        Mat4::from_scale(Vec3::splat(1e-5));
    assert!(inspect_skeleton(&source).is_ok());
}

#[test]
fn missing_editor_import_is_visible_and_inspection_does_not_write_or_change_history() {
    crate::initialize_editor_registry();
    let root = tempfile::tempdir().unwrap();
    let mut state = EditorState::default();
    state.set_project("Synthetic skeleton", root.path().to_str().unwrap(), "");
    let id = AssetId::new().to_string();
    state.set_assets(vec![AssetEntry::new(
        &id,
        "Skeleton",
        Skeleton3D::TYPE_NAME,
        "assets/model.fbx#skeleton.acaciadata",
    )]);
    state.select_asset(&id);
    let before = state.snapshot();
    let view = selected_skeleton_view(&state, Ok(&ImportTarget::default())).unwrap();
    assert!(view.data.unwrap_err().contains("no imported output"));
    assert_eq!(state.snapshot(), before);
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
    let view = selected_skeleton_view(&state, Err("Import service unavailable".into())).unwrap();
    assert_eq!(view.data.unwrap_err(), "Import service unavailable");
}

/// Publish `outputs`, each target's skeleton bytes, as the imported output of
/// one authored skeleton. Answers its id, each output's object digest and the
/// generation committed.
fn publish_skeleton_outputs(
    project: &std::path::Path,
    path: &str,
    outputs: &[(ImportTarget, Vec<u8>)],
) -> (AssetId, Vec<String>, acacia_asset::Sha256Digest) {
    use acacia_asset::{
        AssetKey, ImportActionIdentity, ImportPrimaryInput, ImportRecord, ImporterActionIdentity,
        ImporterImplementation, ImporterSettings, ManifestOutput, hash_bytes,
    };

    let mut write = ProjectImportStore::begin_write(project).unwrap();
    let id = write
        .registry_mut()
        .register_authored_source(path, Skeleton3D::TYPE_NAME)
        .unwrap();
    let mut digests = Vec::new();
    for (target, bytes) in outputs {
        let savepoint = write.begin_savepoint().unwrap();
        let staged = savepoint.output_dir().join(format!("{id}.bin"));
        std::fs::write(&staged, bytes).unwrap();
        let prepared = savepoint.prepare(&[staged]).unwrap();
        let digest = prepared.outputs().next().unwrap().object_sha256().clone();
        let action = ImportActionIdentity::new(
            ImportPrimaryInput::new(id, AssetKey::project(path).unwrap(), hash_bytes(bytes)).unwrap(),
            vec![],
            vec![],
            ImporterSettings::empty(),
            target.clone(),
            ImporterActionIdentity::new(
                "test",
                "1",
                "default",
                "acacia-editor",
                "test-engine",
                ImporterImplementation::BuiltIn,
            )
            .unwrap(),
        )
        .unwrap();
        write
            .manifest_mut(target)
            .upsert(ImportRecord {
                action,
                outputs: vec![ManifestOutput {
                    asset_id: id,
                    subasset: None,
                    type_name: Skeleton3D::TYPE_NAME.into(),
                    object_sha256: digest.clone(),
                    dependencies: vec![],
                    references: Vec::new(),
                }],
            })
            .unwrap();
        write.publish_savepoint(prepared).unwrap();
        digests.push(digest.to_string());
    }
    let generation = write.commit().unwrap().generation_sha256().unwrap().clone();
    (id, digests, generation)
}

#[test]
fn inspection_reads_the_requested_import_target_without_changing_its_generation() {
    crate::initialize_editor_registry();
    use acacia_asset::ImportRole;

    let project = tempfile::tempdir().unwrap();
    let path = "assets/skeleton.acaciadata";
    let targets = [
        ImportTarget::standard("macos", ImportRole::Editor).unwrap(),
        ImportTarget::standard("macos", ImportRole::Client).unwrap(),
    ];
    let outputs = targets
        .iter()
        .enumerate()
        .map(|(index, target)| {
            let mut source = skeleton();
            acacia_animation3d::engine::skeleton_rest_pose_mut(&mut source)[0].translation =
                Vec3::X * (index + 1) as f32;
            (
                target.clone(),
                acacia_animation3d::asset_codec::encode(&source).unwrap(),
            )
        })
        .collect::<Vec<_>>();
    let (id, digests, generation) = publish_skeleton_outputs(project.path(), path, &outputs);
    let mut state = EditorState::default();
    state.set_project("Synthetic skeleton", project.path().to_str().unwrap(), "");
    state.set_assets(vec![AssetEntry::new(
        id.to_string(),
        "Skeleton",
        Skeleton3D::TYPE_NAME,
        path,
    )]);
    state.select_asset(&id.to_string());
    let before = state.snapshot();
    for (index, target) in targets.iter().enumerate() {
        let view = selected_skeleton_view(&state, Ok(target)).unwrap();
        assert_eq!(view.object_sha256, digests[index]);
        assert_eq!(
            view.data.unwrap().bones[0].rest_translation,
            [(index + 1) as f32, 0.0, 0.0]
        );
    }
    assert_eq!(state.snapshot(), before);
    assert_eq!(
        ProjectImportStore::open(project.path()).unwrap().generation_sha256(),
        Some(&generation)
    );
}

#[test]
fn a_skeleton_output_that_does_not_decode_is_reported_for_an_import_from_source() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    let path = "assets/skeleton.acaciadata";
    let target = ImportTarget::default();
    let (id, digests, _) =
        publish_skeleton_outputs(project.path(), path, &[(target.clone(), b"not a skeleton".to_vec())]);
    let mut state = EditorState::default();
    state.set_project("Synthetic skeleton", project.path().to_str().unwrap(), "");
    state.set_assets(vec![AssetEntry::new(
        id.to_string(),
        "Skeleton",
        Skeleton3D::TYPE_NAME,
        path,
    )]);
    let mut session = acacia_editor::session::EditorSession::from_state(state);
    let view = skeleton_view_for_asset(session.editor_state(), &id.to_string(), Ok(&target)).unwrap();
    let error = view.data.unwrap_err();
    assert!(
        error.starts_with("Cannot decode skeleton assets/skeleton.acaciadata: "),
        "{error}"
    );
    let failed = session.take_failed_loads();
    assert_eq!(failed.len(), 1, "{failed:?}");
    assert_eq!(failed[0].asset_id, id);
    assert_eq!(failed[0].object_sha256.to_string(), digests[0]);
    assert_eq!(failed[0].message, error);
    assert!(session.take_failed_loads().is_empty());
}
