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
