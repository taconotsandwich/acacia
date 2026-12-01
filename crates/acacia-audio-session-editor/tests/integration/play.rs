//! What a Play session gives a project with the audio package on, through the
//! audio editor's play start.
//!
//! Play opens the process's single audio output and a later session takes it
//! over, so the sessions here take turns.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use acacia_editor_play::PlayModeBackend;
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_node::NodeFile;

mod live;
mod output;
mod reflect_document;

const WORLD: &str = r#"[node_file]
id = "00000000-0000-0000-0000-0000000000aa"
name = "AudioLive"
format_version = 1

[[node]]
id = "00000000-0000-0000-0000-0000000000c8"
name = "Root"
dimension = "3d"
order = 0
"#;

fn output_turn() -> MutexGuard<'static, ()> {
    static OUTPUT: Mutex<()> = Mutex::new(());
    OUTPUT.lock().unwrap_or_else(PoisonError::into_inner)
}

fn write_manifest(project: &Path, packages: &str) {
    std::fs::write(
        project.join("acacia.toml"),
        format!("[engine.packages]\nenabled = [{packages}]\n"),
    )
    .unwrap();
}

fn audio_project() -> tempfile::TempDir {
    let project = tempfile::tempdir().unwrap();
    write_manifest(project.path(), "\"acacia-audio\"");
    project
}

fn play(project: &Path) -> RuntimePlayBackend {
    crate::initialize_editor_registry();
    let mut backend = RuntimePlayBackend::new(&["acacia-audio"]).with_linked_inspection_providers();
    let world: NodeFile = toml::from_str(WORLD).unwrap();
    backend.enter(&world, project).unwrap();
    backend
}
