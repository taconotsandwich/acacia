use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension,
    DescriptorKey, DescriptorManifest, DescriptorValue, FieldDescriptor, FieldType,
};
use acacia_editor::{
    host::{EditorHost, EditorHostRequest, EditorHostValue},
    recent::{LauncherProjectAction, LauncherService},
    service::{
        EditorJobKind, EditorJobOperation, EditorJobRequest, EditorJobStatus, EditorService,
    },
    state::AssetLifecycleState,
};
use acacia_scripting_core::field_map::{
    seal_script_layout_fingerprint, FieldBlobEntry, VERSION as FIELD_MAP_VERSION,
};
use std::collections::BTreeMap;

#[test]
fn project_script_attach_save_reopen_workflow() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();

    assert!(service.create_script_asset("PlayerController").is_success());
    write_behavior_manifest(&project_dir, "Game.PlayerController", "PlayerController");

    let (mut service, _) = EditorService::open_project(&project_dir).unwrap();
    let root_id = service.snapshot().nodes[0].id.clone();

    service.select_node(&root_id);
    assert!(service
        .attach_script_to_selected_node("Game.PlayerController")
        .is_success());
    service.save_world();

    let (reopened, _) = EditorService::open_project(&project_dir).unwrap();
    let root = &reopened.snapshot().nodes[0];

    assert!(project_dir
        .join("assets/scripts/PlayerController.cs")
        .exists());
    assert!(root.scripts.contains_key("Game.PlayerController"));
    assert!(reopened
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/scripts/PlayerController.cs"));
}

fn write_behavior_manifest(project_dir: &std::path::Path, full_name: &str, name: &str) {
    let manifest_dir = project_dir.join("build/editor/debug/scripts-native");
    std::fs::create_dir_all(&manifest_dir).unwrap();
    let type_id = xxhash_rust::xxh64::xxh64(full_name.as_bytes(), 0);
    let field_map_entry = seal_script_layout_fingerprint(FieldBlobEntry {
        network_schema_id: 0,
        type_id,
        layout_fingerprint: 0,
        type_aliases: Vec::new(),
        blob_size: 0,
        blob_alignment: 1,
        fields: Vec::new(),
        dynamic_fields: Vec::new(),
        default_blob: Vec::new(),
        dynamic_defaults: Vec::new(),
    })
    .unwrap();
    let mut field_map = Vec::new();
    field_map.extend_from_slice(b"ACSF");
    field_map.extend_from_slice(&FIELD_MAP_VERSION.to_le_bytes());
    field_map.extend_from_slice(&0u16.to_le_bytes());
    field_map.extend_from_slice(&1u16.to_le_bytes());
    field_map.extend_from_slice(&type_id.to_le_bytes());
    field_map.extend_from_slice(&field_map_entry.layout_fingerprint.to_le_bytes());
    field_map.extend_from_slice(&field_map_entry.network_schema_id.to_le_bytes());
    field_map.extend_from_slice(&0u16.to_le_bytes());
    field_map.extend_from_slice(&0u32.to_le_bytes());
    field_map.extend_from_slice(&1u32.to_le_bytes());
    field_map.extend_from_slice(&0u16.to_le_bytes());
    field_map.extend_from_slice(&0u16.to_le_bytes());
    field_map.extend_from_slice(&2u32.to_le_bytes());
    field_map.extend_from_slice(b"{}");
    field_map.extend_from_slice(&0u16.to_le_bytes());
    std::fs::write(manifest_dir.join("field_map.bin"), field_map).unwrap();
    std::fs::write(
        manifest_dir.join("behavior_manifest.json"),
        format!(
            r#"{{"schemaVersion":1,"behaviors":[{{"fullName":"{full_name}","name":"{name}","typeId":{type_id},"callbackMask":0,"dimension":"general"}}]}}"#
        ),
    )
    .unwrap();
}

