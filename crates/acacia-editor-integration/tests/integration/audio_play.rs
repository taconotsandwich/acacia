//! Play with audio beside one other package, with the audio editor's play
//! start linked as a play child links it.
//!
//! Play opens the process's single audio output and a later session takes it
//! over, so the sessions here take turns.

extern crate acacia_audio_session_editor;

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use acacia_editor_play::{PlayError, PlayModeBackend, PlaySessionStart};
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_node::NodeFile;

#[cfg(feature = "acacia-input")]
mod input;
#[cfg(feature = "acacia-rendering")]
mod rendering;

fn world() -> String {
    format!(
        r#"[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "AudioPlay"
format_version = {node_format}

[[node]]
id = "00000000-0000-0000-0000-0000000000c8"
name = "Root"
dimension = "3d"
order = 0
"#,
        node_format = acacia_node::NODE_FILE_FORMAT
    )
}

fn output_turn() -> MutexGuard<'static, ()> {
    static OUTPUT: Mutex<()> = Mutex::new(());
    OUTPUT.lock().unwrap_or_else(PoisonError::into_inner)
}

fn write_manifest(project: &Path, packages: &[&str], extra: &str) {
    let packages = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        project.join("test-project.acaprj"),
        format!("[engine.packages]\nenabled = [{packages}]\n{extra}"),
    )
    .unwrap();
    acacia_editor_runtime::test_support::publish_empty_editor_imports(project);
}

fn enter(backend: &mut RuntimePlayBackend, project: &Path) -> Result<(), PlayError> {
    let world: NodeFile = toml::from_str(&world()).unwrap();
    backend.enter(PlaySessionStart::new(&world, project)).map(drop)
}
