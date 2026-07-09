use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension,
    DescriptorKey, DescriptorRef, DescriptorValue, FieldDescriptor, FieldType,
};
use acacia_editor::{
    host::{
        EditorHost, EditorHostRequest, EditorHostValue, EDITOR_PROTOCOL_VERSION,
        EDITOR_ROUTE_SCHEMA_VERSION,
    },
    play::{PlayError, PlayModeBackend, PlayStepResult},
    protocol::{
        dispatch_session_line, record_session_line, replay_session_log, response_to_json,
        SessionReplayLog, SessionReplayOptions,
    },
    recent::LauncherService,
    service::EditorService,
};
use serde_json::{json, Value};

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

    insta::assert_json_snapshot!(normalize_snapshot(snapshot, None));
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
    let ui_document_path = dispatch_string(
        &mut host,
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.CreateUIDocument")
            .with_argument("name", "hud".into()),
    );
    let _ = dispatch_json(
        &mut host,
        EditorHostRequest::value("Acacia.Editor.Diagnostics.EditorConsole.Execute")
            .with_argument("commandLine", "help".into()),
    );

    let snapshot = json!({
        "createdUiDocument": ui_document_path,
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

    insta::assert_json_snapshot!(normalize_snapshot(snapshot, Some(&project_dir)));
}

#[test]
fn route_and_error_ux_contract_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("ux-error-game");
    let mut host = test_host(temp.path());
    create_project(&mut host, &project_dir);
    host.set_component_manifest(ux_component_manifest(&project_dir));

    let general_id = dispatch_string(
        &mut host,
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object_value([("name", "Rules".into()), ("dimension", "general".into())]),
        ),
    );

    let route_descriptors: Vec<Value> = [
        "Acacia.Editor.Headless.Snapshot",
        "Acacia.Editor.World.WorldNodes.CreateNode",
        "Acacia.Editor.World.WorldNodes.SetTransform3D",
        "Acacia.Editor.Inspection.Inspector.Inspect",
        "Acacia.Editor.Inspection.Inspector.AttachComponent",
        "Acacia.Editor.Inspection.Inspector.SetValue",
        "Acacia.Editor.Assets.EditorAssets.CreateMaterial",
        "Acacia.Editor.Assets.EditorAssets.CreateUIDocument",
        "Acacia.Editor.Diagnostics.EditorConsole.Execute",
        "Acacia.Editor.EditorApplication.RenderFrame",
    ]
    .into_iter()
    .map(|route| {
        dispatch_json(
            &mut host,
            EditorHostRequest::value("Acacia.Editor.Headless.DescribeRoute")
                .with_argument("route", route.into()),
        )
    })
    .collect();

    let errors = json!([
        {
            "case": "unknown route",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::value("Acacia.Editor.Nope.DoesNotExist"),
            ),
        },
        {
            "case": "missing route descriptor",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::value("Acacia.Editor.Headless.DescribeRoute")
                    .with_argument("route", "Acacia.Editor.Nope.DoesNotExist".into()),
            ),
        },
        {
            "case": "general node cannot carry a transform",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode")
                    .with_argument(
                        "options",
                        object_value([
                            ("name", "Bad General".into()),
                            ("dimension", "general".into()),
                            (
                                "transform",
                                object_value([
                                    ("position", number_list([0.0, 0.0, 0.0])),
                                    ("rotation", number_list([0.0, 0.0, 0.0, 1.0])),
                                    ("scale", number_list([1.0, 1.0, 1.0])),
                                ]),
                            ),
                        ]),
                    ),
            ),
        },
        {
            "case": "dimension blocked component attach",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.AttachComponent")
                    .with_argument("node", general_id.into())
                    .with_argument("componentType", spatial_only_type()),
            ),
        },
        {
            "case": "missing node transform",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::value("Acacia.Editor.World.WorldNodes.GetTransform3D")
                    .with_argument("node", "99999999-9999-9999-9999-999999999999".into()),
            ),
        },
    ]);

    let snapshot = json!({
        "routes": route_descriptors,
        "errors": errors,
    });
    insta::assert_json_snapshot!(normalize_snapshot(snapshot, Some(&project_dir)));
}

