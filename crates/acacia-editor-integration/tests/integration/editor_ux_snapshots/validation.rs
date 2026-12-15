use super::*;

#[test]
fn validation_failure_ux_contract_snapshot() {
    crate::initialize_editor_registry();
    let host = EditorHost::new();
    let mut session = EditorSession::new();
    let malformed_session_line = dispatch_session_line(&host, &mut session, "not json").json;

    let mut invalid_format_log = SessionReplayLog::new();
    invalid_format_log.format_version = u64::MAX;
    let replay_host = EditorHost::new();
    let mut replay_session = EditorSession::new();
    let format_replay_error = replay_session_log(
        &replay_host,
        &mut replay_session,
        &invalid_format_log,
        &SessionReplayOptions::default(),
    )
    .unwrap_err();

    let mut mismatch_log = SessionReplayLog::new();
    mismatch_log.push(
        0,
        r#"{"api":"Acacia.Editor.Headless.Snapshot","arguments":{}}"#,
        r#"{"value":"tampered","error":null,"message":"","refreshHints":[]}"#,
    );
    let mismatch_host = EditorHost::new();
    let mut mismatch_session = EditorSession::new();
    let mismatch_report = replay_session_log(
        &mismatch_host,
        &mut mismatch_session,
        &mismatch_log,
        &SessionReplayOptions {
            strict_responses: false,
            ..SessionReplayOptions::default()
        },
    )
    .unwrap();

    let snapshot = json!({
        "malformedSessionLine": serde_json::from_str::<Value>(&malformed_session_line).unwrap(),
        "replayFormatError": format_replay_error.to_string(),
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
