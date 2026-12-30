use std::path::PathBuf;

use super::linked_tests::FIXTURE_PLUGIN;
use super::*;

#[path = "rust_extensions/commands.rs"]
mod commands;
#[path = "rust_extensions/gizmos.rs"]
mod gizmos;
#[path = "rust_extensions/inspectors.rs"]
mod inspectors;
#[path = "rust_extensions/processors.rs"]
mod processors;
#[path = "rust_extensions/settings_pages.rs"]
mod settings_pages;
#[path = "rust_extensions/tools.rs"]
mod tools;
#[path = "rust_extensions/window_restart.rs"]
mod window_restart;
#[path = "rust_extensions/windows.rs"]
mod windows;

/// A project whose editor runs the fixture package editor
/// `acacia-package-editor-fixture`, with the parts of it a test drives
/// turned on. Its extensions log to the project's `calls.txt`, each line
/// under the revision of the session that ran it.
struct Fixture {
    project: tempfile::TempDir,
    log: PathBuf,
}

impl Fixture {
    fn new(parts: &[&str]) -> Self {
        let project = tempfile::tempdir().unwrap();
        std::fs::write(
            project.path().join("rust-editor.acaprj"),
            "[project]\n[engine.packages]\nenabled = []\n",
        )
        .unwrap();
        std::fs::write(project.path().join("fixture-parts"), parts.join("\n")).unwrap();
        let log = project.path().join("calls.txt");
        Self { project, log }
    }

    /// Have the sessions that start from now on log as `revision`.
    fn revise(&self, revision: &str) {
        std::fs::write(self.project.path().join("revision"), revision).unwrap();
    }

    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(&self.log)
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn services(&self) -> std::rc::Rc<EditorServices> {
        crate::initialize_editor_registry();
        let mut state = acacia_editor::state::EditorState::default();
        state.set_project("rust-editor", self.project.path().display().to_string(), "ready");
        state.new_world("assets/worlds/main.acacia");
        crate::editor_services::fixture::services_for_session(acacia_editor::session::EditorSession::from_state(state))
    }

    /// What the fixture package editor declares, for a load of `services`.
    fn linked(&self, services: &EditorServices) -> crate::managed_editor::LinkedDeclarations {
        crate::managed_editor::LinkedDeclarations::of(
            services.linked_editor.as_deref().unwrap(),
            [FIXTURE_PLUGIN.to_owned()].into(),
        )
        .unwrap()
    }

    fn install(&self, services: &std::rc::Rc<EditorServices>) {
        crate::editor_services::fixture::install_linked_editors(services, self.project.path(), &[FIXTURE_PLUGIN]);
    }
}

#[test]
fn a_rust_editor_result_puts_each_failure_or_its_error_in_the_console() {
    let services = crate::editor_services::fixture::services_for_session(
        acacia_editor::session::EditorSession::from_state(acacia_editor::state::EditorState::default()),
    );
    let before = services.session().borrow().snapshot().console_entries.len();

    services.report_rust_result(Ok(serde_json::json!(["a window failed", "a panel failed"])));
    services.report_rust_result(Err("the package editor session stopped".to_string()));
    services.report_rust_result(Ok(serde_json::json!([])));

    let entries: Vec<_> = services.session().borrow().snapshot().console_entries[before..]
        .iter()
        .map(|entry| (entry.level, entry.message.clone(), entry.source.clone()))
        .collect();
    let error = |message: &str| {
        (
            acacia_editor::state::ConsoleLevel::Error,
            message.to_owned(),
            "Rust editor extensions".to_owned(),
        )
    };
    assert_eq!(
        entries,
        [
            error("a window failed"),
            error("a panel failed"),
            error("the package editor session stopped"),
        ]
    );
}

#[test]
fn a_package_editor_runs_its_hooks_and_events_and_restarts_on_reload() {
    let fixture = Fixture::new(&[]);
    let services = fixture.services();
    fixture.install(&services);
    assert_eq!(fixture.calls(), ["first:loaded", "first:initialized"]);
    {
        let _host = services.extension_scope();
        services
            .editor_events
            .run_hooks(PlayModeHook::ExitingEditMode, services.session());
        assert!(services.session().borrow_mut().create_node().is_success());
        services.deliver_editor_events();
        services.deliver_editor_events();
    }
    assert_eq!(
        fixture.calls(),
        [
            "first:loaded",
            "first:initialized",
            "first:exitingEditMode",
            "first:selection"
        ]
    );

    fixture.revise("second");
    fixture.install(&services);
    {
        let _host = services.extension_scope();
        services.session().borrow_mut().clear_selection();
        services.deliver_editor_events();
    }
    assert_eq!(
        &fixture.calls()[4..],
        [
            "first:deinitializing",
            "first:unloading",
            "second:loaded",
            "second:initialized",
            "second:selection"
        ]
    );
    services.shutdown_with_host();
    assert_eq!(&fixture.calls()[9..], ["second:deinitializing", "second:unloading"]);
}