#[test]
fn route_schema_and_session_replay_ux_contract_snapshot() {
    let mut schema_host = EditorHost::new();
    let route_response = dispatch_json(
        &mut schema_host,
        EditorHostRequest::value("Acacia.Editor.Headless.DescribeRoutes"),
    );
    let routes = route_schema_inventory(&route_response);

    let mut record_host = EditorHost::new();
    let mut log = SessionReplayLog::new();
    let requests = [
        json!({
            "api": "Acacia.Editor.Diagnostics.EditorConsole.Execute",
            "arguments": { "commandLine": "help" },
        })
        .to_string(),
        json!({
            "api": "Acacia.Editor.Diagnostics.EditorConsole.GetEntries",
            "arguments": { "filter": { "minimumLevel": "Info" } },
        })
        .to_string(),
        json!({
            "api": "Acacia.Editor.Diagnostics.EditorConsole.Execute",
            "arguments": { "commandLine": "unknown-command" },
        })
        .to_string(),
        json!({
            "api": "Acacia.Editor.Diagnostics.EditorConsole.GetEntries",
            "arguments": { "filter": { "minimumLevel": "Warn" } },
        })
        .to_string(),
        json!({
            "api": "Acacia.Editor.Headless.DescribeRoute",
            "arguments": { "route": "Acacia.Editor.Headless.Snapshot" },
        })
        .to_string(),
        json!({
            "api": "Acacia.Editor.Headless.DescribeRoute",
            "arguments": { "route": "Acacia.Editor.EditorApplication.SendInput" },
        })
        .to_string(),
        json!({
            "api": "Acacia.Editor.EditorApplication.SendPointer",
            "arguments": { "x": 16.0 },
        })
        .to_string(),
    ];
    let recorded = requests
        .iter()
        .enumerate()
        .map(|(step, request)| {
            let outcome = record_session_line(&mut record_host, request, step as u64, &mut log);
            serde_json::from_str::<Value>(&outcome.json).unwrap()
        })
        .collect::<Vec<_>>();

    let encoded = log.to_json_lines().unwrap();
    let decoded = SessionReplayLog::from_json_lines(&encoded).unwrap();
    let replay_report = replay_session_log(
        &mut EditorHost::new(),
        &decoded,
        &SessionReplayOptions::default(),
    )
    .unwrap();

    let snapshot = json!({
        "protocolVersion": EDITOR_PROTOCOL_VERSION,
        "routeSchemaVersion": EDITOR_ROUTE_SCHEMA_VERSION,
        "supportedRouteCount": EditorHost::supported_routes().len(),
        "describedRouteCount": routes.len(),
        "routes": routes,
        "replay": {
            "formatVersion": decoded.format_version,
            "protocolVersion": decoded.protocol_version,
            "routeSchemaVersion": decoded.route_schema_version,
            "entryCount": decoded.entries.len(),
            "requestApis": decoded.entries.iter().map(|entry| {
                serde_json::from_str::<Value>(&entry.request).unwrap()["api"].clone()
            }).collect::<Vec<_>>(),
            "recordedResponses": recorded,
            "replayedSteps": replay_report.replayed_steps,
            "mismatchCount": replay_report.mismatches.len(),
        },
    });

    insta::assert_json_snapshot!(normalize_snapshot(snapshot, None));
}

