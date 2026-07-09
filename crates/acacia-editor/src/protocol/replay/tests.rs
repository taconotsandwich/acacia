use super::*;
use crate::host::EditorHost;
use serde_json::Value;

#[test]
fn session_log_records_and_replays_exact_responses() {
    let mut host = EditorHost::new();
    let mut log = SessionReplayLog::new();
    let outcome = record_session_line(
        &mut host,
        r#"{"api":"Acacia.Editor.Headless.Snapshot"}"#,
        0,
        &mut log,
    );
    assert!(serde_json::from_str::<Value>(&outcome.json).unwrap()["error"].is_null());

    let encoded = log.to_json_lines().unwrap();
    let decoded = SessionReplayLog::from_json_lines(&encoded).unwrap();
    let report = replay_session_log(
        &mut EditorHost::new(),
        &decoded,
        &SessionReplayOptions::default(),
    )
    .unwrap();
    assert_eq!(report.replayed_steps, 1);
    assert!(report.mismatches.is_empty());
}

#[test]
fn session_log_records_malformed_lines_and_replays_them() {
    let mut host = EditorHost::new();
    let mut log = SessionReplayLog::new();
    record_session_line(&mut host, "not json", 0, &mut log);

    let report = replay_session_log(
        &mut EditorHost::new(),
        &log,
        &SessionReplayOptions::default(),
    )
    .unwrap();
    assert_eq!(report.replayed_steps, 1);
    assert!(report.mismatches.is_empty());
}

#[test]
fn session_replay_detects_response_mismatches() {
    let mut log = SessionReplayLog::new();
    log.push(
        0,
        r#"{"api":"Acacia.Editor.Headless.Snapshot"}"#,
        r#"{"value":"tampered","error":null,"message":"","refreshHints":[]}"#,
    );

    let report = replay_session_log(
        &mut EditorHost::new(),
        &log,
        &SessionReplayOptions::default(),
    )
    .unwrap();
    assert_eq!(report.mismatches.len(), 1);
    assert_eq!(report.mismatches[0].step, 0);
}

#[test]
fn session_replay_enforces_step_and_payload_limits() {
    let mut log = SessionReplayLog::new();
    log.push(0, r#"{"api":"Acacia.Editor.Headless.Snapshot"}"#, "{}");
    log.push(1, r#"{"api":"Acacia.Editor.Headless.Snapshot"}"#, "{}");

    let too_few_steps = SessionReplayOptions {
        max_steps: 1,
        ..SessionReplayOptions::default()
    };
    assert!(replay_session_log(&mut EditorHost::new(), &log, &too_few_steps).is_err());

    let too_small_payload = SessionReplayOptions {
        max_payload_bytes: 2,
        strict_responses: false,
        ..SessionReplayOptions::default()
    };
    assert!(replay_session_log(&mut EditorHost::new(), &log, &too_small_payload).is_err());
}

#[test]
fn session_replay_rejects_version_mismatches() {
    let mut format_log = SessionReplayLog::new();
    format_log.format_version = SESSION_LOG_FORMAT_VERSION + 1;
    assert!(replay_session_log(
        &mut EditorHost::new(),
        &format_log,
        &SessionReplayOptions::default()
    )
    .unwrap_err()
    .contains("unsupported session replay log format"));

    let mut protocol_log = SessionReplayLog::new();
    protocol_log.protocol_version = "1900-01-01".to_string();
    assert!(replay_session_log(
        &mut EditorHost::new(),
        &protocol_log,
        &SessionReplayOptions::default()
    )
    .unwrap_err()
    .contains("protocol version"));

    let mut schema_log = SessionReplayLog::new();
    schema_log.route_schema_version = crate::host::EDITOR_ROUTE_SCHEMA_VERSION + 1;
    assert!(replay_session_log(
        &mut EditorHost::new(),
        &schema_log,
        &SessionReplayOptions::default()
    )
    .unwrap_err()
    .contains("route schema version"));
}

#[test]
fn session_replay_rejects_corrupt_or_truncated_logs() {
    assert!(SessionReplayLog::from_json_lines("")
        .unwrap_err()
        .contains("empty"));
    assert!(SessionReplayLog::from_json_lines(r#"{"type":"entry"}"#)
        .unwrap_err()
        .contains("must start with a header"));
    assert!(SessionReplayLog::from_json_lines("not json")
        .unwrap_err()
        .contains("invalid session replay header JSON"));
    assert!(SessionReplayLog::from_json_lines(
        r#"{"type":"header","formatVersion":1,"protocolVersion":"2026-06-18","routeSchemaVersion":1}
{"type":"entry","step":0,"request":"{}"}"#
    )
    .unwrap_err()
    .contains("missing response"));
    assert!(SessionReplayLog::from_json_lines(
        r#"{"type":"header","formatVersion":1,"protocolVersion":"2026-06-18","routeSchemaVersion":1}
{"type":"footer"}"#
    )
    .unwrap_err()
    .contains("non-entry record"));
}

#[test]
fn session_replay_rejects_out_of_order_steps() {
    let mut log = SessionReplayLog::new();
    log.push(0, r#"{"api":"Acacia.Editor.Headless.Snapshot"}"#, "{}");
    log.push(9, r#"{"api":"Acacia.Editor.Headless.Snapshot"}"#, "{}");

    let error = replay_session_log(
        &mut EditorHost::new(),
        &log,
        &SessionReplayOptions::default(),
    )
    .unwrap_err();
    assert!(error.contains("out of order"));
}

#[test]
fn non_strict_session_replay_still_reports_mismatches() {
    let mut log = SessionReplayLog::new();
    log.push(
        0,
        r#"{"api":"Acacia.Editor.Headless.Snapshot"}"#,
        r#"{"value":"tampered","error":null,"message":"","refreshHints":[]}"#,
    );

    let report = replay_session_log(
        &mut EditorHost::new(),
        &log,
        &SessionReplayOptions {
            strict_responses: false,
            ..SessionReplayOptions::default()
        },
    )
    .unwrap();

    assert_eq!(report.replayed_steps, 1);
    assert_eq!(report.mismatches.len(), 1);
}
