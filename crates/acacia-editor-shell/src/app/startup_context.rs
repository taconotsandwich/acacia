use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::recent::LauncherService;
use acacia_editor::state::EditorPanelSnapshot;
use acacia_editor_manifest::build_builtin_manifest;
use slint::ComponentHandle;

use crate::managed_editor::ManagedEditorDeclarations;
use crate::{EditorBridge, MainWindow};

use super::managed_declarations::{
    load_managed_editor_declarations, managed_menu_entries, node_create_menu_entries,
};
use super::project_capabilities::sync_package_capabilities_for_project;
use super::startup_host::{build_startup_host, startup_project_path};
use super::startup_packages::validate_startup_editor_package_support;
use super::surface_sync::sync_all_surfaces;
use super::wheel_scroll::install_wheel_scroll_hook;

pub(super) struct StartupContext {
    pub(super) smoke_mode: bool,
    pub(super) host: Rc<RefCell<EditorHost>>,
    pub(super) managed_editor: Rc<RefCell<ManagedEditorDeclarations>>,
    pub(super) snapshot: EditorPanelSnapshot,
    pub(super) project_root: Rc<PathBuf>,
    pub(super) launcher: Rc<LauncherService>,
    pub(super) window: MainWindow,
}

pub(super) fn create_startup_context() -> Result<StartupContext, Box<dyn std::error::Error>> {
    let startup_project_root = startup_project_path();
    validate_startup_editor_package_support(&startup_project_root).map_err(|err| {
        std::io::Error::new(
            std::io::ErrorKind::Other,
            format!("editor package check failed: {err}"),
        )
    })?;
    let smoke_mode =
        std::env::var_os("ACACIA_EDITOR_SHELL_SMOKE").is_some_and(|value| value == "1");
    let host = Rc::new(RefCell::new(build_startup_host(
        &startup_project_root,
        smoke_mode,
    )?));
    // No project script assembly to consider yet at startup: a project-authored
    // `EditorPlugin` only becomes discoverable after Build Scripts runs (see
    // `reload_managed_editor_declarations_after_build`), so the startup load
    // passes no extra plugin path.
    let managed_editor = Rc::new(RefCell::new(
        load_managed_editor_declarations(None).map_err(|err| {
            std::io::Error::new(
                std::io::ErrorKind::Other,
                format!("managed editor startup failed: {err}"),
            )
        })?,
    ));
    let snapshot = host.borrow().service().snapshot();
    let project_root = Rc::new(startup_project_root);

    let launcher = Rc::new(LauncherService::new());
    if let Err(err) = launcher.register_existing_project(project_root.as_path()) {
        eprintln!("acacia-editor-shell: could not register startup project in recents: {err}");
    }

    let window = MainWindow::new()?;
    window.window().set_maximized(true);
    install_wheel_scroll_hook(window.window());
    {
        let bridge = window.global::<EditorBridge>();
        let manifest = host
            .borrow()
            .service()
            .component_manifest()
            .cloned()
            .unwrap_or_else(build_builtin_manifest);
        let declarations = managed_editor.borrow();
        bridge.set_node_create_menu_entries(node_create_menu_entries(&declarations, &manifest));
        bridge.set_managed_menu_items(managed_menu_entries(&declarations));
        drop(declarations);
        sync_package_capabilities_for_project(&bridge, project_root.as_path());
    }
    sync_all_surfaces(&window, &snapshot);
    #[cfg(feature = "editor-package-acacia-graph")]
    super::graph_surface::sync_graph_surface(&window, &host);

    Ok(StartupContext {
        smoke_mode,
        host,
        managed_editor,
        snapshot,
        project_root,
        launcher,
        window,
    })
}