#[test]
fn ui_document_style_route_validation_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("ux-ui-document-game");
    let mut host = test_host(temp.path());
    create_project(&mut host, &project_dir);

    let document_path = dispatch_string(
        &mut host,
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.CreateUIDocument")
            .with_argument("name", "hud".into()),
    );
    let document_file = project_dir.join(&document_path);
    let stylesheet_file = document_file.parent().unwrap().join("theme.css");
    std::fs::write(
        &stylesheet_file,
        "#panel-root {\n  padding: 10px;\n  color: white;\n}\n",
    )
    .unwrap();
    let markup = std::fs::read_to_string(&document_file).unwrap().replace(
        "<head>",
        "<head>\n<link rel=\"stylesheet\" href=\"theme.css\" />",
    );
    std::fs::write(&document_file, markup).unwrap();
    dispatch_ok(&mut host, refresh_scan_only_request());
    let asset_id = asset_id_for_path(&host, &document_path);

    let stylesheet_edit = dispatch_json(
        &mut host,
        EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetStylesheetField")
            .with_argument("asset", asset_id.clone().into())
            .with_argument("href", "theme.css".into())
            .with_argument("field", "decl:0:1".into())
            .with_argument("value", "#fff".into()),
    );
    assert!(
        stylesheet_edit["error"].is_null(),
        "linked stylesheet edit failed: {stylesheet_edit:?}"
    );
    let style_property_edit = dispatch_json(
        &mut host,
        EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetStyleProperty")
            .with_argument("asset", asset_id.clone().into())
            .with_argument("element", "panel-root".into())
            .with_argument("property", "padding".into())
            .with_argument("value", "20px".into()),
    );
    assert!(
        style_property_edit["error"].is_null(),
        "style property edit failed: {style_property_edit:?}"
    );

    let css_after_edits = std::fs::read_to_string(&stylesheet_file).unwrap();
    let undo_label = dispatch_json(
        &mut host,
        EditorHostRequest::value("Acacia.Editor.Undo.EditorUndo.NextUndoLabel"),
    );
    let undo = dispatch_json(
        &mut host,
        EditorHostRequest::command("Acacia.Editor.Undo.EditorUndo.Undo"),
    );
    assert!(undo["error"].is_null(), "undo failed: {undo:?}");
    let css_after_undo = std::fs::read_to_string(&stylesheet_file).unwrap();
    let redo = dispatch_json(
        &mut host,
        EditorHostRequest::command("Acacia.Editor.Undo.EditorUndo.Redo"),
    );
    assert!(redo["error"].is_null(), "redo failed: {redo:?}");
    let css_after_redo = std::fs::read_to_string(&stylesheet_file).unwrap();

    let invalid_requests = json!([
        {
            "case": "non-local stylesheet href",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetStylesheetField")
                    .with_argument("asset", asset_id.clone().into())
                    .with_argument("href", "https://example.test/theme.css".into())
                    .with_argument("field", "decl:0:0".into())
                    .with_argument("value", "red".into()),
            ),
        },
        {
            "case": "unsupported stylesheet field",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetStylesheetField")
                    .with_argument("asset", asset_id.clone().into())
                    .with_argument("href", "theme.css".into())
                    .with_argument("field", "unknown:0".into())
                    .with_argument("value", "red".into()),
            ),
        },
        {
            "case": "missing style element",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetStyleProperty")
                    .with_argument("asset", asset_id.clone().into())
                    .with_argument("element", "missing-panel".into())
                    .with_argument("property", "padding".into())
                    .with_argument("value", "12px".into()),
            ),
        },
        {
            "case": "invalid property name",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetStyleProperty")
                    .with_argument("asset", asset_id.clone().into())
                    .with_argument("element", "panel-root".into())
                    .with_argument("property", "-bad".into())
                    .with_argument("value", "red".into()),
            ),
        },
    ]);

    let snapshot = json!({
        "createdUiDocument": document_path,
        "describedRoutes": [
            dispatch_json(
                &mut host,
                EditorHostRequest::value("Acacia.Editor.Headless.DescribeRoute")
                    .with_argument("route", "Acacia.Editor.UI.UIDocuments.SetStylesheetField".into()),
            ),
            dispatch_json(
                &mut host,
                EditorHostRequest::value("Acacia.Editor.Headless.DescribeRoute")
                    .with_argument("route", "Acacia.Editor.UI.UIDocuments.SetStyleProperty".into()),
            ),
        ],
        "successfulEdits": {
            "stylesheet": stylesheet_edit,
            "styleProperty": style_property_edit,
            "cssAfterEdits": css_after_edits,
        },
        "undoRedo": {
            "nextUndoLabel": undo_label,
            "undo": undo,
            "cssAfterUndo": css_after_undo,
            "redo": redo,
            "cssAfterRedo": css_after_redo,
        },
        "invalidRequests": invalid_requests,
    });

    insta::assert_json_snapshot!(normalize_snapshot(snapshot, Some(&project_dir)));
}