#[test]
fn failing_menu_validator_does_not_loop_across_deliveries() {
    for subscribed_console in [false, true] {
        let session = Rc::new(RefCell::new(acacia_editor::session::EditorSession::new()));
        let managed = Rc::new(crate::test_support::editor_events::Recorder::with_failures(
            &session, true,
        ));
        if !subscribed_console {
            managed.unsubscribe_all();
        }
        let events = crate::editor_events::EditorEvents::default();
        let code = ExtensionEditorCode {
            managed: Some(managed.clone()),
            rust: Vec::new(),
            invocations: Default::default(),
            native: Default::default(),
            session: Rc::downgrade(&session),
        };
        events.connect(Rc::new(code), &session.borrow());
        events.deliver(&session);
        assert_eq!(managed.menu_reads.get(), 1);

        // Subsequent deliveries with no authoring change must not re-run the failing validator.
        for _ in 0..4 {
            events.deliver(&session);
        }
        assert_eq!(
            managed.menu_reads.get(),
            1,
            "failing validator error must not re-run validators (subscribed_console={subscribed_console})"
        );
        let errors: Vec<_> = session
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .filter(|entry| entry.message.contains("Editor menu validators could not be read"))
            .map(|entry| entry.message.clone())
            .collect();
        assert_eq!(errors.len(), 1, "expected 1 validator error, got {errors:?}");
    }
}

