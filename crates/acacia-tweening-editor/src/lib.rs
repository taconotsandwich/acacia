//! The acacia-tweening package's editor. It reads and writes tween
//! documents, edits their clips from the inspector and the Timeline panel,
//! and previews a tween in the scene, registering each with the editor
//! rather than the editor knowing tweens.

pub mod project;
pub mod session;
pub mod tween_preview;

pub fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {
    project::registration::register(_registry);
    session::registration::register(_registry);
}

#[cfg(test)]
fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