#[test]
fn project_asset_register_refresh_open_workflow() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/player.node_asset");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "node_asset").unwrap();

    assert!(service
        .register_asset("assets/custom/player.node_asset")
        .is_success());
    service.refresh_assets();
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.node_asset")
        .unwrap()
        .id
        .clone();

    service.select_asset(&asset_id);
    service.open_selected_asset();

    assert!(service.snapshot().console_entries.iter().any(|entry| {
        entry.source == "assets"
            && entry.message == "Selected asset path: assets/custom/player.node_asset"
    }));

    let (reopened, _) = EditorService::open_project(&project_dir).unwrap();
    assert!(reopened
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/player.node_asset"));
}

#[test]
fn launcher_job_and_asset_lifecycle_workflow() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let recents = temp.path().join("recents.toml");
    let launcher = LauncherService::with_recents_path(&recents);

    let created = launcher.create_project(&project_dir, None).unwrap();
    assert_eq!(created.action, LauncherProjectAction::Created);
    assert_eq!(created.recent_projects.len(), 1);

    let (mut service, _) = EditorService::open_project(&project_dir).unwrap();
    let asset_path = project_dir.join("assets/custom/enemy.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "enemy").unwrap();
    let job_id = service.enqueue_job_request(
        EditorJobRequest::new(EditorJobKind::ImportAssets, "Import assets").with_operation(
            EditorJobOperation::ImportAsset("assets/custom/enemy.txt".to_string()),
        ),
    );
    assert!(service.run_job(job_id).is_success());

    let jobs = service.jobs();
    assert_eq!(jobs[0].status, EditorJobStatus::Succeeded);
    assert_eq!(jobs[0].progress_percent, 100);
    assert!(service
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/enemy.txt"
            && asset.lifecycle_state == AssetLifecycleState::Imported));

    let opened = launcher.open_project(&project_dir).unwrap();
    assert_eq!(opened.action, LauncherProjectAction::Opened);
    assert_eq!(opened.recent_projects.len(), 1);
    assert_eq!(opened.recent_projects[0].name, "sample-project");
    assert_eq!(
        opened.recent_projects[0].path,
        project_dir.canonicalize().unwrap().display().to_string()
    );
}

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
            "[[entries]]\nasset_id = \"{asset_id}\"\nprofile_name = \"desktop\"\ninput_fingerprint = \"host\"\noutput_hash = \"host\"\ndependencies = [\"{dependency_id}\"]\n"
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

