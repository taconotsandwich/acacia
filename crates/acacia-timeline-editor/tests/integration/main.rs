//! The Timeline panel in the editor shell.

// The panel registers with the shell from this crate's `shell` module.
extern crate acacia_timeline_editor;

use acacia_app::App;
use acacia_editor_host::session_thread::SessionThread;
use acacia_ui_mount::{UICanvas, UiDocumentStore};
use acacia_window::PRIMARY_WINDOW_ID;

#[allow(dead_code)]
#[path = "../../../acacia-editor-app/src/tests/editor_driver.rs"]
mod driver;
use driver::{edited_document, fixture_from, host_frame, run_until_idle, service_fixture_with};

mod support;
use support::*;

mod press_focus;
mod timeline;
mod timeline_keys;
mod timeline_tracks;
mod tween;

fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        acacia_timeline_editor::register(&mut registry);
        acacia_tweening_editor::register(&mut registry);
        acacia_editor_ui::register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
