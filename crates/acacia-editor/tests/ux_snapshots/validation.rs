use super::*;

#[test]
fn validation_failure_ux_contract_snapshot() {
    let mut host = EditorHost::new();
    let malformed_session_line = dispatch_session_line(&mut host, "not json").json;

    let mut schema_log = SessionReplayLog::new();
    schema_log.route_schema_version = u64::MAX;
    let schema_replay_error = replay_session_log(
        &mut EditorHost::new(),
        &schema_log,
        &SessionReplayOptions::default(),
    )
    .unwrap_err();

    let mut mismatch_log = SessionReplayLog::new();
    mismatch_log.push(
        0,
        format!(
            r#"{{"protocolVersion":{EDITOR_PROTOCOL_V1},"api":"Acacia.Editor.Headless.Snapshot"}}"#
        ),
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

    assert_ux_snapshot(
        "validation_failure_ux_contract_snapshot",
        normalize_snapshot(snapshot, None),
    );
}
