//! A project whose editor plugin registers one window, loaded for the
//! backend a test names with the window open in the editor, so the same
//! assertions can hold a CoreClr window and a linked package editor window to
//! the same behavior.

use super::*;
use acacia_core::Entity;
use acacia_editor_host::managed_editor::{
    fixture::{build_fixture_assembly, managed_editor_dir},
    presentation::EditorDeclarationSnapshot,
};
use acacia_editor_ui::{authoring::EditorAuthoring, dock::EditorDock};

#[derive(Clone, Copy)]
pub(super) enum Backend {
    CoreClr,
    /// `acacia-package-editor-fixture`, which this binary links.
    Linked,
}

/// One window's document and its C# plugin source. The linked backend runs
/// the window the fixture package editor declares under the same id.
pub(super) struct WindowPlugin<'a> {
    pub window: &'static str,
    pub document_path: &'a str,
    pub document: &'a str,
    pub managed_source: &'a str,
}

/// The running editor on the plugin's project, with its window's document
/// mounted in the leaf that showed the viewport.
pub(super) struct WindowEditor {
    pub app: App,
    pub thread: SessionThread,
    pub canvas: acacia_core::Entity,
    project: tempfile::TempDir,
    _build: tempfile::TempDir,
}

impl WindowEditor {
    pub fn project(&self) -> &std::path::Path {
        self.project.path()
    }

    /// Read the window's document back.
    pub fn read<R>(&self, read: impl FnOnce(&acacia_ecs::World, &acacia_ui_mount::MountedUIInstance) -> R) -> R {
        let store = self.app.world.resource::<UIDocumentStore>();
        read(&self.app.world, store.get(self.canvas).unwrap())
    }

    pub fn element(&self, id: &str) -> Entity {
        self.read(|world, document| document.element_handle(world, id).unwrap())
    }

    pub fn rect(&self, id: &str) -> acacia_ui_api::UIElementRect {
        let element = self.element(id);
        self.read(|world, document| acacia_ui_mount::presentation_element_rect(world, document, element))
            .unwrap()
    }

    pub fn center(&self, id: &str) -> [f32; 2] {
        let rect = self.rect(id);
        [rect.x + rect.width.get() / 2.0, rect.y + rect.height.get() / 2.0]
    }

    pub fn click(&mut self, id: &str) {
        let center = self.center(id);
        pointer_frame(&mut self.app, center, true);
        pointer_frame(&mut self.app, center, false);
        run_until_idle(&mut self.app);
    }

    pub fn stop(mut self) {
        self.app.shutdown().unwrap();
        self.thread.stop().unwrap();
    }
}

/// Load the plugin for `backend`, building the C# one, and open its window.
/// `landmark` is an element only that window's document has.
pub(super) fn open_plugin_window(backend: Backend, plugin: &WindowPlugin<'_>, landmark: &str) -> WindowEditor {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"window-fixture\"\nversion = \"0.1.0\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [\"acacia-ui\"]\n",
    )
    .unwrap();
    let document = project.path().join(plugin.document_path);
    std::fs::create_dir_all(document.parent().unwrap()).unwrap();
    std::fs::write(document, plugin.document).unwrap();
    let worker = std::path::PathBuf::from(
        std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
            .expect("the editor UI recipe supplies the fixture worker"),
    );
    let imports = acacia_import::ProjectImportService::open_with_worker(
        project.path(),
        acacia_asset::RuntimeRole::Client,
        &acacia_asset::ImportTarget::editor(),
        &worker,
    )
    .unwrap();
    imports.import_all().unwrap();
    imports.shutdown().unwrap();
    let build = tempfile::tempdir().unwrap();
    let (_, session) = acacia_editor_host::project_init::open_project(project.path()).unwrap();
    let (mut app, thread, entity) = match backend {
        Backend::CoreClr => {
            let assembly = build_fixture_assembly(
                &managed_editor_dir(),
                build.path(),
                &[("FixtureWindow.cs", plugin.managed_source)],
            );
            let (app, thread, entity) = service_fixture_with(session);
            thread
                .handle()
                .with_services(move |services| {
                    services
                        .reload_extensions(Some(&assembly))
                        .map(|_| ())
                        .map_err(|error| error.to_string())
                })
                .unwrap()
                .unwrap();
            (app, thread, entity)
        }
        Backend::Linked => {
            let (app, thread, entity) = linked_service_fixture_with(session);
            install_fixture_editor(&thread, project.path());
            (app, thread, entity)
        }
    };
    run_until_idle(&mut app);
    open_window(&mut app, &thread, plugin.window);
    let view = app
        .world
        .resource::<EditorAuthoring>()
        .declarations
        .windows
        .iter()
        .find(|window| window.id == plugin.window)
        .cloned()
        .unwrap();
    assert_eq!(view.error, None);
    let canvas = app
        .world
        .resource::<UIDocumentStore>()
        .iter()
        .find(|(canvas, document)| **canvas != entity && document.element_handle(&app.world, landmark).is_some())
        .map(|(canvas, _)| *canvas)
        .unwrap_or_else(|| panic!("no canvas presents {} in its panel", plugin.document_path));
    window_focus(&mut app, true);
    run_until_idle(&mut app);
    WindowEditor {
        app,
        thread,
        canvas,
        project,
        _build: build,
    }
}

/// Open the window in the leaf that shows the viewport, the way choosing it
/// from the Window menu does. The app hands the shell the dock frames and the
/// declarations of each session frame; this driver has no app, so it carries
/// both over the way the app does.
fn open_window(app: &mut App, thread: &SessionThread, window: &'static str) {
    let id = window;
    let declarations = thread
        .handle()
        .with_services(move |services| {
            services.dock().borrow_mut().open_or_select_panel(id);
            services.sync_extension_windows();
            EditorDeclarationSnapshot::from_services(services)
        })
        .unwrap();
    app.world.resource_mut::<EditorAuthoring>().declarations = declarations;
    let mut editor_dock = app.world.resource_mut::<EditorDock>();
    let frame = editor_dock.frames.get_mut(&0).unwrap();
    let leaf = frame
        .leaves
        .iter_mut()
        .find(|leaf| leaf.selected_panel == "viewport")
        .unwrap();
    leaf.selected_panel = window.into();
    leaf.selected_panel_known = false;
    run_until_idle(app);
}
