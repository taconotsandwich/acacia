//! The acacia-timeline package's editor. It reads and writes timeline
//! documents, edits their tracks, clips, keys and markers from the Timeline
//! panel, and previews a timeline in the scene, registering each with the
//! editor rather than the editor knowing timelines.

#![forbid(unsafe_code)]

pub mod project;
pub mod session;
// The Timeline panel in the editor shell.
#[cfg(feature = "shell")]
mod shell;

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
