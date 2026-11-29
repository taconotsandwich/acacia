use acacia_editor::{
    host::EditorHost,
    protocol::{
        SessionReplayLog, SessionReplayOptions, record_session_line, replay_session_log,
        snapshot::normalize_snapshot,
    },
    session::EditorSession,
};
use acacia_editor_protocol::{EditorHostRequest, routes::route_count};
use serde_json::{Value, json};

#[test]
fn route_schema_and_session_replay_ux_contract_snapshot() {
    crate::initialize_editor_registry();
    let schema_host = EditorHost::new();
    let mut schema_session = EditorSession::new();
    let route_response = serde_json::to_value(schema_host.dispatch(
        &mut schema_session,
        EditorHostRequest::new("Acacia.Editor.Headless.DescribeRoutes"),
    ))
    .unwrap();
    let routes = route_schema_inventory(&route_response);

    let record_host = EditorHost::new();
    let mut record_session = EditorSession::new();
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
            "arguments": { "api": "Acacia.Editor.Headless.Snapshot" },
        })
        .to_string(),
        json!({
            "api": "Acacia.Editor.Headless.DescribeRoute",
            "arguments": { "api": "Acacia.Editor.EditorApplication.SendInput" },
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
            let outcome = record_session_line(
                &record_host,
                &mut record_session,
                request,
                step as u64,
                &mut log,
            );
            serde_json::from_str::<Value>(&outcome.json).unwrap()
        })
        .collect::<Vec<_>>();

    let encoded = log.to_json_lines().unwrap();
    let decoded = SessionReplayLog::from_json_lines(&encoded).unwrap();
    let replay_host = EditorHost::new();
    let mut replay_session = EditorSession::new();
    let replay_report = replay_session_log(
        &replay_host,
        &mut replay_session,
        &decoded,
        &SessionReplayOptions::default(),
    )
    .unwrap();

    let snapshot = json!({
        "registeredRouteCount": route_count(),
        "describedRouteCount": routes.len(),
        "routes": routes,
        "replay": {
            "formatVersion": decoded.format_version,
            "entryCount": decoded.entries.len(),
            "requestApis": decoded.entries.iter().map(|entry| {
                serde_json::from_str::<Value>(&entry.request).unwrap()["api"].clone()
            }).collect::<Vec<_>>(),
            "recordedResponses": recorded,
            "replayedSteps": replay_report.replayed_steps,
            "mismatchCount": replay_report.mismatches.len(),
        },
    });

    let value = normalize_snapshot(snapshot, None);
    insta::assert_json_snapshot!(
        "route_schema_and_session_replay_ux_contract_snapshot",
        value
    );
}

fn route_schema_inventory(response: &Value) -> Vec<Value> {
    response["value"]["routes"]
        .as_array()
        .expect("DescribeRoutes must return a route list")
        .iter()
        .map(|descriptor| {
            json!({
                "api": descriptor["api"],
                "kind": descriptor["kind"],
                "surfaces": descriptor["surfaces"],
                "requirements": descriptor["requirements"],
                "arguments": descriptor["arguments"]
                    .as_array()
                    .expect("route arguments must be a list")
                    .iter()
                    .map(|arg| json!({
                        "name": arg["name"],
                        "type": arg["type"],
                        "required": arg["required"],
                    }))
                    .collect::<Vec<_>>(),
                "result": descriptor["result"],
                "refresh": descriptor["refresh"],
            })
        })
        .collect()
}
