use super::*;
use crate::host::EditorHost;
use crate::session::EditorSession;
use serde_json::Value;

#[test]
fn session_log_records_and_replays_exact_responses() {
    let host = EditorHost::new();
    let mut session = EditorSession::new();
    let mut log = SessionReplayLog::new();
    let outcome = record_session_line(
        &host,
        &mut session,
        r#"{"api":"Acacia.Editor.Headless.Snapshot","arguments":{}}"#,
        0,
        &mut log,
    );
    assert!(serde_json::from_str::<Value>(&outcome.json).unwrap()["error"].is_null());

    let encoded = log.to_json_lines().unwrap();
    let decoded = SessionReplayLog::from_json_lines(&encoded).unwrap();
    let replay_host = EditorHost::new();
    let mut replay_session = EditorSession::new();
    let report = replay_session_log(
        &replay_host,
        &mut replay_session,
        &decoded,
        &SessionReplayOptions::default(),
    )
    .unwrap();
    assert_eq!(report.replayed_steps, 1);
    assert!(report.mismatches.is_empty());
}

#[test]
fn session_log_records_malformed_lines_and_replays_them() {
    let host = EditorHost::new();
    let mut session = EditorSession::new();
    let mut log = SessionReplayLog::new();
    record_session_line(&host, &mut session, "not json", 0, &mut log);

    let replay_host = EditorHost::new();
    let mut replay_session = EditorSession::new();
    let report = replay_session_log(
        &replay_host,
        &mut replay_session,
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
        r#"{"api":"Acacia.Editor.Headless.Snapshot","arguments":{}}"#,
        r#"{"value":"tampered","error":null,"message":"","refreshHints":[]}"#,
    );

    let host = EditorHost::new();
    let mut session = EditorSession::new();
    let report =
        replay_session_log(&host, &mut session, &log, &SessionReplayOptions::default()).unwrap();
    assert_eq!(report.mismatches.len(), 1);
    assert_eq!(report.mismatches[0].step, 0);
}

#[test]
fn session_replay_enforces_step_and_payload_limits() {
    let mut log = SessionReplayLog::new();
    log.push(
        0,
        r#"{"api":"Acacia.Editor.Headless.Snapshot","arguments":{}}"#,
        "{}",
    );
    log.push(
        1,
        r#"{"api":"Acacia.Editor.Headless.Snapshot","arguments":{}}"#,
        "{}",
    );

    let too_few_steps = SessionReplayOptions {
        max_steps: 1,
        ..SessionReplayOptions::default()
    };
    let host = EditorHost::new();
    let mut session = EditorSession::new();
    assert!(replay_session_log(&host, &mut session, &log, &too_few_steps).is_err());

    let too_small_payload = SessionReplayOptions {
        max_payload_bytes: 2,
        strict_responses: false,
        ..SessionReplayOptions::default()
    };
    let host = EditorHost::new();
    let mut session = EditorSession::new();
    assert!(replay_session_log(&host, &mut session, &log, &too_small_payload).is_err());
}

#[test]
fn session_replay_rejects_format_mismatches() {
    let mut format_log = SessionReplayLog::new();
    format_log.format_version = u64::MAX;
    assert!(format_log.to_json_lines().is_err());
    let host = EditorHost::new();
    let mut session = EditorSession::new();
    assert!(
        replay_session_log(
            &host,
            &mut session,
            &format_log,
            &SessionReplayOptions::default()
        )
        .unwrap_err()
        .contains(&format!(
            "session replay log: unsupported version {}; expected 1",
            u64::MAX
        ))
    );
}

#[test]
fn session_replay_rejects_corrupt_or_truncated_logs() {
    assert!(
        SessionReplayLog::from_json_lines("")
            .unwrap_err()
            .contains("empty")
    );
    assert!(
        SessionReplayLog::from_json_lines(r#"{"type":"entry"}"#)
            .unwrap_err()
            .contains("invalid session replay header JSON")
    );
    assert!(
        SessionReplayLog::from_json_lines("not json")
            .unwrap_err()
            .contains("invalid session replay header JSON")
    );
    assert!(
        SessionReplayLog::from_json_lines(
            r#"{"type":"header","formatVersion":1}
{"type":"entry","step":0,"request":"{}"}"#
        )
        .unwrap_err()
        .contains("missing field `response`")
    );
    assert!(
        SessionReplayLog::from_json_lines(
            r#"{"type":"header","formatVersion":1}
{"type":"footer"}"#
        )
        .unwrap_err()
        .contains("invalid session replay entry JSON")
    );
}

#[test]
fn session_replay_parser_requires_the_exact_record_shapes() {
    for input in [
        r#"{"type":"header","formatVersion":1,"routeSchemaVersion":1}"#,
        r#"{"type":"header","formatVersion":1,"extra":true}"#,
        r#"{"type":"header","formatVersion":1}
{"type":"entry","step":0,"request":"{}","response":"{}","extra":true}"#,
        r#"{"type":"header","formatVersion":18446744073709551615}"#,
    ] {
        assert!(SessionReplayLog::from_json_lines(input).is_err());
    }
}

#[test]
fn session_replay_rejects_out_of_order_steps() {
    let mut log = SessionReplayLog::new();
    log.push(
        0,
        r#"{"api":"Acacia.Editor.Headless.Snapshot","arguments":{}}"#,
        "{}",
    );
    log.push(
        9,
        r#"{"api":"Acacia.Editor.Headless.Snapshot","arguments":{}}"#,
        "{}",
    );

    assert!(log.to_json_lines().is_err());

    let host = EditorHost::new();
    let mut session = EditorSession::new();
    let error = replay_session_log(&host, &mut session, &log, &SessionReplayOptions::default())
        .unwrap_err();
    assert!(error.contains("out of order"));
}

#[test]
fn non_strict_session_replay_still_reports_mismatches() {
    let mut log = SessionReplayLog::new();
    log.push(
        0,
        r#"{"api":"Acacia.Editor.Headless.Snapshot","arguments":{}}"#,
        r#"{"value":"tampered","error":null,"message":"","refreshHints":[]}"#,
    );

    let host = EditorHost::new();
    let mut session = EditorSession::new();
    let report = replay_session_log(
        &host,
        &mut session,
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