#[test]
fn hierarchy_semantics_ux_contract_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("ux-hierarchy-semantics-game");
    let mut host = test_host(temp.path());
    create_project(&mut host, &project_dir);

    let general_id = dispatch_string(
        &mut host,
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object_value([
                ("name", "Rules Root".into()),
                ("dimension", "general".into()),
            ]),
        ),
    );
    dispatch_ok(
        &mut host,
        EditorHostRequest::command("Acacia.Editor.World.Selection.Set")
            .with_argument("node", general_id.clone().into()),
    );

    let snapshot_response = dispatch_json(
        &mut host,
        EditorHostRequest::value("Acacia.Editor.Headless.Snapshot"),
    );
    let snapshot_value = &snapshot_response["value"];
    let inspector_fields = snapshot_value["inspectorFields"]
        .as_array()
        .expect("snapshot inspectorFields");
    let groups = inspector_fields
        .iter()
        .filter_map(|field| field["group"].as_str())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let transform_fields = inspector_fields
        .iter()
        .filter(|field| {
            field["group"]
                .as_str()
                .is_some_and(|group| group.starts_with("Transform"))
        })
        .map(|field| {
            json!({
                "group": field["group"],
                "name": field["name"],
                "editorKind": field["editorKind"],
            })
        })
        .collect::<Vec<_>>();

    let node_entry = snapshot_value["nodes"]
        .as_array()
        .expect("snapshot nodes")
        .iter()
        .find(|node| node["node"].as_str() == Some(general_id.as_str()))
        .expect("created general node");
    let get_transform_2d = dispatch_json(
        &mut host,
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.GetTransform2D")
            .with_argument("node", general_id.clone().into()),
    );
    let get_transform_3d = dispatch_json(
        &mut host,
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.GetTransform3D")
            .with_argument("node", general_id.into()),
    );

    let snapshot = json!({
        "selected": {
            "node": snapshot_value["selectedNodeId"],
            "name": snapshot_value["selectedNodeName"],
            "position": snapshot_value["selectedNodePosition"],
            "rotation": snapshot_value["selectedNodeRotation"],
            "scale": snapshot_value["selectedNodeScale"],
        },
        "nodeEntry": node_entry,
        "inspectorGroups": groups,
        "transformFields": transform_fields,
        "getTransform2D": get_transform_2d,
        "getTransform3D": get_transform_3d,
    });

    insta::assert_json_snapshot!(normalize_snapshot(snapshot, Some(&project_dir)));
}

#[test]
fn ui_document_structure_authoring_routes_ux_contract_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("ux-ui-document-structure-game");
    let mut host = test_host(temp.path());
    create_project(&mut host, &project_dir);

    let document_path = dispatch_string(
        &mut host,
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.CreateUIDocument")
            .with_argument("name", "hud".into()),
    );
    let asset_id = asset_id_for_path(&host, &document_path);
    let inserted = dispatch_json(
        &mut host,
        EditorHostRequest::value("Acacia.Editor.UI.UIDocuments.InsertElementTemplate")
            .with_argument("asset", asset_id.clone().into())
            .with_argument("parent", "panel-root".into())
            .with_argument("template", "button".into()),
    );
    dispatch_ok(
        &mut host,
        EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetElementField")
            .with_argument("asset", asset_id.clone().into())
            .with_argument("element", "button-2".into())
            .with_argument("field", "text".into())
            .with_argument("value", "Open Inventory".into()),
    );
    dispatch_ok(
        &mut host,
        EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetStyleProperty")
            .with_argument("asset", asset_id.into())
            .with_argument("element", "button-2".into())
            .with_argument("property", "width".into())
            .with_argument("value", "144px".into()),
    );
    let edited_markup = std::fs::read_to_string(project_dir.join(&document_path)).unwrap();

    let imported_path = "assets/ui/imported.html";
    let imported_file = project_dir.join(imported_path);
    std::fs::create_dir_all(imported_file.parent().unwrap()).unwrap();
    std::fs::write(
        &imported_file,
        "<!doctype html>\n<html><head><style>#play { background-image: url(\"play.png\"); }</style></head><body><div id=\"play\"><span>Play</span></div></body></html>\n",
    )
    .unwrap();
    dispatch_ok(&mut host, refresh_scan_only_request());
    let imported_id = asset_id_for_path(&host, imported_path);
    let prepared = dispatch_json(
        &mut host,
        EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.PrepareAuthoringIds")
            .with_argument("asset", imported_id.into()),
    );
    let prepared_markup = std::fs::read_to_string(&imported_file).unwrap();

    let snapshot = json!({
        "createdUiDocument": document_path,
        "insertedTemplate": inserted,
        "editedMarkupEvidence": {
            "button2Lines": lines_matching(&edited_markup, &["button-2", "#button-2", "width: 144px"]),
            "hasEditedText": edited_markup.contains(">Open Inventory</button>"),
            "hasCssWidth": edited_markup.contains("width: 144px;"),
            "hasAuthoredClass": edited_markup.contains("class=\"acacia-ui-button\""),
        },
        "preparedImportedDocument": {
            "response": prepared,
            "hasPlayId": prepared_markup.contains("id=\"play\" data-acacia-id=\"play\""),
            "hasSpanId": prepared_markup.contains("<span data-acacia-id=\"span\">Play</span>"),
            "keepsRelativeUrl": prepared_markup.contains("url(\"play.png\")"),
        },
    });

    insta::assert_json_snapshot!(normalize_snapshot(snapshot, Some(&project_dir)));
}

