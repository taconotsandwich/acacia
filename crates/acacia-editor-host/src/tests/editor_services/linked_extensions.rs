//! A package editor linked into the editor: these declarations compile into
//! this test binary, so a linked session started with this crate's plugin
//! runs them in process.

use std::{cell::RefCell, collections::BTreeSet, rc::Rc};

use acacia_editor::state::ToolIcon;
use acacia_editor_rs::{
    EditorContext, EditorEventKind, json, menu_item, on_code_initializing, on_code_loaded, on_code_unloading,
};

use acacia_editor_rs::LinkedEditors;

use super::EditorServices;
use crate::managed_editor::ExtensionProvider;

// A package editor crate whose build script embeds its UI documents.
extern crate acacia_package_editor_fixture;

/// The plugin name this crate's linked declarations carry.
const PLUGIN: &str = "acacia_editor_host";
/// The plugin of `acacia-package-editor-fixture`.
pub(crate) const FIXTURE_PLUGIN: &str = "acacia_package_editor_fixture";
const STAMP: &str = "fixture-package.stamp";
const STAMP_ICON: &str = "package://fixture-package/icons/stamp.png";
const COMMAND: &str = "menu:Linked Fixture/Record";

thread_local! {
    // The linked code runs on the thread that drives its session.
    static CALLS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn record(name: &str) {
    CALLS.with(|calls| calls.borrow_mut().push(name.into()));
}

fn calls() -> Vec<String> {
    CALLS.with(|calls| calls.borrow().clone())
}

#[on_code_loaded]
fn linked_loaded() {
    record("loaded");
}

#[on_code_initializing]
fn linked_initializing() {
    let editor = EditorContext::current().unwrap();
    let selected = editor
        .invoke("Acacia.Editor.Session.Selection.Nodes", json!({}))
        .unwrap();
    assert!(selected.is_array());
    editor
        .events
        .subscribe(EditorEventKind::SelectionChanged, |_| record("selection"))
        .unwrap();
    record("initialized");
}

#[on_code_unloading]
fn linked_unloading() {
    record("unloading");
}

#[menu_item("Linked Fixture/Record")]
fn linked_menu() {
    record("menu");
}

fn services(project: &std::path::Path) -> Rc<EditorServices> {
    crate::initialize_editor_registry();
    std::fs::write(
        project.join("linked-editor.acaprj"),
        "[project]\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("linked-editor", project.display().to_string(), "ready");
    state.new_world("assets/worlds/main.acacia");
    crate::editor_services::fixture::services_for_session(acacia_editor::session::EditorSession::from_state(state))
}

fn install(services: &Rc<EditorServices>, project: &std::path::Path, linked: &[&str]) {
    let linked = crate::managed_editor::LinkedDeclarations::of(
        services.linked_editor.as_deref().unwrap(),
        linked.iter().map(|name| (*name).to_owned()).collect(),
    )
    .unwrap();
    let _host = services.extension_scope();
    let loaded = crate::managed_editor::load_project_startup_declarations(
        project,
        None,
        None,
        None,
        &linked,
        crate::managed_editor::ReloadHooks {
            before_stop: &|| services.retire_asset_previews(),
            retire_rust: &|| services.retire_rust_editor_for_reload(),
            replace_native_plugins: &crate::managed_editor::NativeLibraries::new,
        },
    )
    .unwrap();
    services.install_extensions(loaded).unwrap();
}

#[test]
fn linked_package_editors_run_in_process_only_for_their_plugins() {
    let project = tempfile::tempdir().unwrap();
    let services = services(project.path());

    install(&services, project.path(), &[]);
    assert!(calls().is_empty());
    assert!(services.extension_command_availability(COMMAND).is_err());
    assert!(services.rust_providers().is_empty());

    install(&services, project.path(), &[PLUGIN]);
    assert_eq!(calls(), ["loaded", "initialized"]);
    assert_eq!(services.rust_providers(), [ExtensionProvider::Linked]);
    assert_eq!(
        services.extension_invocations.borrow().command(COMMAND),
        Ok(ExtensionProvider::Linked)
    );
    services.execute_extension_command(COMMAND).unwrap();
    {
        let _host = services.extension_scope();
        assert!(services.session().borrow_mut().create_node().is_success());
        services.deliver_editor_events();
        services.deliver_editor_events();
    }
    assert_eq!(calls(), ["loaded", "initialized", "menu", "selection"]);

    install(&services, project.path(), &[]);
    assert_eq!(calls().last().unwrap(), "unloading");
    assert!(services.extension_command_availability(COMMAND).is_err());
    assert!(services.rust_providers().is_empty());
    services.shutdown_with_host();
}

#[test]
fn a_linked_session_restarts_with_each_extension_reload() {
    let project = tempfile::tempdir().unwrap();
    let services = services(project.path());
    install(&services, project.path(), &[PLUGIN]);
    install(&services, project.path(), &[PLUGIN]);
    assert_eq!(calls(), ["loaded", "initialized", "unloading", "loaded", "initialized"]);
    services.execute_extension_command(COMMAND).unwrap();
    services.shutdown_with_host();
    assert_eq!(calls().last().unwrap(), "unloading");
    assert!(services.rust_providers().is_empty());
}

/// Registers `LinkedPackageEditor` entries for `project_linked_plugins` tests.
pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(acacia_editor_protocol::LinkedPackageEditor {
        plugin: "acacia_persistence_editor",
    });
    registry.add(acacia_editor_protocol::LinkedPackageEditor {
        plugin: "acacia_behavior_editor",
    });
}

struct StubLinkedEditors {
    plugins: BTreeSet<&'static str>,
}

impl LinkedEditors for StubLinkedEditors {
    fn plugins(&self) -> BTreeSet<&'static str> {
        self.plugins.clone()
    }

    fn declarations(&self, _: &BTreeSet<String>) -> Result<serde_json::Value, acacia_editor_rs::LinkedEditorError> {
        unreachable!("declarations are not queried by project_linked_plugins")
    }

    fn initialize(
        &self,
        _: &BTreeSet<String>,
        _: Option<&std::path::Path>,
        _: &serde_json::Value,
        _: acacia_editor_rs::CodeLoadReason,
        _: Box<
            dyn Fn(
                acacia_editor_rs::native::HostRequest,
            ) -> Result<serde_json::Value, acacia_editor_protocol::EditorHostError>,
        >,
    ) -> Result<serde_json::Value, acacia_editor_rs::LinkedEditorError> {
        unreachable!("initialize is not called by project_linked_plugins")
    }

    fn is_running(&self) -> bool {
        false
    }

    fn call(&self, _: &str, _: &serde_json::Value) -> Result<serde_json::Value, acacia_editor_rs::LinkedEditorError> {
        unreachable!("call is not invoked by project_linked_plugins")
    }

    fn package_asset(
        &self,
        _: &BTreeSet<String>,
        _: &str,
    ) -> Result<&'static [u8], acacia_editor_rs::PackageAssetError> {
        unreachable!("package_asset is not invoked by project_linked_plugins")
    }

    fn shutdown(&self, _: acacia_editor_rs::CodeUnloadReason) -> serde_json::Value {
        serde_json::Value::Null
    }
}

