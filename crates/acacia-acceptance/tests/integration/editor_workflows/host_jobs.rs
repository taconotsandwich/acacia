use super::*;
use acacia_asset::{ImportActionIdentity, ImportAssetDependency, ProjectImportStore};

#[test]
fn host_route_asset_job_undo_workflow() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let recents = temp.path().join("recents.toml");
    let launcher = LauncherService::with_recents_path(&recents);
    let mut host = EditorFixture::with_launcher(launcher);

    let created = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Launcher.Launcher.CreateProject")
            .with_argument("path", project_dir.display().to_string().into()),
    );
    assert!(created.is_success());
    assert_eq!(host.session.snapshot().project_name, "sample-project");

    let asset_path = project_dir.join("assets/custom/host.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "host").unwrap();

    let enqueued = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Jobs.EnqueueImportAsset")
            .with_argument("path", "assets/custom/host.txt".into())
            .with_argument("label", "Import host asset".into()),
    );
    let Some(job_id) = enqueued.value.and_then(|value| value.as_u64()) else {
        panic!("expected import job id");
    };
    let ran = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Jobs.Run").with_argument("id", job_id.into()),
    );
    assert!(ran.is_success());

    let asset = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Assets.EditorAssets.GetAssetAtPath")
            .with_argument("path", "assets/custom/host.txt".into()),
    );
    let asset_id = string_object_field(asset.value.as_ref().unwrap(), "id").to_string();
    assert_eq!(
        string_object_field(asset.value.as_ref().unwrap(), "lifecycleState"),
        AssetLifecycleState::Imported.label()
    );

    let labels_set = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Assets.EditorAssets.SetLabels")
            .with_argument("id", asset_id.clone().into())
            .with_argument(
                "labels",
                EditorHostValue::List(vec!["audio".into(), "common".into(), "audio".into()]),
            ),
    );
    assert!(labels_set.is_success());
    let labels = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Assets.EditorAssets.GetLabels")
            .with_argument("id", asset_id.clone().into()),
    );
    assert_eq!(
        string_list(labels.value.as_ref().unwrap()),
        vec!["audio", "common"]
    );
    let label_search = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Assets.EditorAssets.Search").with_argument(
            "query",
            object_value([
                ("text", "".into()),
                ("labels", EditorHostValue::List(vec!["audio".into()])),
            ]),
        ),
    );
    let assets = list_object_field(label_search.value.as_ref().unwrap(), "assets");
    assert!(
        assets
            .iter()
            .any(|asset| string_object_field(asset, "id") == asset_id)
    );

    let dependency_path = project_dir.join("assets/custom/dependency.txt");
    std::fs::write(&dependency_path, "dependency").unwrap();
    let imported_dependency = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Assets.EditorAssets.Import")
            .with_argument("path", "assets/custom/dependency.txt".into()),
    );
    assert!(imported_dependency.is_success());
    let dependency_id =
        serde_json::to_value(&imported_dependency.value).unwrap()["result"]["assetId"]
            .as_str()
            .unwrap()
            .to_string();
    let target = acacia_asset::ImportTarget::default();
    let mut write = ProjectImportStore::begin_write(&project_dir).unwrap();
    let host_asset_id = asset_id.parse().unwrap();
    let dependency_asset_id = dependency_id.parse().unwrap();
    let dependency_object_sha256 = write
        .manifest(&target)
        .unwrap()
        .output(dependency_asset_id)
        .map(|output| output.object_sha256.clone());
    let mut host_record = write
        .manifest(&target)
        .unwrap()
        .record_for_output(host_asset_id)
        .unwrap()
        .clone();
    host_record.action = ImportActionIdentity::new(
        host_record.action.primary().clone(),
        host_record.action.source_inputs().to_vec(),
        vec![
            ImportAssetDependency::new(dependency_asset_id, dependency_object_sha256, Vec::new())
                .unwrap(),
        ],
        host_record.action.settings().clone(),
        host_record.action.target().clone(),
        host_record.action.importer().clone(),
    )
    .unwrap();
    host_record
        .outputs
        .iter_mut()
        .find(|output| output.asset_id == host_asset_id)
        .unwrap()
        .dependencies = vec![dependency_asset_id];
    write.manifest_mut(&target).upsert(host_record).unwrap();
    write.commit().unwrap();
    let dependencies = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Assets.EditorAssets.GetDependencies")
            .with_argument("id", asset_id.clone().into()),
    );
    assert_eq!(
        string_list_object_field(dependencies.value.as_ref().unwrap(), "directDependencies"),
        vec![dependency_id]
    );

    let renamed = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Assets.EditorAssets.Rename")
            .with_argument("id", asset_id.into())
            .with_argument("newName", "renamed.txt".into()),
    );
    assert!(renamed.is_success());
    assert!(project_dir.join("assets/custom/renamed.txt").exists());

    let undone = host.dispatch(EditorHostRequest::new("Acacia.Editor.Undo.EditorUndo.Undo"));
    assert!(undone.is_success());
    assert!(project_dir.join("assets/custom/host.txt").exists());
}
