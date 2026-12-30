use super::*;
use crate::managed_editor::fixture::MANAGED_TEST_LOCK;
use acacia_paths::AcaciaPaths;

fn services(fixture: &Fixture, paths: &AcaciaPaths) -> std::rc::Rc<EditorServices> {
    let services = fixture.services();
    *services.dock().borrow_mut() = acacia_editor::dock::controller::DockState::with_paths(paths.clone());
    services
}

/// The editor's startup, with the fixture package editor running.
fn initialize(fixture: &Fixture, services: &std::rc::Rc<EditorServices>) {
    services
        .initialize_extensions_with(true, &|_| {}, &|| Ok(fixture.linked(services)))
        .unwrap();
}

#[test]
fn package_editor_window_fields_survive_restart_before_initialization_and_enable() {
    restart(false);
}

#[test]
fn package_editor_window_extra_instance_placement_survives_restart() {
    restart(true);
}

fn restart(placement: bool) {
    let fixture = Fixture::new(&[]);
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let user = tempfile::tempdir().unwrap();
    let paths = AcaciaPaths::from_root(user.path());
    let first = services(&fixture, &paths);
    initialize(&fixture, &first);
    first.dock().borrow_mut().open_or_select_panel("fixture.window");
    first.sync_extension_windows();
    first.execute_extension_command("menu:Fixture/New Window").unwrap();
    let extra = first
        .extension_window_ids()
        .into_iter()
        .find(|id| id.starts_with("fixture.window:"))
        .unwrap();
    assert!(first.dock().borrow_mut().float_panel(&extra));
    first.sync_extension_windows();
    first
        .call_rust_editor(
            crate::managed_editor::ExtensionProvider::Linked,
            "windowUpdate",
            serde_json::json!(0),
        )
        .unwrap();
    first
        .call_rust_editor(
            crate::managed_editor::ExtensionProvider::Linked,
            "windowUpdate",
            serde_json::json!(25),
        )
        .unwrap();
    first.dock().borrow().save().unwrap();
    first.shutdown_with_host();
    drop(first);
    let location =
        crate::managed_editor::EditorWindowStateLocation::for_project(&paths, fixture.project.path()).unwrap();
    assert!(
        std::path::Path::new(&location.file).is_file(),
        "package editor windows were not persisted"
    );
    std::fs::write(fixture.project.path().join("window-control"), "startup-open").unwrap();
    let start = fixture.calls().len();
    let second = services(&fixture, &paths);
    initialize(&fixture, &second);
    second.sync_extension_windows();
    let calls = fixture.calls();
    let restarted = &calls[start..];
    if placement {
        assert!(second.dock().borrow().is_floating(&extra));
        assert!(second.extension_window_content(&extra).is_some());
    } else {
        let initialized = restarted.iter().position(|call| call == "first:initialized").unwrap();
        let enabled = restarted
            .iter()
            .position(|call| call == "first:window.enable:1")
            .expect("restored fields must reach OnEnable");
        assert!(initialized < enabled, "{restarted:?}");
        assert!(!restarted.iter().any(|call| call == "first:window.enable:0"));
    }
    assert!(!restarted.iter().any(|call| call.contains("window.closed")));
    second.shutdown_with_host();
}

#[test]
fn corrupt_or_unsupported_package_editor_window_state_is_dropped_once_with_one_console_report() {
    let fixture = Fixture::new(&[]);
    let user = tempfile::tempdir().unwrap();
    let paths = AcaciaPaths::from_root(user.path());
    let location =
        crate::managed_editor::EditorWindowStateLocation::for_project(&paths, fixture.project.path()).unwrap();
    let file = std::path::Path::new(&location.file);
    crate::managed_editor::write_rust_window_state(&location, "Linked", &serde_json::json!({"windows": []})).unwrap();
    let mut unsupported_version = std::fs::read(file).unwrap();
    let version = u16::from_le_bytes(unsupported_version[4..6].try_into().unwrap());
    unsupported_version[4..6].copy_from_slice(&(version + 1).to_le_bytes());
    // The last pass keeps the file the previous session saved over the
    // unsupported one, so a dropped layout is reported only once.
    for bytes in [Some(b"corrupt".to_vec()), Some(unsupported_version), None] {
        let expected_reports = usize::from(bytes.is_some());
        if let Some(bytes) = bytes {
            std::fs::write(file, bytes).unwrap();
        }
        let session = services(&fixture, &paths);
        fixture.install(&session);
        let snapshot = session.session().borrow().snapshot();
        let reports: Vec<_> = snapshot
            .console_entries
            .iter()
            .filter(|entry| entry.message.contains("window state could not be loaded"))
            .collect();
        assert_eq!(reports.len(), expected_reports, "{reports:?}");
        assert!(
            session
                .call_rust_editor(
                    crate::managed_editor::ExtensionProvider::Linked,
                    "windowSnapshot",
                    serde_json::Value::Null
                )
                .unwrap()["open"]
                .as_object()
                .unwrap()
                .is_empty()
        );
        session.shutdown_with_host();
    }
}

