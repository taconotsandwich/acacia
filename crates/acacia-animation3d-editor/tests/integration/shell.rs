//! The Animation panel in the editor shell, mounted through the editor driver
//! the shell's own integration test path-includes.

use acacia_app::App;
use acacia_editor_host::session_thread::SessionThread;
use acacia_ui_mount::{UICanvas, UIDocumentStore};
use acacia_window::PRIMARY_WINDOW_ID;

#[allow(dead_code)]
#[path = "../../../acacia-editor-app/src/tests/editor_driver.rs"]
mod driver;
use driver::{edited_document, fixture_from, host_frame, host_frame_after, run_until_idle, service_thread, wait};

mod support;
use support::*;

mod animation;
mod animation_sprite;
#[cfg(feature = "graph")]
mod ik;
mod montage;
mod motion_database;
mod skeletal_clip;
