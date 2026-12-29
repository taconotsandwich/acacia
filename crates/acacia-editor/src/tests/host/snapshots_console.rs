use super::*;
use crate::state::ConsoleEntry;

#[test]
fn host_routes_session_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);

    let response = host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.Application.Summary"));

    assert!(response.is_success());
    let value = response.value.unwrap();
    assert_eq!(string_field(&value, "projectName"), "sample-project");
}

#[test]
fn application_routes_drive_the_installed_backend_and_session_state() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("shared-visible-play");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);
    host.session
        .install_play_backend(LogPlayBackend::new(Vec::new()))
        .unwrap();

    let enter = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Session.Application.EnterPlayMode",
    ));
    assert!(enter.is_success(), "enter failed: {enter:?}");
    assert_eq!(host.session.play_session_state(), PlaySessionState::Playing);

    let pause = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Session.Application.PausePlayMode",
    ));
    assert!(pause.is_success(), "pause failed: {pause:?}");
    assert_eq!(host.session.play_session_state(), PlaySessionState::Paused);

    let step = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Application.StepFrame").with_argument("frames", 3_u64.into()),
    );
    assert!(step.is_success(), "step failed: {step:?}");
    assert_eq!(host.session.play_session_state(), PlaySessionState::Paused);

    let exit = host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.Application.ExitPlayMode"));
    assert!(exit.is_success(), "exit failed: {exit:?}");
    assert_eq!(host.session.play_session_state(), PlaySessionState::Stopped);

    let state = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Session.Application.PlayModeState",
    ));
    assert_eq!(
        state.value.and_then(|value| value.as_str().map(str::to_owned)),
        Some("Edit".to_string())
    );
}

#[test]
fn headless_snapshot_reports_inspector_target_state() {
    let mut state = EditorState::default();
    state.set_nodes(vec![Node::new("node-a", "A"), Node::new("node-b", "B")]);
    state.select_node("node-a");
    state.set_inspector_locked(true);
    state.set_inspector_debug(true);
    state.select_node("node-b");
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));

    let response = host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.Snapshot"));

    assert!(response.is_success());
    let value = response.value.unwrap();
    assert_eq!(string_field(&value, "selectedNodeId"), "node-b");
    assert_eq!(string_field(&value, "inspectorTargetId"), "node-a");
    assert_eq!(string_field(&value, "inspectorTargetType"), "node");
    assert_eq!(i64_field(&value, "inspectorSelectionCount"), 1);
    assert!(bool_field(&value, "inspectorLocked"));
    assert!(bool_field(&value, "inspectorDebug"));
}

#[test]
fn headless_snapshot_reports_validation_diagnostics() {
    let mut state = EditorState::default();
    state.set_component_manifest(DescriptorManifest::new());
    let mut node = Node::new("player", "Player");
    node.components.insert(
        "SpriteRenderer".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    state.set_nodes(vec![node]);
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));

    let response = host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.Snapshot"));

    assert!(response.is_success());
    let value = response.value.unwrap();
    assert_eq!(list_field(&value, "diagnostics").len(), 1);
    assert_eq!(list_field(&value, "nodeDiagnostics").len(), 1);
    assert_eq!(list_field(&value, "consoleEntries").len(), 1);
    let diagnostic = &list_field(&value, "nodeDiagnostics")[0];
    assert_eq!(string_field(diagnostic, "code"), "MissingComponentDescriptor");
    assert_eq!(string_field(diagnostic, "nodeId"), "player");
    assert_eq!(string_field(diagnostic, "source"), "validation");
}

#[test]
fn console_route_filters_validation_diagnostics() {
    let mut state = EditorState::default();
    state.set_component_manifest(DescriptorManifest::new());
    state.report_info("Editor ready", "editor");
    let mut node = Node::new("player", "Player");
    node.components.insert(
        "SpriteRenderer".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    state.set_nodes(vec![node]);
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));

    let entries = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Console.GetEntries").with_argument(
            "filter",
            object([
                ("minimumLevel", "Warn".into()),
                ("category", "validation".into()),
                ("search", "SpriteRenderer".into()),
            ]),
        ),
    );

    assert!(entries.is_success());
    let Some(EditorHostValue::List(entries)) = entries.value else {
        panic!("expected console entry list");
    };
    assert_eq!(entries.len(), 1);
    assert_eq!(string_field(&entries[0], "level"), "Warn");
    assert_eq!(string_field(&entries[0], "source"), "validation");
    assert!(string_field(&entries[0], "message").contains("SpriteRenderer"));
}

#[test]
fn console_route_collapses_duplicate_entries_when_enabled() {
    let mut state = EditorState::default();
    state.report_warn("Repeated warning", "runtime");
    state.report_warn("Repeated warning", "runtime");
    state.report_warn("Other warning", "runtime");
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));

    let all = host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.Console.GetEntries"));
    let Some(EditorHostValue::List(all)) = all.value else {
        panic!("expected console entry list");
    };
    assert_eq!(all.len(), 3);

    let collapse = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Console.SetCollapseEnabled")
            .with_argument("enabled", true.into()),
    );
    assert!(collapse.is_success());

    let collapsed = host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.Console.GetEntries"));
    let Some(EditorHostValue::List(collapsed)) = collapsed.value else {
        panic!("expected collapsed console entry list");
    };
    assert_eq!(collapsed.len(), 2);

    let expanded = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Console.GetEntries")
            .with_argument("filter", object([("includeCollapsed", true.into())])),
    );
    let Some(EditorHostValue::List(expanded)) = expanded.value else {
        panic!("expected expanded console entry list");
    };
    assert_eq!(expanded.len(), 3);
}