#[test]
fn headless_host_world_asset_and_console_routes_workflow() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("headless-project");
    let mut host = EditorHost::new();

    let created = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Launcher.Launcher.CreateProject")
            .with_argument("path", project_dir.display().to_string().into()),
    );
    assert!(created.is_success());
    host.set_component_manifest(headless_component_manifest(&project_dir));

    let root_id = host.service().snapshot().nodes[0].id.clone();
    let created_child = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object_value([
                ("name", "Headless Child".into()),
                ("parent", root_id.clone().into()),
                ("dimension", "3d".into()),
                (
                    "transform",
                    object_value([
                        ("position", f64_list([1.0, 2.0, 3.0])),
                        ("rotation", f64_list([0.0, 0.0, 0.0, 1.0])),
                        ("scale", f64_list([2.0, 2.0, 2.0])),
                    ]),
                ),
            ]),
        ),
    );
    assert!(created_child.is_success());
    let child_id = created_child
        .value
        .as_ref()
        .and_then(EditorHostValue::as_str)
        .unwrap()
        .to_string();

    let children = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.GetChildren")
            .with_argument("node", root_id.clone().into()),
    );
    let EditorHostValue::List(children) = children.value.unwrap() else {
        panic!("expected children list");
    };
    // The default 3D template seeds a camera and light under the root; the
    // created child lands after them.
    let child_names: Vec<&str> = children
        .iter()
        .map(|child| string_object_field(child, "name"))
        .collect();
    assert_eq!(
        child_names,
        ["Camera", "Directional Light", "Headless Child"]
    );

    let transform = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.GetTransform3D")
            .with_argument("node", child_id.clone().into()),
    );
    assert_eq!(
        list_f64_object_field(transform.value.as_ref().unwrap(), "position"),
        vec![1.0, 2.0, 3.0]
    );

    let edited = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.WorldNodes.SetTransform3D")
            .with_argument("node", child_id.clone().into())
            .with_argument(
                "transform",
                object_value([
                    ("position", f64_list([4.0, 5.0, 6.0])),
                    ("rotation", f64_list([0.0, 0.0, 0.0, 1.0])),
                    ("scale", f64_list([1.0, 1.0, 1.0])),
                ]),
            ),
    );
    assert!(edited.is_success());

    let deactivated = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.WorldNodes.SetEnabled")
            .with_argument("node", child_id.clone().into())
            .with_argument("enabled", false.into()),
    );
    assert!(deactivated.is_success());
    let child_node = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.GetNode")
            .with_argument("node", child_id.clone().into()),
    );
    assert!(!bool_object_field(
        child_node.value.as_ref().unwrap(),
        "isActive"
    ));

    let component_type = object_value([
        ("stableId", "acacia.test.HeadlessEmitter".into()),
        ("displayName", "Headless Emitter".into()),
    ]);
    let attached = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.AttachComponent")
            .with_argument("node", child_id.clone().into())
            .with_argument("componentType", component_type.clone()),
    );
    assert!(attached.is_success());
    let inspector_edit = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.SetValue")
            .with_argument("node", child_id.clone().into())
            .with_argument("componentType", component_type.clone())
            .with_argument("path", "gain".into())
            .with_argument(
                "value",
                object_value([
                    ("kind", "Double".into()),
                    ("doubleValue", EditorHostValue::F64(0.5)),
                ]),
            ),
    );
    assert!(inspector_edit.is_success());
    let inspector_value = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetValue")
            .with_argument("node", child_id.clone().into())
            .with_argument("componentType", component_type)
            .with_argument("path", "gain".into()),
    );
    assert_eq!(
        f64_object_field(inspector_value.value.as_ref().unwrap(), "doubleValue"),
        0.5
    );

    let folder = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Assets.EditorAssets.CreateFolder")
            .with_argument("parent", "".into())
            .with_argument("name", "headless".into()),
    );
    assert!(folder.is_success());
    assert!(project_dir.join("assets/headless").is_dir());

    let folders = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.GetFolders")
            .with_argument("path", "".into()),
    );
    let EditorHostValue::List(folders) = folders.value.unwrap() else {
        panic!("expected folder list");
    };
    assert!(folders
        .iter()
        .any(|folder| string_object_field(folder, "path") == "headless"));

    let snapshot = host.dispatch(EditorHostRequest::value("Acacia.Editor.Headless.Snapshot"));
    assert!(snapshot.is_success());
    assert_eq!(
        string_object_field(snapshot.value.as_ref().unwrap(), "projectName"),
        "headless-project"
    );

    let commands = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.Diagnostics.EditorConsole.GetCommands",
    ));
    let EditorHostValue::List(commands) = commands.value.unwrap() else {
        panic!("expected console command list");
    };
    assert!(commands
        .iter()
        .any(|command| string_object_field(command, "id") == "clear"));

    let help = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Diagnostics.EditorConsole.Execute")
            .with_argument("commandLine", "help".into()),
    );
    assert!(bool_object_field(help.value.as_ref().unwrap(), "success"));

    let clear_on_play = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Diagnostics.EditorConsole.SetClearOnPlay")
            .with_argument("enabled", true.into()),
    );
    assert!(clear_on_play.is_success());
    let enter_play = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.EditorApplication.EnterPlayMode",
    ));
    assert!(enter_play.is_success());
    let entries = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.Diagnostics.EditorConsole.GetEntries",
    ));
    assert!(matches!(
        entries.value.as_ref().unwrap(),
        EditorHostValue::List(entries) if entries.is_empty()
    ));

    let saved = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.EditorApplication.SaveAll",
    ));
    assert!(saved.is_success());
    let (reopened, _) = EditorService::open_project(&project_dir).unwrap();
    let reopened_snapshot = reopened.snapshot();
    let persisted = reopened_snapshot
        .nodes
        .iter()
        .find(|node| node.id == child_id)
        .unwrap();
    assert_eq!(persisted.name, "Headless Child");
    assert_eq!(persisted.position, [4.0, 5.0, 6.0]);
    assert!(!persisted.active);
    let gain = persisted
        .components
        .get("HeadlessEmitter")
        .and_then(toml::Value::as_table)
        .and_then(|table| table.get("gain"))
        .and_then(toml::Value::as_float)
        .unwrap();
    assert_eq!(gain, 0.5);
}