#[test]
fn input_route_validation_snapshot() {
    let mut host = EditorHost::new();
    let route_descriptors = json!([
        dispatch_json(
            &mut host,
            EditorHostRequest::value("Acacia.Editor.Headless.DescribeRoute")
                .with_argument("route", "Acacia.Editor.EditorApplication.SendInput".into()),
        ),
        dispatch_json(
            &mut host,
            EditorHostRequest::value("Acacia.Editor.Headless.DescribeRoute").with_argument(
                "route",
                "Acacia.Editor.EditorApplication.SendPointer".into()
            ),
        ),
    ]);
    let no_backend = json!([
        {
            "case": "keyboard input without backend",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::command("Acacia.Editor.EditorApplication.SendInput")
                    .with_argument("keys", "ArrowLeft".into()),
            ),
        },
        {
            "case": "pointer without backend",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::command("Acacia.Editor.EditorApplication.SendPointer")
                    .with_argument("x", EditorHostValue::F64(10.0))
                    .with_argument("y", EditorHostValue::F64(20.0)),
            ),
        },
        {
            "case": "pointer missing coordinate",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::command("Acacia.Editor.EditorApplication.SendPointer")
                    .with_argument("x", EditorHostValue::F64(10.0)),
            ),
        },
        {
            "case": "pointer malformed button list",
            "response": dispatch_json(
                &mut host,
                EditorHostRequest::command("Acacia.Editor.EditorApplication.SendPointer")
                    .with_argument("x", EditorHostValue::F64(10.0))
                    .with_argument("y", EditorHostValue::F64(20.0))
                    .with_argument(
                        "buttons",
                        EditorHostValue::List(vec!["LeftButton".into(), EditorHostValue::I64(1)]),
                    ),
            ),
        },
    ]);

    let mut backend_host = EditorHost::new();
    backend_host.set_play_backend(Box::new(SnapshotInputBackend));
    let with_backend = json!([
        {
            "case": "keyboard input list accepted",
            "response": dispatch_json(
                &mut backend_host,
                EditorHostRequest::command("Acacia.Editor.EditorApplication.SendInput")
                    .with_argument(
                        "keys",
                        EditorHostValue::List(vec!["ArrowLeft".into(), "Space".into()]),
                    ),
            ),
        },
        {
            "case": "keyboard input release accepted",
            "response": dispatch_json(
                &mut backend_host,
                EditorHostRequest::command("Acacia.Editor.EditorApplication.SendInput"),
            ),
        },
        {
            "case": "keyboard malformed key list",
            "response": dispatch_json(
                &mut backend_host,
                EditorHostRequest::command("Acacia.Editor.EditorApplication.SendInput")
                    .with_argument(
                        "keys",
                        EditorHostValue::List(vec!["ArrowLeft".into(), EditorHostValue::I64(1)]),
                    ),
            ),
        },
        {
            "case": "keyboard malformed scalar",
            "response": dispatch_json(
                &mut backend_host,
                EditorHostRequest::command("Acacia.Editor.EditorApplication.SendInput")
                    .with_argument("keys", EditorHostValue::I64(1)),
            ),
        },
        {
            "case": "pointer input accepted",
            "response": dispatch_json(
                &mut backend_host,
                EditorHostRequest::command("Acacia.Editor.EditorApplication.SendPointer")
                    .with_argument("x", EditorHostValue::F64(12.5))
                    .with_argument("y", EditorHostValue::F64(42.0))
                    .with_argument("buttons", "LeftButton".into()),
            ),
        },
    ]);

    let snapshot = json!({
        "routes": route_descriptors,
        "noBackend": no_backend,
        "withBackend": with_backend,
    });

    insta::assert_json_snapshot!(normalize_snapshot(snapshot, None));
}