#[test]
fn collapse_keeps_what_two_games_of_play_said_apart() {
    let mut state = EditorState::default();
    let said_by = |instance: Option<&str>| ConsoleEntry {
        instance: instance.map(str::to_owned),
        ..ConsoleEntry::info("ready", "play")
    };
    for instance in [Some("client"), Some("server"), Some("client"), None, None] {
        state.push_console_entry(said_by(instance));
    }
    let mut session = EditorSession::from_state(state);
    session.set_console_collapse_enabled(true);
    let mut host = EditorFixture::with_session(session);

    let collapsed = host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.Console.GetEntries"));

    let Some(EditorHostValue::List(collapsed)) = collapsed.value else {
        panic!("expected collapsed console entry list");
    };
    assert_eq!(collapsed.len(), 3);
}

#[test]
fn error_pause_pauses_play_mode_only_for_runtime_errors() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("play-warning-does-not-pause");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);
    host.session
        .install_play_backend(LogPlayBackend::new(vec![PlayLog::new(
            PlayLogLevel::Warn,
            "warning",
            "play",
        )]))
        .unwrap();

    let enable = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Console.SetErrorPauseEnabled")
            .with_argument("enabled", true.into()),
    );
    assert!(enable.is_success());
    assert!(
        host.dispatch(EditorHostRequest::new(
            "Acacia.Editor.Session.Application.EnterPlayMode",
        ))
        .is_success()
    );
    assert!(
        host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.Application.StepFrame",))
            .is_success()
    );
    let state = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Session.Application.PlayModeState",
    ));
    assert_eq!(
        state.value.and_then(|value| value.as_str().map(str::to_string)),
        Some("Playing".to_string())
    );

    let project_dir = temp.path().join("play-error-pauses");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut host = EditorFixture::with_session(session);
    host.session
        .install_play_backend(LogPlayBackend::new(vec![PlayLog::error("runtime failed")]))
        .unwrap();
    let enable = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Console.SetErrorPauseEnabled")
            .with_argument("enabled", true.into()),
    );
    assert!(enable.is_success());
    assert!(
        host.dispatch(EditorHostRequest::new(
            "Acacia.Editor.Session.Application.EnterPlayMode",
        ))
        .is_success()
    );
    assert!(
        host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.Application.StepFrame",))
            .is_success()
    );
    let state = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.Session.Application.PlayModeState",
    ));
    assert_eq!(
        state.value.and_then(|value| value.as_str().map(str::to_string)),
        Some("Paused".to_string())
    );
}

/// `(sequence, message)` of each entry the console route returns.
fn console_sequences(state: EditorState, since: Option<u64>) -> Vec<(Option<u64>, String)> {
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));
    let mut request = EditorHostRequest::new("Acacia.Editor.Session.Console.GetEntries");
    if let Some(since) = since {
        request = request.with_argument("since", since.into());
    }
    let Some(EditorHostValue::List(entries)) = host.dispatch(request).value else {
        panic!("expected console entry list");
    };
    entries
        .iter()
        .map(|entry| {
            let EditorHostValue::Object(fields) = entry else {
                panic!("console entries are objects");
            };
            (
                fields.get("sequence").and_then(EditorHostValue::as_u64),
                string_field(entry, "message").to_owned(),
            )
        })
        .collect()
}

#[test]
fn console_route_reads_only_what_was_logged_after_a_sequence_number() {
    let mut state = EditorState::default();
    state.report_info("first", "test");
    state.report_info("second", "test");

    assert_eq!(
        console_sequences(state.clone(), None),
        vec![(Some(1), "first".into()), (Some(2), "second".into())]
    );
    assert_eq!(
        console_sequences(state.clone(), Some(1)),
        vec![(Some(2), "second".into())]
    );
    assert!(console_sequences(state, Some(2)).is_empty());
}

#[test]
fn console_route_refuses_invalid_since_argument() {
    let mut host = EditorFixture::with_session(EditorSession::from_state(EditorState::default()));
    for invalid in [
        EditorHostValue::I64(-1),
        EditorHostValue::F64(1.5),
        EditorHostValue::String("bad".into()),
    ] {
        let response = host.dispatch(
            EditorHostRequest::new("Acacia.Editor.Session.Console.GetEntries").with_argument("since", invalid.clone()),
        );
        let error = response
            .error
            .unwrap_or_else(|| panic!("invalid since {invalid:?} must fail, got value {:?}", response.value));
        assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments, "{invalid:?}");
    }
}

#[test]
fn console_sequence_numbers_survive_clearing_and_trimming() {
    let mut state = EditorState::default();
    state.report_info("cleared", "test");
    state.clear_console();
    state.report_info("after clear", "test");
    assert_eq!(
        console_sequences(state.clone(), None),
        vec![(Some(2), "after clear".into())]
    );

    for index in 0..2_000 {
        state.push_console_entry(crate::state::ConsoleEntry::info(format!("entry {index}"), "test"));
    }
    let entries = console_sequences(state, Some(2_000));
    assert_eq!(
        entries,
        vec![(Some(2_001), "entry 1998".into()), (Some(2_002), "entry 1999".into())],
        "trimming the oldest entries must not renumber the rest"
    );
}