#[test]
fn new_managed_console_subscriber_preserves_pending_entries_for_existing_rust_subscriber() {
    use acacia_editor_protocol::{EditorHostError, events::EditorEventKind};
    use acacia_editor_rs::{LinkedEditorError, LinkedEditors, PackageAssetError, native::HostRequest};

    struct ConsoleSubscribingLinked {
        heard: RefCell<Vec<String>>,
    }

    impl LinkedEditors for ConsoleSubscribingLinked {
        fn plugins(&self) -> BTreeSet<&'static str> {
            BTreeSet::new()
        }

        fn declarations(&self, _plugins: &BTreeSet<String>) -> Result<Value, LinkedEditorError> {
            Ok(serde_json::json!({}))
        }

        fn initialize(
            &self,
            _plugins: &BTreeSet<String>,
            _project: Option<&std::path::Path>,
            _state: &Value,
            _reason: acacia_editor_rs::CodeLoadReason,
            _host: Box<dyn Fn(HostRequest) -> Result<Value, EditorHostError>>,
        ) -> Result<Value, LinkedEditorError> {
            Ok(serde_json::json!([]))
        }

        fn is_running(&self) -> bool {
            true
        }

        fn subscribed_events(&self) -> u32 {
            EditorEventKind::ConsoleEntryReceived.bit()
        }

        fn call(&self, operation: &str, arguments: &Value) -> Result<Value, LinkedEditorError> {
            if operation == "event" && arguments["kind"] == "consoleEntryReceived" {
                if let Some(msg) = arguments["entry"]["message"].as_str() {
                    self.heard.borrow_mut().push(msg.to_owned());
                }
                return Ok(serde_json::json!([]));
            }
            if operation == "disabledCommands" {
                return Ok(serde_json::json!({"disabled": [], "failures": []}));
            }
            Ok(serde_json::json!([]))
        }

        fn package_asset(&self, _plugins: &BTreeSet<String>, uri: &str) -> Result<&'static [u8], PackageAssetError> {
            Err(PackageAssetError::NotEmbedded { uri: uri.to_owned() })
        }

        fn shutdown(&self, _reason: acacia_editor_rs::CodeUnloadReason) -> Value {
            serde_json::json!([])
        }
    }

    let linked = Rc::new(ConsoleSubscribingLinked {
        heard: RefCell::new(Vec::new()),
    });
    let services = crate::editor_services::fixture::services_for_session(acacia_editor::session::EditorSession::new());
    let managed = Rc::new(crate::test_support::editor_events::Recorder::with_failures(
        services.session(),
        false,
    ));
    managed.unsubscribe_all();
    let code = ExtensionEditorCode {
        managed: Some(managed),
        rust: vec![RustEditor::linked(linked.clone())],
        invocations: Default::default(),
        native: Default::default(),
        session: Rc::downgrade(services.session()),
    };
    services
        .editor_events
        .connect(Rc::new(code), &services.session().borrow());
    crate::managed_editor::live_host::notify_event_subscriptions_for_test(0);

    {
        let _host = services.extension_scope();
        services.deliver_editor_events();

        // Entry pushed while Rust is already subscribed to ConsoleEntryReceived.
        services
            .session()
            .borrow_mut()
            .push_console_entry(acacia_editor::state::ConsoleEntry::info("waiting for rust", "test"));

        // C# now subscribes to ConsoleEntryReceived before delivery runs.
        crate::managed_editor::live_host::notify_event_subscriptions_for_test(
            EditorEventKind::ConsoleEntryReceived.bit(),
        );
        services.deliver_editor_events();
    }

    crate::managed_editor::live_host::notify_event_subscriptions_for_test(0);
    assert_eq!(
        *linked.heard.borrow(),
        ["waiting for rust"],
        "new C# ConsoleEntryReceived subscriber must not drop entries pending for existing Rust subscribers"
    );
    services.shutdown();

    // When no Rust or native subscriber is subscribed to ConsoleEntryReceived,
    // a new C# subscriber still seeds the console sequence to skip backlog.
    let unsubscribed_services =
        crate::editor_services::fixture::services_for_session(acacia_editor::session::EditorSession::new());
    let managed_recorder = Rc::new(crate::test_support::editor_events::Recorder::with_failures(
        unsubscribed_services.session(),
        false,
    ));
    managed_recorder.unsubscribe_all();
    let code = ExtensionEditorCode {
        managed: Some(managed_recorder.clone()),
        rust: Vec::new(),
        invocations: Default::default(),
        native: Default::default(),
        session: Rc::downgrade(unsubscribed_services.session()),
    };
    unsubscribed_services
        .editor_events
        .connect(Rc::new(code), &unsubscribed_services.session().borrow());
    crate::managed_editor::live_host::notify_event_subscriptions_for_test(0);
    {
        let _host = unsubscribed_services.extension_scope();
        unsubscribed_services.deliver_editor_events();
        unsubscribed_services
            .session()
            .borrow_mut()
            .push_console_entry(acacia_editor::state::ConsoleEntry::info("backlog skipped", "test"));
        crate::managed_editor::live_host::notify_event_subscriptions_for_test(
            EditorEventKind::ConsoleEntryReceived.bit(),
        );
        managed_recorder.subscribe(EditorEventKind::ConsoleEntryReceived);
        unsubscribed_services.deliver_editor_events();
    }
    crate::managed_editor::live_host::notify_event_subscriptions_for_test(0);
    assert!(
        managed_recorder.take().is_empty(),
        "first ConsoleEntryReceived subscriber must seed sequence and skip pre-subscription backlog"
    );
    unsubscribed_services.shutdown();
}