#[test]
fn mixed_providers_report_a_bad_shared_state_file_only_once() {
    use tracing_subscriber::layer::SubscriberExt;
    let fixture = Fixture::new(&[]);
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let user = tempfile::tempdir().unwrap();
    let paths = AcaciaPaths::from_root(user.path());
    let location =
        crate::managed_editor::EditorWindowStateLocation::for_project(&paths, fixture.project.path()).unwrap();
    let file = std::path::Path::new(&location.file);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, b"corrupt").unwrap();
    let session = services(&fixture, &paths);
    let (sender, receiver) = acacia_console::LogCollector::channel();
    let mut logs = crate::logs::LogService::new(receiver);
    let subscriber = tracing_subscriber::registry().with(acacia_console::ConsoleTracingLayer::new(sender));
    let _subscriber = acacia_tracing_test_support::set_subscriber(subscriber);
    initialize(&fixture, &session);
    logs.drain_into(&mut session.session().borrow_mut(), 1024);
    let snapshot = session.session().borrow().snapshot();
    let reports: Vec<_> = snapshot
        .console_entries
        .iter()
        .filter(|entry| entry.message.contains("window state could not be loaded"))
        .collect();
    session.shutdown_with_host();
    assert_eq!(reports.len(), 1, "{reports:?}");
}

#[test]
fn corrupt_state_and_managed_entry_warnings_reach_console_without_linked_plugins() {
    use sha2::{Digest, Sha256};

    let fixture = Fixture::new(&[]);
    let _lock = MANAGED_TEST_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let user = tempfile::tempdir().unwrap();
    let paths = AcaciaPaths::from_root(user.path());
    let location =
        crate::managed_editor::EditorWindowStateLocation::for_project(&paths, fixture.project.path()).unwrap();
    let file = std::path::Path::new(&location.file);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();

    // Part A: corrupt envelope in a C#-only project (no linked plugins, no tracing subscriber).
    std::fs::write(file, b"corrupt-csharp-only").unwrap();
    let session = services(&fixture, &paths);
    session
        .initialize_extensions_with(true, &|_| {}, &|| Ok(Default::default()))
        .unwrap();
    let quarantined = std::path::PathBuf::from(format!("{}.corrupt", location.file));
    assert!(!file.exists(), "corrupt window-state.bin must be quarantined");
    assert_eq!(std::fs::read(&quarantined).unwrap(), b"corrupt-csharp-only");
    let snapshot = session.session().borrow().snapshot();
    let reports: Vec<_> = snapshot
        .console_entries
        .iter()
        .filter(|entry| entry.message.contains("window state could not be loaded"))
        .collect();
    session.shutdown_with_host();
    assert_eq!(
        reports.len(),
        1,
        "C#-only project must report corrupt window-state.bin once in Console: {reports:?}"
    );

    // Part B: valid envelope with a bad CoreClr entry payload reaches Console without tracing.
    let mut body = Vec::new();
    let push_string = |buf: &mut Vec<u8>, value: &str| {
        let mut len = value.len();
        loop {
            let mut byte = (len & 0x7f) as u8;
            len >>= 7;
            if len != 0 {
                byte |= 0x80;
            }
            buf.push(byte);
            if len == 0 {
                break;
            }
        }
        buf.extend_from_slice(value.as_bytes());
    };
    push_string(&mut body, &location.project_identity);
    body.extend_from_slice(&1u32.to_le_bytes());
    push_string(&mut body, "CoreClr");
    push_string(&mut body, "broken.managed");
    push_string(&mut body, "broken.managed");
    push_string(&mut body, "BrokenWindow");
    body.extend_from_slice(&4u32.to_le_bytes());
    body.extend_from_slice(b"BAD!");
    let mut envelope = Vec::new();
    envelope.extend_from_slice(b"AEWS");
    envelope.extend_from_slice(&0u16.to_le_bytes());
    envelope.extend_from_slice(&0u16.to_le_bytes());
    envelope.extend_from_slice(&(body.len() as u32).to_le_bytes());
    envelope.extend_from_slice(&body);
    envelope.extend_from_slice(&Sha256::digest(&body));
    std::fs::write(file, &envelope).unwrap();

    let session = services(&fixture, &paths);
    session
        .initialize_extensions_with(true, &|_| {}, &|| Ok(Default::default()))
        .unwrap();
    let snapshot = session.session().borrow().snapshot();
    let reports: Vec<_> = snapshot
        .console_entries
        .iter()
        .filter(|entry| {
            entry.message.contains("window state could not be loaded") && entry.message.contains("broken.managed")
        })
        .collect();
    session.shutdown_with_host();
    assert_eq!(
        reports.len(),
        1,
        "managed per-entry window state warning must reach session Console: {reports:?}"
    );
}
