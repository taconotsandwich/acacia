use std::path::Path;

use acacia_editor_play::{PlayModeBackend, PlaySessionStart, PlayViewport};
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_editor_runtime::test_support::two_root_world;

mod cursor;
mod text_input;

fn backend() -> RuntimePlayBackend {
    crate::initialize_editor_registry();
    RuntimePlayBackend::new(&[])
}