#[test]
fn validation_failure_ux_contract_snapshot() {
    let mut host = EditorHost::new();
    let malformed_session_line = dispatch_session_line(&mut host, "not json").json;

    let mut schema_log = SessionReplayLog::new();
    schema_log.route_schema_version += 1;
    let schema_replay_error = replay_session_log(
        &mut EditorHost::new(),
        &schema_log,
        &SessionReplayOptions::default(),
    )
    .unwrap_err();

    let mut mismatch_log = SessionReplayLog::new();
    mismatch_log.push(
        0,
        r#"{"api":"Acacia.Editor.Headless.Snapshot"}"#,
        r#"{"value":"tampered","error":null,"message":"","refreshHints":[]}"#,
    );
    let mismatch_report = replay_session_log(
        &mut EditorHost::new(),
        &mismatch_log,
        &SessionReplayOptions {
            strict_responses: false,
            ..SessionReplayOptions::default()
        },
    )
    .unwrap();

    let snapshot = json!({
        "malformedSessionLine": serde_json::from_str::<Value>(&malformed_session_line).unwrap(),
        "replaySchemaError": schema_replay_error,
        "nonStrictReplayMismatch": {
            "replayedSteps": mismatch_report.replayed_steps,
            "mismatchCount": mismatch_report.mismatches.len(),
            "firstMismatch": mismatch_report.mismatches.first().map(|mismatch| json!({
                "step": mismatch.step,
                "request": mismatch.request,
                "expected": serde_json::from_str::<Value>(&mismatch.expected).unwrap(),
                "actual": serde_json::from_str::<Value>(&mismatch.actual).unwrap(),
            })),
        },
        "localUiUnavailableContracts": {
            "linuxKde": [
                "no DISPLAY or WAYLAND_DISPLAY in this session",
                "no XDG_RUNTIME_DIR for the user session bus",
                "expected KDE/Plasma for strict UI validation",
            ],
            "macOS": [
                "SSH_CONNECTION is set and logged-in macOS GUI session is not visible",
                "HOME is not set for the macOS GUI user",
                "TMPDIR is not set for the macOS GUI user",
                "AppKit-style GUI session is not visible",
            ],
        },
    });

    insta::assert_json_snapshot!(normalize_snapshot(snapshot, None));
}

fn test_host(root: &Path) -> EditorHost {
    let mut host = EditorHost::with_parts(
        EditorService::new(),
        LauncherService::with_recents_path(root.join("recents.toml")),
    );
    // Mirror the shell's startup wiring (acacia-editor-shell startup_host.rs):
    // validation and the inspector consult the package-filtered builtin
    // manifest, so the fixture must resolve component descriptors the same way
    // the real editor does or seeded components phantom-warn as undescribed.
    host.set_component_manifest_resolver(resolve_component_manifest_for_project);
    host.set_component_manifest(acacia_editor_manifest::build_builtin_manifest());
    host
}

fn resolve_component_manifest_for_project(
    project_root: &Path,
) -> Result<acacia_api_desc::DescriptorManifest, String> {
    let manifest = acacia_project::manifest::ProjectManifest::load(project_root)
        .map_err(|err| err.to_string())?;
    let packages = manifest
        .resolve_engine_packages()
        .map_err(|err| err.to_string())?;
    Ok(acacia_editor_manifest::build_builtin_manifest_for_packages(
        &packages,
    ))
}

fn create_project(host: &mut EditorHost, project_dir: &Path) {
    dispatch_ok(
        host,
        EditorHostRequest::command("Acacia.Editor.Launcher.Launcher.CreateProject")
            .with_argument("path", project_dir.display().to_string().into()),
    );
}

fn first_node_id(host: &mut EditorHost) -> String {
    let response = host.dispatch(EditorHostRequest::value("Acacia.Editor.Headless.Snapshot"));
    let value = response.value.expect("snapshot response value");
    let EditorHostValue::Object(snapshot) = value else {
        panic!("snapshot must be an object");
    };
    let Some(EditorHostValue::List(nodes)) = snapshot.get("nodes") else {
        panic!("snapshot must include nodes");
    };
    let Some(EditorHostValue::Object(node)) = nodes.first() else {
        panic!("snapshot must include a root node");
    };
    node.get("node")
        .and_then(EditorHostValue::as_str)
        .expect("node id")
        .to_string()
}