#[test]
fn rust_linked_editors_receive_initial_reload_fallback_and_shutdown_reasons() {
    use acacia_editor_protocol::EditorHostError;
    use acacia_editor_rs::native::HostRequest;
    use acacia_editor_rs::{CodeLoadReason, CodeUnloadReason, LinkedEditorError, LinkedEditors, PackageAssetError};
    use std::cell::Cell;

    struct RecordingLinked {
        running: Cell<bool>,
        events: RefCell<Vec<String>>,
    }

    impl LinkedEditors for RecordingLinked {
        fn plugins(&self) -> BTreeSet<&'static str> {
            BTreeSet::from(["sample"])
        }

        fn declarations(&self, _plugins: &BTreeSet<String>) -> Result<Value, LinkedEditorError> {
            Ok(serde_json::json!({}))
        }

        fn initialize(
            &self,
            _plugins: &BTreeSet<String>,
            _project: Option<&std::path::Path>,
            _state: &Value,
            reason: CodeLoadReason,
            _host: Box<dyn Fn(HostRequest) -> Result<Value, EditorHostError>>,
        ) -> Result<Value, LinkedEditorError> {
            self.running.set(true);
            self.events.borrow_mut().push(format!("init:{reason:?}"));
            Ok(serde_json::json!([]))
        }

        fn is_running(&self) -> bool {
            self.running.get()
        }

        fn call(&self, operation: &str, _arguments: &Value) -> Result<Value, LinkedEditorError> {
            if operation == "windowCapture" {
                return Ok(serde_json::json!({ "failures": [] }));
            }
            Ok(serde_json::json!([]))
        }

        fn package_asset(&self, _plugins: &BTreeSet<String>, uri: &str) -> Result<&'static [u8], PackageAssetError> {
            Err(PackageAssetError::NotEmbedded { uri: uri.to_owned() })
        }

        fn shutdown(&self, reason: CodeUnloadReason) -> Value {
            self.running.set(false);
            self.events.borrow_mut().push(format!("shutdown:{reason:?}"));
            serde_json::json!([])
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().canonicalize().unwrap();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("RustReasons", project.display().to_string(), "Ready");
    let linked = Rc::new(RecordingLinked {
        running: Cell::new(false),
        events: RefCell::new(Vec::new()),
    });
    let (_, logs) = acacia_console::LogCollector::channel();
    let services = Rc::new(
        EditorServices::new(crate::editor_services::EditorServiceInputs {
            session: Rc::new(RefCell::new(acacia_editor::session::EditorSession::from_state(state))),
            managed_editor: Rc::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            world_views: None,
            logs,
        })
        .unwrap()
        .with_linked_editors(linked.clone()),
    );
    let plugins = BTreeSet::from(["sample".to_owned()]);
    let empty = BTreeSet::new();

    // 1. Opening with empty plugins (broken/no code), then first load -> Initial.
    services.replace_rust_editor(&empty, None);
    services.replace_rust_editor(&plugins, None);
    // 2. Reload -> retire sends Reload, re-init sends Reload.
    services.retire_rust_editor_for_reload().unwrap();
    services.replace_rust_editor(&plugins, None);
    // 3. Reload fallback (retire + empty built-in) -> recovery sends Reload.
    services.retire_rust_editor_for_reload().unwrap();
    services.replace_rust_editor(&empty, None);
    services.replace_rust_editor(&plugins, None);
    // 4. Shutdown -> sends Shutdown and resets so a later load starts Initial.
    services.shutdown_rust_editor();
    services.replace_rust_editor(&plugins, None);
    // 5. Switching to another project then retiring for reload must send
    //    Shutdown to the outgoing project and Initial to the new project.
    let dir_b = tempfile::tempdir().unwrap();
    let project_b = dir_b.path().canonicalize().unwrap();
    let mut state_b = acacia_editor::state::EditorState::default();
    state_b.set_project("RustReasonsB", project_b.display().to_string(), "Ready");
    *services.session().borrow_mut() = acacia_editor::session::EditorSession::from_state(state_b);
    services.retire_rust_editor_for_reload().unwrap();
    services.replace_rust_editor(&plugins, None);
    services.shutdown_rust_editor();

    assert_eq!(
        *linked.events.borrow(),
        [
            "init:Initial",
            "shutdown:Reload",
            "init:Reload",
            "shutdown:Reload",
            "init:Reload",
            "shutdown:Shutdown",
            "init:Initial",
            "shutdown:Shutdown",
            "init:Initial",
            "shutdown:Shutdown",
        ]
    );
}

