use super::*;

#[test]
fn empty_workspace_ux_contract_snapshot() {
    let mut host = EditorHost::new();

    let snapshot = json!({
        "session": dispatch_json(
            &mut host,
            EditorHostRequest::value("Acacia.Editor.EditorApplication.Session"),
        ),
        "snapshot": dispatch_json(
            &mut host,
            EditorHostRequest::value("Acacia.Editor.Headless.Snapshot"),
        ),
        "worldDocument": dispatch_json(
            &mut host,
            EditorHostRequest::value("Acacia.Editor.World.WorldDocument.Current"),
        ),
        "selection": {
            "nodes": dispatch_json(
                &mut host,
                EditorHostRequest::value("Acacia.Editor.World.Selection.Nodes"),
            ),
            "active": dispatch_json(
                &mut host,
                EditorHostRequest::value("Acacia.Editor.World.Selection.Active"),
            ),
        },
        "consoleEntries": dispatch_json(
            &mut host,
            EditorHostRequest::value("Acacia.Editor.Diagnostics.EditorConsole.GetEntries"),
        ),
        "jobs": dispatch_json(
            &mut host,
            EditorHostRequest::value("Acacia.Editor.Service.Jobs.List"),
        ),
    });

    assert_ux_snapshot(
        "empty_workspace_ux_contract_snapshot",
        normalize_snapshot(snapshot, None),
    );
}

#[test]
fn populated_workspace_ux_contract_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("ux-product-game");
    let mut host = test_host(temp.path());
    create_project(&mut host, &project_dir);
    host.set_component_manifest(ux_component_manifest(&project_dir));

    let root_id = first_node_id(&mut host);
    let actor_id = dispatch_string(
        &mut host,
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object_value([
                ("name", "Editor Dogfood Actor".into()),
                ("parent", root_id.into()),
                ("dimension", "3d".into()),
                (
                    "transform",
                    object_value([
                        ("position", number_list([1.0, 2.0, 3.0])),
                        ("rotation", number_list([0.0, 0.0, 0.0, 1.0])),
                        ("scale", number_list([1.0, 1.0, 1.0])),
                    ]),
                ),
            ]),
        ),
    );
    dispatch_ok(
        &mut host,
        EditorHostRequest::command("Acacia.Editor.World.Selection.Set")
            .with_argument("node", actor_id.clone().into()),
    );
    dispatch_ok(
        &mut host,
        EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.AttachComponent")
            .with_argument("node", actor_id.clone().into())
            .with_argument("componentType", ux_actor_type()),
    );
    dispatch_ok(
        &mut host,
        EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.SetValue")
            .with_argument("node", actor_id.clone().into())
            .with_argument("componentType", ux_actor_type())
            .with_argument("path", "gain".into())
            .with_argument(
                "value",
                object_value([
                    ("kind", "Double".into()),
                    ("doubleValue", EditorHostValue::F64(0.42)),
                ]),
            ),
    );
    dispatch_ok(
        &mut host,
        EditorHostRequest::command("Acacia.Editor.Assets.EditorAssets.CreateFolder")
            .with_argument("parent", "".into())
            .with_argument("name", "dogfood".into()),
    );
    let material_id = dispatch_string(
        &mut host,
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.CreateMaterial")
            .with_argument("name", "dogfood_actor".into())
            .with_argument("baseColor", number_list([0.2, 0.4, 0.8, 1.0])),
    );
    dispatch_ok(
        &mut host,
        EditorHostRequest::command("Acacia.Editor.Assets.EditorAssets.SetLabels")
            .with_argument("id", material_id.into())
            .with_argument(
                "labels",
                EditorHostValue::List(vec!["dogfood".into(), "ui".into(), "dogfood".into()]),
            ),
    );
    let _ = dispatch_json(
        &mut host,
        EditorHostRequest::value("Acacia.Editor.Diagnostics.EditorConsole.Execute")
            .with_argument("commandLine", "help".into()),
    );

    let snapshot = json!({
        "snapshot": dispatch_json(
            &mut host,
            EditorHostRequest::value("Acacia.Editor.Headless.Snapshot"),
        ),
        "inspectSelected": dispatch_json(
            &mut host,
            EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.Inspect")
                .with_argument("node", actor_id.into()),
        ),
        "assetsRoot": dispatch_json(
            &mut host,
            EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.GetAssets")
                .with_argument("folder", "".into()),
        ),
        "consoleCommands": dispatch_json(
            &mut host,
            EditorHostRequest::value("Acacia.Editor.Diagnostics.EditorConsole.GetCommands"),
        ),
    });

    assert_ux_snapshot(
        "populated_workspace_ux_contract_snapshot",
        normalize_snapshot(snapshot, Some(&project_dir)),
    );
}