fn asset_id_for_path(host: &EditorHost, path: &str) -> String {
    host.service()
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap_or_else(|| panic!("expected asset at {path}"))
        .id
        .clone()
}

#[derive(Debug)]
struct SnapshotInputBackend;

impl PlayModeBackend for SnapshotInputBackend {
    fn set_viewport_size(&mut self, _width: u32, _height: u32) -> Result<(), PlayError> {
        Ok(())
    }

    fn enter(
        &mut self,
        _node_file: &acacia_node::NodeFile,
        _project_root: &Path,
    ) -> Result<PlayStepResult, PlayError> {
        Err(PlayError::NotActive)
    }

    fn step(&mut self, _frames: u32) -> Result<PlayStepResult, PlayError> {
        Err(PlayError::NotActive)
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        Ok(())
    }

    fn snapshot(&self) -> Result<acacia_node::NodeFile, PlayError> {
        Err(PlayError::NotActive)
    }

    fn send_input(&mut self, _keys: &[String]) -> Result<(), PlayError> {
        Ok(())
    }

    fn send_pointer(&mut self, _x: f32, _y: f32, _buttons: &[String]) -> Result<(), PlayError> {
        Ok(())
    }

    fn is_active(&self) -> bool {
        false
    }

    fn scripts_loaded(&self) -> bool {
        false
    }
}

fn dispatch_json(host: &mut EditorHost, request: EditorHostRequest) -> Value {
    response_to_json(host.dispatch(request))
}

fn dispatch_ok(host: &mut EditorHost, request: EditorHostRequest) {
    let response = host.dispatch(request);
    assert!(
        response.is_success(),
        "editor host request failed: {response:?}"
    );
}

fn dispatch_string(host: &mut EditorHost, request: EditorHostRequest) -> String {
    let response = host.dispatch(request);
    assert!(
        response.is_success(),
        "editor host request failed: {response:?}"
    );
    response
        .value
        .and_then(|value| value.as_str().map(str::to_string))
        .expect("expected string response value")
}

fn refresh_scan_only_request() -> EditorHostRequest {
    EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.Refresh")
        .with_argument("options", object_value([("mode", "ScanOnly".into())]))
}

