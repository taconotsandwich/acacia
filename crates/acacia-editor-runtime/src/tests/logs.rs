use acacia_app::console_plugin::{ConsolePlugin, LogReceiverResource, LogStoreResource};
use acacia_console::{LogCollector, LogCollectorSender, LogEntry, LogLevel, LogSource, LogStore};
use acacia_editor_play::PlayLogLevel;

use super::*;

fn logging_session() -> (tempfile::TempDir, RuntimePlayBackend, LogCollectorSender) {
    let project = no_package_project();
    let mut backend = RuntimePlayBackend::new(&[]);
    backend
        .enter(PlaySessionStart::new(&node_world_at(10.0), project.path()))
        .unwrap();
    let (sender, receiver) = LogCollector::channel();
    let session = backend.session.as_mut().unwrap();
    session.app.add_plugin(ConsolePlugin);
    session.app.add_resource(LogReceiverResource(receiver));
    session.scripting = Some(ScriptingState::default());
    (project, backend, sender)
}

fn entry(message: &str, level: LogLevel) -> LogEntry {
    LogEntry {
        id: 0,
        timestamp_ms: 0.0,
        frame_number: Some(0),
        level,
        category: "Gameplay".into(),
        message: message.into(),
        source: LogSource::CSharp {
            file: "Game.cs".into(),
            line: 17,
        },
        stack_trace: None,
        context_entity: None,
    }
}

#[test]
fn editor_delivers_the_first_pending_script_log_while_paused() {
    let (_project, mut backend, sender) = logging_session();
    sender.send(entry("first managed log", LogLevel::Error));

    let first = backend.step(0).unwrap();
    assert_eq!(first.frame, 0);
    assert_eq!(first.logs.len(), 1);
    assert_eq!(first.logs[0].message, "first managed log");
    assert_eq!(first.logs[0].level, PlayLogLevel::Error);
    assert_eq!(first.logs[0].source, "csharp:Game.cs:17");
    assert!(backend.step(0).unwrap().logs.is_empty());

    sender.send(entry("next frame warning", LogLevel::Warning));
    let next = backend.step(1).unwrap();
    assert_eq!(next.frame, 1);
    assert_eq!(next.logs.len(), 1);
    assert_eq!(next.logs[0].message, "next frame warning");
    assert_eq!(next.logs[0].level, PlayLogLevel::Warn);
    assert!(backend.step(0).unwrap().logs.is_empty());
    backend.exit().unwrap();
}

#[test]
fn editor_reports_discarded_script_output_once_and_keeps_delivering_logs() {
    let (_project, mut backend, sender) = logging_session();
    for index in 0..600 {
        sender.send(entry(&format!("burst {index}"), LogLevel::Log));
    }
    let result = backend.step(1).unwrap();
    let failures = result
        .logs
        .iter()
        .filter(|log| log.level == PlayLogLevel::Error)
        .collect::<Vec<_>>();
    assert_eq!(failures.len(), 1);
    assert!(failures[0].message.contains("capture is incomplete"));
    assert_eq!(failures[0].source, "engine");
    assert!(backend.step(0).unwrap().logs.is_empty());

    sender.send(entry("after overflow", LogLevel::Error));
    let resumed = backend.step(1).unwrap();
    assert_eq!(resumed.logs.len(), 1);
    assert_eq!(resumed.logs[0].message, "after overflow");
    assert_eq!(resumed.logs[0].level, PlayLogLevel::Error);
    backend.exit().unwrap();
}

#[test]
fn editor_reports_evicted_entries_and_resets_its_cursor_for_the_next_session() {
    let (_project, mut backend, _sender) = logging_session();
    {
        let app = &mut backend.session.as_mut().unwrap().app;
        let store = &mut app.world.resource_mut::<LogStoreResource>().0;
        *store = LogStore::new(1);
        store.push(entry("evicted failure", LogLevel::Error));
        store.push(entry("retained warning", LogLevel::Warning));
    }
    let result = backend.step(0).unwrap();
    assert_eq!(result.logs.len(), 2);
    assert_eq!(result.logs[0].message, "retained warning");
    assert_eq!(result.logs[1].level, PlayLogLevel::Error);
    assert!(result.logs[1].message.contains("capture is incomplete"));
    backend.exit().unwrap();

    let (_next_project, mut next, sender) = logging_session();
    sender.send(entry("fresh session", LogLevel::Log));
    let result = next.step(0).unwrap();
    assert_eq!(result.logs.len(), 1);
    assert_eq!(result.logs[0].message, "fresh session");
    assert_eq!(result.logs[0].level, PlayLogLevel::Info);
    next.exit().unwrap();
}

#[test]
fn editor_forwards_frame_and_non_empty_stack_trace_from_script_logs() {
    let (_project, mut backend, sender) = logging_session();
    let frame_zero = entry("boot", LogLevel::Log);
    sender.send(frame_zero);

    let mut tracing_line = entry("from tracing", LogLevel::Warning);
    tracing_line.frame_number = None;
    tracing_line.source = LogSource::Rust {
        module: "acacia::game".into(),
        file: "game.rs".into(),
        line: 5,
    };
    sender.send(tracing_line);

    let mut with_stack = entry("boom", LogLevel::Error);
    with_stack.frame_number = Some(17);
    with_stack.stack_trace = Some("at Game.Tick() in Game.cs:17".into());
    sender.send(with_stack);

    let mut empty_stack = entry("empty stack", LogLevel::Error);
    empty_stack.frame_number = Some(18);
    empty_stack.stack_trace = Some(String::new());
    sender.send(empty_stack);

    let result = backend.step(0).unwrap();
    assert_eq!(result.logs.len(), 4);
    assert_eq!(result.logs[0].frame, Some(0));
    assert_eq!(result.logs[0].stack_trace, None);
    assert_eq!(
        result.logs[1].frame, None,
        "tracing log without origin frame stays unstamped so the editor stamps the instance frame"
    );
    assert_eq!(result.logs[2].frame, Some(17));
    assert_eq!(
        result.logs[2].stack_trace.as_deref(),
        Some("at Game.Tick() in Game.cs:17")
    );
    assert_eq!(result.logs[3].frame, Some(18));
    assert_eq!(result.logs[3].stack_trace, None);
    backend.exit().unwrap();
}
