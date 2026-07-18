use super::*;

#[test]
fn host_route_asset_job_undo_workflow() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let recents = temp.path().join("recents.toml");
    let launcher = LauncherService::with_recents_path(&recents);
    let mut host = EditorHost::with_parts(EditorService::new(), launcher);

    let created = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Launcher.Launcher.CreateProject")
            .with_argument("path", project_dir.display().to_string().into()),
    );
    assert!(created.is_success());
    assert_eq!(host.service().snapshot().project_name, "sample-project");

    let asset_path = project_dir.join("assets/custom/host.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "host").unwrap();

    let enqueued = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Service.Jobs.EnqueueImportAsset")
            .with_argument("path", "assets/custom/host.txt".into())
            .with_argument("label", "Import host asset".into()),
    );
    let Some(job_id) = enqueued.value.and_then(|value| value.as_u64()) else {
        panic!("expected import job id");
    };
    let ran = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Service.Jobs.Run")
            .with_argument("id", job_id.into()),
    );
    assert!(ran.is_success());

    let asset = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.GetAssetAtPath")
            .with_argument("path", "assets/custom/host.txt".into()),
    );
    let asset_id = string_object_field(asset.value.as_ref().unwrap(), "id").to_string();
    assert_eq!(
        string_object_field(asset.value.as_ref().unwrap(), "lifecycleState"),
        AssetLifecycleState::Imported.label()
    );

    let labels_set = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Assets.EditorAssets.SetLabels")
            .with_argument("id", asset_id.clone().into())
            .with_argument(
                "labels",
                EditorHostValue::List(vec!["audio".into(), "common".into(), "audio".into()]),
            ),
    );
    assert!(labels_set.is_success());
    let labels = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.GetLabels")
            .with_argument("id", asset_id.clone().into()),
    );
    assert_eq!(
        string_list(labels.value.as_ref().unwrap()),
        vec!["audio", "common"]
    );
    let label_search = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.Search").with_argument(
            "query",
            object_value([
                ("text", "".into()),
                ("labels", EditorHostValue::List(vec!["audio".into()])),
            ]),
        ),
    );
    let assets = list_object_field(label_search.value.as_ref().unwrap(), "assets");
    assert!(assets
        .iter()
        .any(|asset| string_object_field(asset, "id") == asset_id));

    let dependency_path = project_dir.join("assets/custom/dependency.txt");
    std::fs::write(&dependency_path, "dependency").unwrap();
    let imported_dependency = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.Import")
            .with_argument("path", "assets/custom/dependency.txt".into()),
    );
    assert!(imported_dependency.is_success());
    let dependency_id = imported_dependency
        .value
        .as_ref()
        .and_then(EditorHostValue::as_str)
        .unwrap()
        .to_string();
    let import_manifest_dir = project_dir.join(".acacia-cache/imports");
    std::fs::create_dir_all(&import_manifest_dir).unwrap();
    std::fs::write(
        import_manifest_dir.join("import.manifest"),
        format!(
            "schema = 1\n\n[[entries]]\nasset_id = \"{asset_id}\"\nprofile_name = \"desktop\"\ninput_fingerprint = \"host\"\noutput_hash = \"host\"\ndependencies = [\"{dependency_id}\"]\n"
        ),
    )
    .unwrap();
    let dependencies = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.GetDependencies")
            .with_argument("id", asset_id.clone().into()),
    );
    assert_eq!(
        string_list_object_field(dependencies.value.as_ref().unwrap(), "directDependencies"),
        vec![dependency_id]
    );

    let renamed = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Assets.EditorAssets.Rename")
            .with_argument("id", asset_id.into())
            .with_argument("newName", "renamed.txt".into()),
    );
    assert!(renamed.is_success());
    assert!(project_dir.join("assets/custom/renamed.txt").exists());

    let undone = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.Undo.EditorUndo.Undo",
    ));
    assert!(undone.is_success());
    assert!(project_dir.join("assets/custom/host.txt").exists());
}