const EMITTER_PREFAB_TOML: &str = r#"
[node_file]
id = "11111111-1111-1111-1111-111111111111"
name = "emitter"
format_version = 1

[[node]]
id = "22222222-2222-2222-2222-222222222222"
name = "EmitterRoot"
dimension = "general"

[node.components.HeadlessEmitter]
gain = 1.5
"#;

/// Recursively search an Inspect response for any property flagged overridden.
fn any_overridden(value: &EditorHostValue) -> bool {
    match value {
        EditorHostValue::Object(map) => {
            matches!(map.get("isOverridden"), Some(EditorHostValue::Bool(true)))
                || map.values().any(any_overridden)
        }
        EditorHostValue::List(items) => items.iter().any(any_overridden),
        _ => false,
    }
}

#[test]
fn headless_node_instance_override_workflow() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("node_asset-project");
    let mut host = EditorHost::new();
    assert!(host
        .dispatch(
            EditorHostRequest::command("Acacia.Editor.Launcher.Launcher.CreateProject")
                .with_argument("path", project_dir.display().to_string().into()),
        )
        .is_success());
    host.set_component_manifest(headless_component_manifest(&project_dir));

    // Author a node_asset with a HeadlessEmitter (gain = 1.5) on its root.
    let node_asset_rel = "assets/node_assets/emitter.acacia";
    let node_asset_path = project_dir.join(node_asset_rel);
    std::fs::create_dir_all(node_asset_path.parent().unwrap()).unwrap();
    std::fs::write(&node_asset_path, EMITTER_PREFAB_TOML).unwrap();

    let root_id = host.service().snapshot().nodes[0].id.clone();
    let instantiated = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.NodeAssets.Instantiate")
            .with_argument("nodeAssetPath", node_asset_rel.into())
            .with_argument("parent", root_id.into()),
    );
    assert!(
        instantiated.is_success(),
        "instantiate failed: {instantiated:?}"
    );
    let instance_id = instantiated
        .value
        .as_ref()
        .and_then(EditorHostValue::as_str)
        .unwrap()
        .to_string();

    let component_type = object_value([
        ("stableId", "acacia.test.HeadlessEmitter".into()),
        ("displayName", "Headless Emitter".into()),
    ]);
    let inspect = |host: &mut EditorHost| {
        host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.Inspect")
                .with_argument("node", instance_id.clone().into()),
        )
    };

    // Fresh instance matches the node_asset: no overrides.
    let baseline = inspect(&mut host);
    assert!(baseline.is_success(), "inspect failed: {baseline:?}");
    assert!(
        !any_overridden(baseline.value.as_ref().unwrap()),
        "no overrides on a fresh instance"
    );

    // Overriding gain records a delta and flips isOverridden.
    let edit = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.SetValue")
            .with_argument("node", instance_id.clone().into())
            .with_argument("componentType", component_type.clone())
            .with_argument("path", "gain".into())
            .with_argument(
                "value",
                object_value([
                    ("kind", "Double".into()),
                    ("doubleValue", EditorHostValue::F64(0.5)),
                ]),
            ),
    );
    assert!(edit.is_success(), "set value failed: {edit:?}");
    assert!(
        any_overridden(inspect(&mut host).value.as_ref().unwrap()),
        "gain is overridden after editing the instance"
    );

    // Reverting clears the override.
    let reverted = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.RevertProperty")
            .with_argument("node", instance_id.clone().into())
            .with_argument("componentType", component_type)
            .with_argument("path", "gain".into()),
    );
    assert!(reverted.is_success(), "revert failed: {reverted:?}");
    assert!(
        !any_overridden(inspect(&mut host).value.as_ref().unwrap()),
        "override cleared after revert"
    );
}

