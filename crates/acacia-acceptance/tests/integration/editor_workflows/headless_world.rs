use super::*;

#[test]
fn headless_host_world_asset_and_console_routes_workflow() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("headless-project");
    let mut host = EditorFixture::new();

    let created = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Launcher.Launcher.CreateProject")
            .with_argument("path", project_dir.display().to_string().into()),
    );
    assert!(created.is_success());
    host.session
        .set_component_manifest(headless_component_manifest(&project_dir));

    let root_id = host.session.snapshot().nodes[0].id.clone();
    let created_child = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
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
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.GetChildren")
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
    assert_eq!(child_names, ["Camera", "Directional Light", "Headless Child"]);

    let transform = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.GetTransform3D")
            .with_argument("node", child_id.clone().into()),
    );
    assert_eq!(
        list_f64_object_field(transform.value.as_ref().unwrap(), "position"),
        vec![1.0, 2.0, 3.0]
    );

    let edited = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.SetTransform3D")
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
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.SetEnabled")
            .with_argument("node", child_id.clone().into())
            .with_argument("enabled", false.into()),
    );
    assert!(deactivated.is_success());
    let child_node = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.World.WorldNodes.GetNode").with_argument("node", child_id.clone().into()),
    );
    assert!(!bool_object_field(child_node.value.as_ref().unwrap(), "isActive"));

    let component_type = object_value([
        ("stableId", "acacia.test.HeadlessEmitter".into()),
        ("displayName", "Headless Emitter".into()),
    ]);
    let attached = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.AttachComponent")
            .with_argument("node", child_id.clone().into())
            .with_argument("componentType", component_type.clone()),
    );
    assert!(attached.is_success());
    let inspector_edit = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.SetValue")
            .with_argument("node", child_id.clone().into())
            .with_argument("componentType", component_type.clone())
            .with_argument("path", "gain".into())
            .with_argument(
                "value",
                object_value([
                    ("kind", "Value".into()),
                    ("value", object_value([("float", EditorHostValue::F64(0.5))])),
                ]),
            ),
    );
    assert!(inspector_edit.is_success());
    let inspector_value = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.GetValue")
            .with_argument("node", child_id.clone().into())
            .with_argument("componentType", component_type)
            .with_argument("path", "gain".into()),
    );
    let EditorHostValue::Object(fields) = inspector_value.value.as_ref().unwrap() else {
        panic!("expected PropertyValue object");
    };
    assert_eq!(f64_object_field(&fields["value"], "float"), 0.5);

    let folder = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Assets.EditorAssets.CreateFolder")
            .with_argument("parent", "".into())
            .with_argument("name", "headless".into()),
    );
    assert!(folder.is_success());
    assert!(project_dir.join("assets/headless").is_dir());

    let folders = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Assets.EditorAssets.GetFolders").with_argument("path", "".into()),
    );
    let EditorHostValue::List(folders) = folders.value.unwrap() else {
        panic!("expected folder list");
    };
    assert!(
        folders
            .iter()
            .any(|folder| string_object_field(folder, "path") == "headless")
    );

    let snapshot = host.dispatch(EditorHostRequest::new("Acacia.Editor.Headless.Snapshot"));
    assert!(snapshot.is_success());
    assert_eq!(
        string_object_field(snapshot.value.as_ref().unwrap(), "projectName"),
        "headless-project"
    );

    let commands = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Diagnostics.EditorConsole.GetCommands",
    ));
    let EditorHostValue::List(commands) = commands.value.unwrap() else {
        panic!("expected console command list");
    };
    assert!(
        commands
            .iter()
            .any(|command| string_object_field(command, "id") == "clear")
    );

    let help = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Diagnostics.EditorConsole.Execute")
            .with_argument("commandLine", "help".into()),
    );
    assert!(bool_object_field(help.value.as_ref().unwrap(), "success"));

    let clear_on_play = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Diagnostics.EditorConsole.SetClearOnPlay")
            .with_argument("enabled", true.into()),
    );
    assert!(clear_on_play.is_success());
    let enter_play = host.dispatch(EditorHostRequest::new("Acacia.Editor.EditorApplication.EnterPlayMode"));
    let error = enter_play.error.expect("headless play requires a backend");
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert_eq!(error.message, "No play backend is installed.");
    let entries = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Diagnostics.EditorConsole.GetEntries",
    ));
    assert!(matches!(
        entries.value.as_ref().unwrap(),
        EditorHostValue::List(entries) if !entries.is_empty()
    ));

    let saved = host.dispatch(EditorHostRequest::new("Acacia.Editor.EditorApplication.SaveAll"));
    assert!(saved.is_success());
    let (reopened, _) = EditorSession::open_project(&project_dir, None).unwrap();
    let reopened_snapshot = reopened.snapshot();
    let persisted = reopened_snapshot.nodes.iter().find(|node| node.id == child_id).unwrap();
    assert_eq!(persisted.name, "Headless Child");
    assert_eq!(persisted.position, [4.0, 5.0, 6.0]);
    assert!(!persisted.active);
    let gain = persisted
        .components
        .get("HeadlessEmitter")
        .and_then(acacia_binary::Value::as_table)
        .and_then(|table| table.get("gain"))
        .and_then(acacia_binary::Value::as_float)
        .unwrap();
    assert_eq!(gain, 0.5);
}

pub(super) fn emitter_prefab_toml() -> String {
    format!(
        r#"
[node_file]
id = "11111111-1111-1111-1111-111111111111"
name = "emitter"
format_version = {node_format}

[[node]]
id = "22222222-2222-2222-2222-222222222222"
name = "EmitterRoot"
dimension = "general"

[node.components.HeadlessEmitter]
gain = 1.5
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    )
}
