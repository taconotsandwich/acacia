//! The acacia-audio package's editor, linked into the editor: a project that
//! enables the package mounts its window in a dock panel, and a project that
//! does not never sees it.

use super::*;
use acacia_editor::{session::EditorSession, state::EditorState};
use acacia_editor_host::world_view::factory::create_headless_world_view;
use acacia_editor_host::{
    editor_services::{EditorServiceInputs, EditorServices},
    managed_editor::{fixture::managed_editor_dir, presentation::EditorDeclarationSnapshot},
};
use acacia_editor_ui::{authoring::EditorAuthoring, dock::EditorDock};

// The package's editor crate, as the editor's generated `package_editors.rs`
// links it.
extern crate acacia_audio_workspace_editor;

const WINDOW: &str = "acacia-audio.window";
const DOCUMENT: &str = "package://acacia-audio/audio.html";

/// An editor that runs its linked package editors, on a project that enables
/// `packages`, with its extensions loaded.
fn audio_editor(packages: &str) -> (tempfile::TempDir, App, SessionThread, acacia_core::Entity) {
    crate::initialize_editor_registry();
    let _managed_editor = managed_editor_dir();
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("audio.acaprj"),
        format!(
            "[project]\nversion = \"0.1.0\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [{packages}]\n"
        ),
    )
    .unwrap();
    let mut editor = EditorState::default();
    editor.set_project("Audio", project.path().display().to_string(), "Loaded");
    let session = EditorSession::from_state(editor);
    let thread = SessionThread::spawn_services(move || {
        let (_, logs) = acacia_console::LogCollector::channel();
        EditorServices::new(EditorServiceInputs {
            session: std::rc::Rc::new(std::cell::RefCell::new(session)),
            managed_editor: Default::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            world_views: Some(acacia_editor_host::world_view::WorldViews {
                viewport: create_headless_world_view(1, 1),
                asset_preview: create_headless_world_view(1, 1),
                game_view: create_headless_world_view(1, 1),
                thumbnails: create_headless_world_view(1, 1),
            }),
            logs,
        })
        .map(|services| {
            services.with_linked_editors(std::rc::Rc::new(acacia_editor_rs::LinkedEditorSession::default()))
        })
        .map_err(Into::into)
    })
    .unwrap();
    let (mut app, thread, entity) = fixture_from(thread);
    thread
        .handle()
        .with_services(|services| {
            services
                .reload_extensions(None)
                .map(|_| ())
                .map_err(|error| error.to_string())
        })
        .unwrap()
        .unwrap();
    run_until_idle(&mut app);
    (project, app, thread, entity)
}

#[test]
fn the_audio_window_mounts_in_the_dock_of_a_project_that_enables_the_package() {
    let _turn = managed_session_turn();
    let (_project, mut app, thread, entity) = audio_editor("\"acacia-ui\", \"acacia-audio\"");
    thread
        .handle()
        .with_services(|services| {
            services.dock().borrow_mut().open_or_select_panel(WINDOW);
            services.sync_extension_windows();
        })
        .unwrap();
    let declarations = thread
        .handle()
        .with_services(|services| EditorDeclarationSnapshot::from_services(services))
        .unwrap();
    let view = declarations
        .windows
        .iter()
        .find(|window| window.id == WINDOW)
        .cloned()
        .unwrap();
    assert_eq!(view.error, None);
    assert_eq!(view.document.as_deref(), Some(DOCUMENT));
    app.world.resource_mut::<EditorAuthoring>().declarations = declarations;
    let mut editor_dock = app.world.resource_mut::<EditorDock>();
    let leaf = editor_dock
        .frames
        .get_mut(&0)
        .unwrap()
        .leaves
        .iter_mut()
        .find(|leaf| leaf.selected_panel == "viewport")
        .unwrap();
    leaf.selected_panel = WINDOW.into();
    leaf.selected_panel_known = false;
    run_until_idle(&mut app);

    {
        let store = app.world.resource::<UIDocumentStore>();
        let shell = store.get(entity).unwrap();
        let panel = shell
            .collection_item_handle(
                &app.world,
                shell.element_handle(&app.world, "dock-extensions").unwrap(),
                &acacia_ui_mount::UISelectionKey::Text(WINDOW.into()),
                "dock-extension",
            )
            .unwrap();
        assert!(!shell.is_hidden_at(&app.world, shell.resolve(&app.world, panel).unwrap()));
        let bounds = acacia_ui_mount::presentation_element_rect(&app.world, shell, panel).unwrap();
        assert!(bounds.width.get() > 0.0 && bounds.height.get() > 0.0);
        assert!(
            store
                .iter()
                .any(|(canvas, document)| *canvas != entity && document.element_handle(&app.world, "audio").is_some()),
            "no canvas presents {DOCUMENT} in the window's panel"
        );
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_project_without_the_package_has_no_audio_window() {
    let _turn = managed_session_turn();
    let (_project, mut app, thread, _entity) = audio_editor("\"acacia-ui\"");
    let declarations = thread
        .handle()
        .with_services(|services| EditorDeclarationSnapshot::from_services(services))
        .unwrap();
    assert!(
        declarations
            .windows
            .iter()
            .all(|window| window.declaration_id != WINDOW)
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