fn headless_component_manifest(project_root: &std::path::Path) -> DescriptorManifest {
    let mut descriptor = ComponentDescriptor::new(
        DescriptorKey::new("acacia.test.HeadlessEmitter").unwrap(),
        "HeadlessEmitter",
        "Headless Emitter",
        ComponentCategory::Custom("test".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    let mut gain = FieldDescriptor::new("gain", "Gain", FieldType::F32);
    gain.default_value = Some(DescriptorValue::new(0.75));
    descriptor.fields.push(gain);
    // The real editor resolves the package-filtered builtin manifest for the
    // opened project (acacia-editor-shell startup_host.rs); build on top of it
    // so the components seeded by the default template resolve here too.
    let manifest = acacia_project::manifest::ProjectManifest::load(project_root)
        .expect("fixture project manifest must load");
    let packages = manifest
        .resolve_engine_packages()
        .expect("fixture project packages must resolve");
    let mut manifest = acacia_editor_manifest::build_builtin_manifest_for_packages(&packages);
    manifest.components.push(descriptor);
    manifest
}

fn string_object_field<'a>(value: &'a EditorHostValue, name: &str) -> &'a str {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected object");
    };
    fields
        .get(name)
        .and_then(EditorHostValue::as_str)
        .expect("expected string field")
}

fn list_f64_object_field(value: &EditorHostValue, name: &str) -> Vec<f64> {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected object");
    };
    let EditorHostValue::List(values) = fields.get(name).expect("expected list field") else {
        panic!("expected list field");
    };
    values
        .iter()
        .map(|value| match value {
            EditorHostValue::F64(value) => *value,
            EditorHostValue::I64(value) => *value as f64,
            EditorHostValue::U64(value) => *value as f64,
            _ => panic!("expected numeric value"),
        })
        .collect()
}

fn list_object_field<'a>(value: &'a EditorHostValue, name: &str) -> &'a [EditorHostValue] {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected object");
    };
    let EditorHostValue::List(values) = fields.get(name).expect("expected list field") else {
        panic!("expected list field");
    };
    values
}

fn string_list(value: &EditorHostValue) -> Vec<String> {
    let EditorHostValue::List(values) = value else {
        panic!("expected list");
    };
    values
        .iter()
        .map(|value| value.as_str().expect("expected string item").to_string())
        .collect()
}

fn string_list_object_field(value: &EditorHostValue, name: &str) -> Vec<String> {
    list_object_field(value, name)
        .iter()
        .map(|value| value.as_str().expect("expected string item").to_string())
        .collect()
}

fn bool_object_field(value: &EditorHostValue, name: &str) -> bool {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected object");
    };
    fields
        .get(name)
        .and_then(EditorHostValue::as_bool)
        .expect("expected bool field")
}

fn f64_object_field(value: &EditorHostValue, name: &str) -> f64 {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected object");
    };
    fields
        .get(name)
        .and_then(EditorHostValue::as_f64)
        .expect("expected number field")
}

fn object_value(
    entries: impl IntoIterator<Item = (&'static str, EditorHostValue)>,
) -> EditorHostValue {
    EditorHostValue::Object(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect::<BTreeMap<_, _>>(),
    )
}

fn f64_list<const N: usize>(values: [f64; N]) -> EditorHostValue {
    EditorHostValue::List(values.into_iter().map(EditorHostValue::F64).collect())
}
