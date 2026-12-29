//! Live editor services for the tests of this crate and of the crates that
//! drive the editor with the package editors they link.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;

use acacia_editor::session::EditorSession;

use super::{EditorServiceInputs, EditorServices};
use crate::managed_editor::{LinkedDeclarations, NativeLibraries, load_project_startup_declarations};
use crate::world_view::factory::create_headless_world_view;

/// Live services for `session` on renderers that open no GPU device, for tests
/// that never draw. On a software rasterizer each renderer that opens one
/// compiles its whole pipeline set, about 1 GB and 10 s apiece.
pub fn services_for_session(session: EditorSession) -> Rc<EditorServices> {
    #[cfg(test)]
    crate::initialize_editor_registry();
    let renderer = || create_headless_world_view(1, 1);
    let (_, logs) = acacia_console::LogCollector::channel();
    Rc::new(
        EditorServices::new(EditorServiceInputs {
            session: Rc::new(RefCell::new(session)),
            managed_editor: Default::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            world_views: Some(crate::world_view::WorldViews {
                viewport: renderer(),
                asset_preview: renderer(),
                game_view: renderer(),
                thumbnails: renderer(),
            }),
            logs,
        })
        .unwrap()
        .with_linked_editors(Rc::new(acacia_editor_rs::LinkedEditorSession::default())),
    )
}

/// Load and install the project's editor extensions with the linked package
/// editors named `linked` running, as a project load does.
pub fn install_linked_editors(services: &Rc<EditorServices>, project: &Path, linked: &[&str]) {
    #[cfg(test)]
    crate::initialize_editor_registry();
    let linked = LinkedDeclarations::of(
        services.linked_editor.as_deref().unwrap(),
        linked.iter().map(|name| (*name).to_owned()).collect(),
    )
    .unwrap();
    let _host = services.extension_scope();
    let loaded = load_project_startup_declarations(
        project,
        None,
        None,
        None,
        &linked,
        crate::managed_editor::ReloadHooks {
            before_stop: &|| services.retire_asset_previews(),
            retire_rust: &|| services.retire_rust_editor_for_reload(),
            replace_native_plugins: &NativeLibraries::new,
        },
    )
    .unwrap();
    services.install_extensions(loaded).unwrap();
}

/// Run one pass of the extension windows' updates at `now`, as a frame does.
pub fn update_extension_windows(services: &Rc<EditorServices>, now: Instant) -> bool {
    services.update_extension_windows(now)
}