#[test]
fn a_project_runs_the_package_editors_this_editor_links() {
    let wanted: BTreeSet<String> = [
        PLUGIN,
        FIXTURE_PLUGIN,
        "acacia_registry_only_editor",
        "acacia_absent_editor",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let linked = acacia_editor_rs::LinkedEditorSession::default();
    let registered = [
        acacia_editor_protocol::LinkedPackageEditor { plugin: FIXTURE_PLUGIN },
        acacia_editor_protocol::LinkedPackageEditor {
            plugin: "acacia_registry_only_editor",
        },
    ];
    let (active, missing) = super::linked_plugins(wanted, &linked.plugins(), &registered);
    assert_eq!(active, BTreeSet::from([PLUGIN.to_owned(), FIXTURE_PLUGIN.to_owned()]));
    assert_eq!(missing, BTreeSet::from(["acacia_absent_editor".to_owned()]));
}

#[test]
fn registered_package_editors_suppress_missing_warnings_without_entering_active_sdk_plugins() {
    let project = tempfile::tempdir().unwrap();
    crate::initialize_editor_registry();
    std::fs::write(
        project.path().join("linked-registry.acaprj"),
        concat!(
            "[project]\n",
            "[engine.packages]\n",
            "enabled = [\"acacia-persistence\", \"acacia-behavior\", \"acacia-input\"]\n",
        ),
    )
    .unwrap();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("linked-registry", project.path().display().to_string(), "ready");
    state.new_world("assets/worlds/main.acacia");
    let services =
        crate::editor_services::fixture::services_for_session(acacia_editor::session::EditorSession::from_state(state));

    // `acacia_persistence_editor` is registered only as `LinkedPackageEditor`.
    // `acacia_behavior_editor` is registered as `LinkedPackageEditor` and in `linked.plugins()`.
    // `acacia_zone_editor` (from required `acacia-core`) is only in `linked.plugins()`.
    // `acacia_input_editor` is in neither set.
    let linked = StubLinkedEditors {
        plugins: BTreeSet::from(["acacia_behavior_editor", "acacia_zone_editor"]),
    };
    let active = services.project_linked_plugins(&linked);
    assert_eq!(
        active,
        BTreeSet::from(["acacia_behavior_editor".to_owned(), "acacia_zone_editor".to_owned()])
    );

    let snapshot = services.session().borrow().snapshot();
    let warnings: Vec<_> = snapshot
        .console_entries
        .iter()
        .filter(|entry| entry.source == "Rust editor extensions")
        .map(|entry| (entry.level, entry.message.as_str(), entry.source.as_str()))
        .collect();
    assert_eq!(
        warnings,
        [(
            acacia_editor::state::ConsoleLevel::Warn,
            "The package editor 'acacia_input_editor' of an enabled package is not part of this editor build.",
            "Rust editor extensions",
        )]
    );
}

#[test]
fn a_project_with_only_required_packages_runs_only_linked_core_editor_crates() {
    let project = tempfile::tempdir().unwrap();
    let services = services(project.path());
    let linked = services.linked_declarations().unwrap();
    assert!(linked.plugins.is_empty());
    assert_eq!(linked.document, Default::default());
    let snapshot = services.session().borrow().snapshot();
    // `acacia-core` (always required) owns `acacia-zone-editor`, which is not
    // linked into `acacia-editor-host`'s own test binary; no optional package
    // editor runs or reports missing.
    assert!(
        snapshot
            .console_entries
            .iter()
            .filter(|entry| entry.message.contains("package editor"))
            .all(|entry| entry.message.contains("acacia_zone_editor")),
        "{:?}",
        snapshot.console_entries
    );
}

#[test]
fn a_package_tool_shows_the_icon_its_package_editor_embeds() {
    let project = tempfile::tempdir().unwrap();
    let services = services(project.path());
    install(&services, project.path(), &[FIXTURE_PLUGIN]);
    let snapshot = services.session().borrow().snapshot();
    let icon = &snapshot.tools.get(STAMP).unwrap().icon;
    let ToolIcon::Embedded { path, bytes } = icon else {
        panic!("{icon:?}");
    };
    assert_eq!(path, STAMP_ICON);
    assert!(bytes.starts_with(b"\x89PNG"));

    install(&services, project.path(), &[]);
    assert!(services.session().borrow().snapshot().tools.get(STAMP).is_none());
    services.shutdown_with_host();
}

#[test]
fn a_tool_icon_no_running_package_editor_embeds_shows_the_default_icon() {
    let project = tempfile::tempdir().unwrap();
    let services = services(project.path());
    let declarations = serde_json::from_value(json!({"tools": [
        {"id": "game.stamp", "displayName": "Stamp", "icon": STAMP_ICON, "order": 0}
    ]}))
    .unwrap();
    let mut session = services.session().borrow_mut();
    crate::managed_editor::apply_declared_tools(&mut session, &declarations, &|_| None);
    let snapshot = session.snapshot();
    assert_eq!(snapshot.tools.get("game.stamp").unwrap().icon, ToolIcon::Default);
    assert!(
        snapshot
            .console_entries
            .iter()
            .any(|entry| entry.message.contains(STAMP_ICON) && entry.message.contains("package editor")),
        "{:?}",
        snapshot.console_entries
    );
}