fn route_schema_inventory(response: &Value) -> Vec<Value> {
    response["value"]
        .as_array()
        .expect("DescribeRoutes must return a route list")
        .iter()
        .map(|descriptor| {
            json!({
                "routeId": descriptor["routeId"],
                "protocolVersion": descriptor["protocolVersion"],
                "schemaVersion": descriptor["schemaVersion"],
                "kind": descriptor["kind"],
                "arguments": descriptor["request"]["arguments"]
                    .as_array()
                    .expect("route request arguments must be a list")
                    .iter()
                    .map(|arg| json!({
                        "name": arg["name"],
                        "type": arg["type"],
                        "required": arg["required"],
                    }))
                    .collect::<Vec<_>>(),
                "returns": descriptor["response"]["value"],
            })
        })
        .collect()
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

fn number_list<const N: usize>(values: [f64; N]) -> EditorHostValue {
    EditorHostValue::List(values.into_iter().map(EditorHostValue::F64).collect())
}

fn lines_matching(markup: &str, needles: &[&str]) -> Vec<String> {
    markup
        .lines()
        .filter(|line| needles.iter().any(|needle| line.contains(needle)))
        .map(str::trim)
        .map(str::to_string)
        .collect()
}

fn ux_actor_type() -> EditorHostValue {
    object_value([
        ("stableId", "acacia.test.UxActor".into()),
        ("displayName", "UX Actor".into()),
    ])
}

fn spatial_only_type() -> EditorHostValue {
    object_value([
        ("stableId", "acacia.test.SpatialOnly".into()),
        ("displayName", "Spatial Only".into()),
    ])
}

fn ux_component_manifest(project_root: &Path) -> acacia_api_desc::DescriptorManifest {
    let mut actor = ComponentDescriptor::new(
        DescriptorKey::new("acacia.test.UxActor").unwrap(),
        "UxActor",
        "UX Actor",
        ComponentCategory::Custom("tests".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    actor.fields.push(field_with_default(
        "enabled",
        "Enabled",
        FieldType::Bool,
        true,
    ));
    actor.fields.push(field_with_default(
        "mode",
        "Mode",
        FieldType::Enum {
            variants: vec!["Idle".into(), "Patrol".into(), "Attack".into()],
        },
        "Patrol",
    ));
    actor
        .fields
        .push(field_with_default("gain", "Gain", FieldType::F32, 0.75));
    actor.fields.push(field_with_default(
        "anchor",
        "Anchor",
        FieldType::Vec3,
        json!([0.0, 1.0, 0.0]),
    ));
    actor.fields.push(FieldDescriptor::new(
        "target",
        "Target",
        FieldType::EntityRef,
    ));
    actor.fields.push(FieldDescriptor::new(
        "icon",
        "Icon",
        FieldType::AssetRef {
            asset_type: Some(DescriptorRef::new(
                DescriptorKey::new("acacia.asset.Texture").unwrap(),
            )),
        },
    ));

    let mut spatial = ComponentDescriptor::new(
        DescriptorKey::new("acacia.test.SpatialOnly").unwrap(),
        "SpatialOnly",
        "Spatial Only",
        ComponentCategory::Custom("tests".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Requires3D,
    );
    spatial
        .fields
        .push(field_with_default("radius", "Radius", FieldType::F32, 2.0));

    // The real editor's manifest is the package-filtered builtin set; the
    // fixture appends its custom descriptors on top so seeded components
    // (camera, light) resolve exactly as they do in production.
    let mut manifest = resolve_component_manifest_for_project(project_root)
        .expect("fixture project manifest must resolve");
    manifest.components.push(actor);
    manifest.components.push(spatial);
    manifest
}

fn field_with_default(
    name: &'static str,
    display_name: &'static str,
    ty: FieldType,
    value: impl Into<Value>,
) -> FieldDescriptor {
    let mut field = FieldDescriptor::new(name, display_name, ty);
    field.default_value = Some(DescriptorValue::new(value.into()));
    field
}

fn normalize_snapshot(mut value: Value, project_dir: Option<&Path>) -> Value {
    let project_dir = project_dir.map(|path| path.display().to_string());
    let mut ids = BTreeMap::new();
    normalize_value(&mut value, project_dir.as_deref(), &mut ids);
    value
}

fn normalize_value(
    value: &mut Value,
    project_dir: Option<&str>,
    ids: &mut BTreeMap<String, String>,
) {
    match value {
        Value::Array(items) => {
            for item in items {
                normalize_value(item, project_dir, ids);
            }
        }
        Value::Object(fields) => {
            if let Some(Value::Array(assets)) = fields.get_mut("assets") {
                assets.retain(|asset| {
                    asset
                        .get("path")
                        .and_then(Value::as_str)
                        .is_none_or(|path| !path.ends_with("/main.acacia"))
                });
            }
            for value in fields.values_mut() {
                normalize_value(value, project_dir, ids);
            }
        }
        Value::String(text) => {
            if let Some(project_dir) = project_dir {
                *text = text.replace(project_dir, "$PROJECT");
            }
            *text = replace_uuid_fragments(text, ids);
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

fn replace_uuid_fragments(input: &str, ids: &mut BTreeMap<String, String>) -> String {
    let mut output = String::with_capacity(input.len());
    let mut cursor = 0;
    while cursor < input.len() {
        let rest = &input[cursor..];
        if rest.len() >= 36 {
            if let Some(candidate) = rest.get(..36) {
                if uuid::Uuid::parse_str(candidate).is_ok() {
                    output.push_str(&stable_uuid_token(candidate, ids));
                    cursor += 36;
                    continue;
                }
            }
        }
        let ch = rest.chars().next().expect("cursor is within input");
        output.push(ch);
        cursor += ch.len_utf8();
    }
    output
}

fn stable_uuid_token(uuid: &str, ids: &mut BTreeMap<String, String>) -> String {
    if let Some(token) = ids.get(uuid) {
        return token.clone();
    }
    let token = format!("$UUID{}", ids.len() + 1);
    ids.insert(uuid.to_string(), token.clone());
    token
}
