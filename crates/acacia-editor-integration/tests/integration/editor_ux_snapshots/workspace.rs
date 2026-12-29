use super::*;

#[test]
fn empty_workspace_ux_contract_snapshot() {
    let mut host = SnapshotEditor::new();

    let snapshot = json!({
        "session": dispatch_json(
            &mut host,
            EditorHostRequest::new("Acacia.Editor.Session.Application.Summary"),
        ),
        "snapshot": dispatch_json(
            &mut host,
            EditorHostRequest::new("Acacia.Editor.Session.Snapshot"),
        ),
        "worldDocument": dispatch_json(
            &mut host,
            EditorHostRequest::new("Acacia.Editor.Session.WorldDocument.Current"),
        ),
        "selection": {
            "nodes": dispatch_json(
                &mut host,
                EditorHostRequest::new("Acacia.Editor.Session.Selection.Nodes"),
            ),
            "active": dispatch_json(
                &mut host,
                EditorHostRequest::new("Acacia.Editor.Session.Selection.Active"),
            ),
        },
        "consoleEntries": dispatch_json(
            &mut host,
            EditorHostRequest::new("Acacia.Editor.Session.Console.GetEntries"),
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
    // An open resolves the project to its canonical directory, which on macOS
    // is not the symlinked temp path; the snapshot redaction rewrites whatever
    // path is passed here, so it has to be the resolved one.
    let project_dir = temp.path().canonicalize().unwrap().join("ux-product-game");
    let mut host = test_host();
    create_project(&mut host, &project_dir);
    host.session.set_component_manifest(ux_component_manifest(&project_dir));

    let root_id = first_node_id(&mut host);
    let actor_id = dispatch_string(
        &mut host,
        EditorHostRequest::new("Acacia.Editor.Session.WorldNodes.CreateNode").with_argument(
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
        EditorHostRequest::new("Acacia.Editor.Session.Selection.Set").with_argument("node", actor_id.clone().into()),
    );
    dispatch_ok(
        &mut host,
        EditorHostRequest::new("Acacia.Editor.Session.Inspector.AttachComponent")
            .with_argument("node", actor_id.clone().into())
            .with_argument("componentType", ux_actor_type()),
    );
    dispatch_ok(
        &mut host,
        EditorHostRequest::new("Acacia.Editor.Session.Inspector.SetValue")
            .with_argument("node", actor_id.clone().into())
            .with_argument("componentType", ux_actor_type())
            .with_argument("path", "gain".into())
            .with_argument(
                "value",
                object_value([
                    ("kind", "Value".into()),
                    ("value", object_value([("float", EditorHostValue::F64(0.42))])),
                ]),
            ),
    );
    dispatch_ok(
        &mut host,
        EditorHostRequest::new("Acacia.Editor.Session.Assets.CreateFolder")
            .with_argument("parent", "".into())
            .with_argument("name", "dogfood".into()),
    );
    let material_id = dispatch_string(
        &mut host,
        EditorHostRequest::new("Acacia.Editor.Session.Assets.CreateMaterial")
            .with_argument("name", "dogfood_actor".into())
            .with_argument("baseColor", number_list([0.2, 0.4, 0.8, 1.0])),
    );
    dispatch_ok(
        &mut host,
        EditorHostRequest::new("Acacia.Editor.Session.Assets.SetLabels")
            .with_argument("id", material_id.into())
            .with_argument(
                "labels",
                EditorHostValue::List(vec!["dogfood".into(), "ui".into(), "dogfood".into()]),
            ),
    );
    let _ = dispatch_json(
        &mut host,
        EditorHostRequest::new("Acacia.Editor.Session.Console.Execute").with_argument("commandLine", "help".into()),
    );

    let snapshot = json!({
        "snapshot": dispatch_json(
            &mut host,
            EditorHostRequest::new("Acacia.Editor.Session.Snapshot"),
        ),
        "inspectSelected": dispatch_json(
            &mut host,
            EditorHostRequest::new("Acacia.Editor.Session.Inspector.Inspect")
                .with_argument("node", actor_id.into()),
        ),
        "assetsRoot": dispatch_json(
            &mut host,
            EditorHostRequest::new("Acacia.Editor.Session.Assets.GetAssets")
                .with_argument("folder", "".into()),
        ),
        "consoleCommands": dispatch_json(
            &mut host,
            EditorHostRequest::new("Acacia.Editor.Session.Console.GetCommands"),
        ),
    });

    let mut normalized = normalize_snapshot(snapshot, Some(&project_dir));
    let revision = normalized
        .pointer_mut("/inspectSelected/value/revision")
        .expect("inspect response must include revision");
    assert!(
        revision.as_u64().is_some_and(|rev| rev > 0),
        "inspect revision must be nonzero: {revision}"
    );
    *revision = Value::String("$REVISION".into());
    assert_ux_snapshot("populated_workspace_ux_contract_snapshot", normalized);
}
