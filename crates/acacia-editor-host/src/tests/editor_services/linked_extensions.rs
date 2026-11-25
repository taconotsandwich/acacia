//! A package editor linked into the editor: these declarations compile into
//! this test binary, so a linked session started with this crate's plugin
//! runs them in process.

use std::{cell::RefCell, collections::BTreeSet, rc::Rc};

use acacia_editor::state::ToolIcon;
use acacia_editor_rs::{EditorContext, EditorEventKind, json};
use acacia_script_rs::editor::{
    menu_item, on_code_initializing, on_code_loaded, on_code_unloading,
};

use acacia_editor_rs::LinkedEditors;

use super::EditorServices;
use crate::managed_editor::ExtensionProvider;

// A package editor crate whose build script embeds its UI documents.
extern crate acacia_package_editor_fixture;

/// The plugin name this crate's linked declarations carry.
const PLUGIN: &str = "acacia_editor_host";
const FIXTURE_PLUGIN: &str = "acacia_package_editor_fixture";
const FIXTURE_DOCUMENT: &str = "package://fixture-package/panel.html";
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
        .invoke("Acacia.Editor.World.Selection.Nodes", json!({}))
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
    std::fs::write(
        project.join("acacia.toml"),
        "[project]\nname = \"linked-editor\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("linked-editor", project.display().to_string(), "ready");
    state.new_world("assets/worlds/main.acacia");
    crate::editor_services::fixture::services_for_session(
        acacia_editor::session::EditorSession::from_state(state),
    )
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
        &|| services.retire_rust_editor_for_reload(),
        &crate::managed_editor::NativeLibraries::new,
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
    assert_eq!(
        calls(),
        [
            "loaded",
            "initialized",
            "unloading",
            "loaded",
            "initialized"
        ]
    );
    services.execute_extension_command(COMMAND).unwrap();
    services.shutdown_with_host();
    assert_eq!(calls().last().unwrap(), "unloading");
    assert!(services.rust_providers().is_empty());
}

#[test]
fn a_project_runs_the_package_editors_this_editor_links() {
    let wanted: BTreeSet<String> = [PLUGIN, "acacia_absent_editor"]
        .into_iter()
        .map(str::to_owned)
        .collect();
    let linked = acacia_editor_rs::LinkedEditorSession::default();
    let (active, missing) = super::linked_plugins(wanted, &linked.plugins());
    assert_eq!(active, BTreeSet::from([PLUGIN.to_owned()]));
    assert_eq!(missing, BTreeSet::from(["acacia_absent_editor".to_owned()]));
}

#[test]
fn a_project_whose_packages_have_no_editor_crates_runs_no_package_editors() {
    let project = tempfile::tempdir().unwrap();
    let services = services(project.path());
    let linked = services.linked_declarations().unwrap();
    assert!(linked.plugins.is_empty());
    assert_eq!(linked.document, Default::default());
    let snapshot = services.session().borrow().snapshot();
    assert!(
        snapshot
            .console_entries
            .iter()
            .all(|entry| !entry.message.contains("package editor")),
        "{:?}",
        snapshot.console_entries
    );
}

#[test]
fn a_package_document_loads_only_while_its_package_editor_runs() {
    let project = tempfile::tempdir().unwrap();
    let services = services(project.path());
    install(&services, project.path(), &[]);
    let error = services
        .load_window_document(FIXTURE_DOCUMENT, None)
        .err()
        .unwrap();
    assert!(error.contains("No package editor"), "{error}");

    let wanted = BTreeSet::from([FIXTURE_PLUGIN.to_owned()]);
    let (active, missing) =
        super::linked_plugins(wanted, &services.linked_editor.as_ref().unwrap().plugins());
    assert!(
        missing.is_empty(),
        "the linked asset-only package is available: {missing:?}"
    );
    let active: Vec<_> = active.iter().map(String::as_str).collect();
    install(&services, project.path(), &active);
    let (id, _) = services
        .load_window_document(FIXTURE_DOCUMENT, None)
        .unwrap()
        .unwrap();
    assert_eq!(id, acacia_core::AssetId::from_stable_name(FIXTURE_DOCUMENT));
    assert!(
        services
            .load_window_document(FIXTURE_DOCUMENT, Some((id, 0)))
            .unwrap()
            .is_none()
    );
    for missing in [
        "package://fixture-package/missing.html",
        "package://another-package/panel.html",
    ] {
        let error = services.load_window_document(missing, None).err().unwrap();
        assert!(error.contains("No package editor"), "{missing}: {error}");
    }

    install(&services, project.path(), &[PLUGIN]);
    assert!(
        services
            .load_window_document(FIXTURE_DOCUMENT, None)
            .is_err()
    );
    assert!(
        services
            .load_window_document(FIXTURE_DOCUMENT, Some((id, 0)))
            .is_err(),
        "an unchanged document still requires its package to be enabled"
    );
    services.shutdown_with_host();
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
    assert!(
        services
            .session()
            .borrow()
            .snapshot()
            .tools
            .get(STAMP)
            .is_none()
    );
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
    assert_eq!(
        snapshot.tools.get("game.stamp").unwrap().icon,
        ToolIcon::Default
    );
    assert!(
        snapshot
            .console_entries
            .iter()
            .any(|entry| entry.message.contains(STAMP_ICON)
                && entry.message.contains("package editor")),
        "{:?}",
        snapshot.console_entries
    );
}
