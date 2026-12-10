//! The acacia-tweening package's editor. It reads and writes tween
//! documents, edits their clips from the inspector and the Timeline panel,
//! and previews a tween in the scene, registering each with the editor
//! rather than the editor knowing tweens.

#![forbid(unsafe_code)]

pub mod motion_paths;
pub mod project;
pub mod session;
pub mod tween_preview;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    project::registration::register(_registry);
    session::registration::register(_registry);
    motion_paths::register(_registry);
}

#[cfg(test)]
fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(register);
}
