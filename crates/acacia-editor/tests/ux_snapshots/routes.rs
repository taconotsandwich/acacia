use super::*;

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
    assert_ux_snapshot(
        "route_and_error_ux_contract_snapshot",
        normalize_snapshot(snapshot, Some(&project_dir)),
    );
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
            "protocolVersion": EDITOR_PROTOCOL_V1,
            "api": "Acacia.Editor.Diagnostics.EditorConsole.Execute",
            "arguments": { "commandLine": "help" },
        })
        .to_string(),
        json!({
            "protocolVersion": EDITOR_PROTOCOL_V1,
            "api": "Acacia.Editor.Diagnostics.EditorConsole.GetEntries",
            "arguments": { "filter": { "minimumLevel": "Info" } },
        })
        .to_string(),
        json!({
            "protocolVersion": EDITOR_PROTOCOL_V1,
            "api": "Acacia.Editor.Diagnostics.EditorConsole.Execute",
            "arguments": { "commandLine": "unknown-command" },
        })
        .to_string(),
        json!({
            "protocolVersion": EDITOR_PROTOCOL_V1,
            "api": "Acacia.Editor.Diagnostics.EditorConsole.GetEntries",
            "arguments": { "filter": { "minimumLevel": "Warn" } },
        })
        .to_string(),
        json!({
            "protocolVersion": EDITOR_PROTOCOL_V1,
            "api": "Acacia.Editor.Headless.DescribeRoute",
            "arguments": { "route": "Acacia.Editor.Headless.Snapshot" },
        })
        .to_string(),
        json!({
            "protocolVersion": EDITOR_PROTOCOL_V1,
            "api": "Acacia.Editor.Headless.DescribeRoute",
            "arguments": { "route": "Acacia.Editor.EditorApplication.SendInput" },
        })
        .to_string(),
        json!({
            "protocolVersion": EDITOR_PROTOCOL_V1,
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
        "protocolVersion": EDITOR_PROTOCOL_V1,
        "routeSchemaVersion": EDITOR_ROUTE_SCHEMA_V1,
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

    assert_ux_snapshot(
        "route_schema_and_session_replay_ux_contract_snapshot",
        normalize_snapshot(snapshot, None),
    );
}
