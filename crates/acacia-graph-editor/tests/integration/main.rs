extern crate acacia_graph_editor;

#[cfg(feature = "host")]
mod host;
// The Graph panel in the editor shell, which registers with the shell from
// this crate's `shell` module.
#[cfg(feature = "shell")]
mod shell;

#[cfg(feature = "host")]
fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        acacia_graph_editor::register(&mut registry);
        #[cfg(feature = "shell")]
        acacia_editor_ui::register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
