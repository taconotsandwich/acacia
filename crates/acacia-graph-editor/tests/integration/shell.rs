//! The Graph panel in the editor shell, mounted through the editor driver the
//! shell's own integration test path-includes.

use acacia_app::App;
use acacia_editor_host::session_thread::SessionThread;
use acacia_ui_mount::{UIDocumentStore, UiCanvas};
use acacia_window::PRIMARY_WINDOW_ID;

#[allow(dead_code)]
#[path = "../../../acacia-editor-app/src/tests/editor_driver.rs"]
mod driver;
use driver::{edited_document, host_frame, run_until_idle, service_fixture_with, wait};

mod support;
use support::*;

mod graph;