#[test]
fn replace_rust_editor_saves_outgoing_project_state_to_its_own_file_on_switch() {
    use acacia_editor_protocol::EditorHostError;
    use acacia_editor_rs::native::{HostRequest, SavedWindow};
    use acacia_editor_rs::{CodeLoadReason, CodeUnloadReason, LinkedEditorError, LinkedEditors, PackageAssetError};
    use std::cell::Cell;

    struct StatefulLinked {
        running: Cell<bool>,
        capture: RefCell<Vec<SavedWindow>>,
        events: RefCell<Vec<String>>,
    }

    impl LinkedEditors for StatefulLinked {
        fn plugins(&self) -> BTreeSet<&'static str> {
            BTreeSet::from(["sample"])
        }

        fn declarations(&self, _plugins: &BTreeSet<String>) -> Result<Value, LinkedEditorError> {
            Ok(serde_json::json!({}))
        }

        fn initialize(
            &self,
            _plugins: &BTreeSet<String>,
            _project: Option<&std::path::Path>,
            state: &Value,
            reason: CodeLoadReason,
            _host: Box<dyn Fn(HostRequest) -> Result<Value, EditorHostError>>,
        ) -> Result<Value, LinkedEditorError> {
            self.running.set(true);
            let count = state["windows"].as_array().map_or(0, Vec::len);
            self.events.borrow_mut().push(format!("init:{reason:?}:{count}"));
            Ok(serde_json::json!([]))
        }

        fn is_running(&self) -> bool {
            self.running.get()
        }

        fn call(&self, operation: &str, _arguments: &Value) -> Result<Value, LinkedEditorError> {
            if operation == "windowCapture" {
                return Ok(serde_json::json!({
                    "windows": *self.capture.borrow(),
                    "failures": [],
                }));
            }
            Ok(serde_json::json!([]))
        }

        fn package_asset(&self, _plugins: &BTreeSet<String>, uri: &str) -> Result<&'static [u8], PackageAssetError> {
            Err(PackageAssetError::NotEmbedded { uri: uri.to_owned() })
        }

        fn shutdown(&self, reason: CodeUnloadReason) -> Value {
            self.running.set(false);
            self.events.borrow_mut().push(format!("shutdown:{reason:?}"));
            serde_json::json!([])
        }
    }

    let user = tempfile::tempdir().unwrap();
    let paths = acacia_paths::AcaciaPaths::from_root(user.path());
    let dir_a = tempfile::tempdir().unwrap();
    let project_a = dir_a.path().canonicalize().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let project_b = dir_b.path().canonicalize().unwrap();

    let mut state_a = acacia_editor::state::EditorState::default();
    state_a.set_project("ProjectA", project_a.display().to_string(), "Ready");
    let saved_a = SavedWindow {
        id: "sample.project-a".into(),
        declaration_id: "sample.project-a".into(),
        fields: acacia_binary::binary_value::encode_table(&acacia_binary::Table::new()).unwrap(),
        title: "Project A".into(),
        min_size: [100.0, 100.0],
        max_size: [None, None],
        unsaved: false,
        update_interval: std::time::Duration::from_millis(100),
    };
    let linked = Rc::new(StatefulLinked {
        running: Cell::new(false),
        capture: RefCell::new(vec![saved_a]),
        events: RefCell::new(Vec::new()),
    });
    let (_, logs) = acacia_console::LogCollector::channel();
    let services = Rc::new(
        EditorServices::new(crate::editor_services::EditorServiceInputs {
            session: Rc::new(RefCell::new(acacia_editor::session::EditorSession::from_state(state_a))),
            managed_editor: Rc::default(),
            dock: acacia_editor::dock::controller::DockState::with_paths(paths.clone()),
            world_views: None,
            logs,
        })
        .unwrap()
        .with_linked_editors(linked.clone()),
    );
    let plugins = BTreeSet::from(["sample".to_owned()]);

    // Start project A's editor with open window state.
    services.replace_rust_editor(&plugins, None);

    // Switch directly to project B without calling retire_rust_editor_for_reload.
    let mut state_b = acacia_editor::state::EditorState::default();
    state_b.set_project("ProjectB", project_b.display().to_string(), "Ready");
    *services.session().borrow_mut() = acacia_editor::session::EditorSession::from_state(state_b);
    services.replace_rust_editor(&plugins, None);

    let loc_a = crate::managed_editor::EditorWindowStateLocation::for_project(&paths, &project_a).unwrap();
    let loc_b = crate::managed_editor::EditorWindowStateLocation::for_project(&paths, &project_b).unwrap();
    assert!(
        std::path::Path::new(&loc_a.file).is_file(),
        "project A's window state must be saved to project A's file"
    );
    let (read_a, failures_a) = crate::managed_editor::read_rust_window_state(&loc_a, "Linked").unwrap();
    assert!(failures_a.is_empty(), "{failures_a:?}");
    let windows_a = read_a["windows"].as_array().unwrap();
    assert_eq!(windows_a.len(), 1);
    assert_eq!(windows_a[0]["id"], "sample.project-a");

    let (read_b, failures_b) = crate::managed_editor::read_rust_window_state(&loc_b, "Linked").unwrap();
    assert!(failures_b.is_empty(), "{failures_b:?}");
    assert!(
        read_b["windows"].as_array().unwrap().is_empty(),
        "project B's window-state file must contain nothing from project A: {read_b}"
    );
    assert_eq!(
        *linked.events.borrow(),
        ["init:Initial:0", "shutdown:Shutdown", "init:Initial:0"]
    );

    linked.capture.borrow_mut().clear();
    services.shutdown_rust_editor();
}
