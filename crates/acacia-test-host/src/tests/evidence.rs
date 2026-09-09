use super::*;
use acacia_app::App;
use acacia_console::{LogCollector, LogEntry, LogLevel, LogSource};

fn entry(level: LogLevel, message: &str) -> LogEntry {
    LogEntry {
        id: 0,
        timestamp_ms: 0.0,
        frame_number: 0,
        level,
        category: "Test".into(),
        message: message.into(),
        source: LogSource::Engine,
        stack_trace: None,
        context_entity: None,
    }
}

#[test]
fn observations_logs_and_attachments_retain_their_authored_evidence() {
    let directory = tempfile::tempdir().unwrap();
    let mut evidence = Evidence::new(directory.path().join("run")).unwrap();
    let mut app = App::new();
    evidence.install(&mut app);
    let (tx, rx) = LogCollector::channel();
    app.world
        .insert_resource(acacia_app::console_plugin::LogReceiverResource(rx));
    tx.send(entry(LogLevel::Error, "expected gameplay failure"));
    tx.send(entry(LogLevel::Log, "ready"));
    prepare_frame(&mut app.world, 7);
    capture_logs(&mut app.world);
    evidence.collect();
    assert_eq!(evidence.clock(), (7, 0));
    assert_eq!(evidence.drain_logs().len(), 2);
    assert!(evidence.drain_logs().is_empty());
    evidence
        .accept(
            TestCommand::ExpectLog {
                message: "expected gameplay failure".into(),
                count: 1,
            },
            7,
            0,
        )
        .unwrap();
    evidence
        .accept(
            TestCommand::Observe {
                name: "score".into(),
                value: 42.into(),
            },
            7,
            2,
        )
        .unwrap();
    evidence
        .accept(
            TestCommand::AttachText {
                name: "nested/state.txt".into(),
                text: "retained".into(),
            },
            7,
            2,
        )
        .unwrap();
    let source = directory.path().join("source.txt");
    std::fs::write(&source, "copied").unwrap();
    evidence
        .accept(
            TestCommand::AttachFile {
                name: "copy.txt".into(),
                path: source.to_string_lossy().into_owned(),
            },
            7,
            2,
        )
        .unwrap();
    assert!(evidence.validate().is_empty());
    assert_eq!(evidence.observations[0].value, 42);
    assert_eq!(
        (
            evidence.observations[0].frame,
            evidence.observations[0].fixed_tick
        ),
        (7, 2)
    );
    assert_eq!(
        std::fs::read_to_string(evidence.root.join("nested/state.txt")).unwrap(),
        "retained"
    );
    assert_eq!(
        std::fs::read_to_string(evidence.root.join("copy.txt")).unwrap(),
        "copied"
    );
    assert!(evidence.root.join("logs.json").is_file());
}

#[test]
fn expected_warnings_cannot_hide_an_error_discarded_by_console_overflow() {
    let directory = tempfile::tempdir().unwrap();
    let mut evidence = Evidence::new(directory.path().join("run")).unwrap();
    let mut app = App::new();
    evidence.install(&mut app);
    let (tx, rx) = LogCollector::channel();
    app.world
        .insert_resource(acacia_app::console_plugin::LogReceiverResource(rx));
    for _ in 0..600 {
        tx.send(entry(LogLevel::Log, "noise"));
    }
    tx.send(entry(LogLevel::Error, "must not silently disappear"));
    app.update();
    capture_logs(&mut app.world);
    evidence.collect();
    evidence
        .accept(
            TestCommand::ExpectLog {
                message: "[Console] Dropped".into(),
                count: 1,
            },
            0,
            0,
        )
        .unwrap();
    assert!(evidence
        .validate()
        .iter()
        .any(|failure| failure.kind == FailureKind::Infrastructure));
}

#[test]
fn attachments_cannot_escape_the_run_or_replace_existing_evidence() {
    let directory = tempfile::tempdir().unwrap();
    let mut evidence = Evidence::new(directory.path().join("run")).unwrap();
    for name in [
        "../outside.txt",
        "/absolute.txt",
        "logs.json",
        "snapshots/state.json",
        "images/frame.png",
    ] {
        assert!(evidence
            .accept(
                TestCommand::AttachText {
                    name: name.into(),
                    text: "invalid".into()
                },
                0,
                0
            )
            .is_err());
    }
    evidence
        .accept(
            TestCommand::AttachText {
                name: "once.txt".into(),
                text: "original".into(),
            },
            0,
            0,
        )
        .unwrap();
    assert!(evidence
        .accept(
            TestCommand::AttachText {
                name: "once.txt".into(),
                text: "replacement".into()
            },
            0,
            0
        )
        .is_err());
    assert_eq!(
        std::fs::read_to_string(evidence.root.join("once.txt")).unwrap(),
        "original"
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(directory.path(), evidence.root.join("escape")).unwrap();
        assert!(evidence
            .accept(
                TestCommand::AttachText {
                    name: "escape/outside.txt".into(),
                    text: "invalid".into()
                },
                0,
                0
            )
            .is_err());
        assert!(!directory.path().join("outside.txt").exists());
    }
}
