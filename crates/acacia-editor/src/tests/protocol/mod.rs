use super::*;
use acacia_editor_protocol::EditorHostValue;

#[test]
fn session_dispatch_rejects_old_and_bad_shapes() {
    let host = EditorHost::new();
    let mut session = EditorSession::new();
    for line in [
        "[]",
        r#"{"api":42,"arguments":{}}"#,
        r#"{"api":"X"}"#,
        r#"{"protocolVersion":1,"api":"X","arguments":{},"command":true}"#,
        r#"{"api":"X","arguments":{},"expects_result":true}"#,
    ] {
        let outcome = dispatch_session_line(&host, &mut session, line);
        let response = acacia_editor_protocol::decode_response(&outcome.json).unwrap();
        assert_eq!(
            response.error.unwrap().kind,
            EditorHostErrorKind::InvalidArguments,
            "accepted request {line}"
        );
    }
}

#[test]
fn session_dispatch_uses_plain_json_values() {
    let host = EditorHost::new();
    let mut session = EditorSession::new();
    let outcome = dispatch_session_line(
        &host,
        &mut session,
        r#"{"api":"Acacia.Editor.EditorApplication.PlayModeState","arguments":{}}"#,
    );
    let response = acacia_editor_protocol::decode_response(&outcome.json).unwrap();
    assert_eq!(response.value, Some(EditorHostValue::String("Edit".into())));
}

#[test]
fn parse_refresh_hints_round_trips_every_variant() {
    for hint in [
        EditorRefreshHint::World,
        EditorRefreshHint::Assets,
        EditorRefreshHint::Inspector,
        EditorRefreshHint::Console,
        EditorRefreshHint::History,
        EditorRefreshHint::Project,
        EditorRefreshHint::Jobs,
    ] {
        let name = format!("{hint:?}");
        assert_eq!(
            parse_refresh_hints(std::slice::from_ref(&name)),
            vec![hint],
            "{name}"
        );
    }
}
