//! The crate's one integration test binary.

#[cfg(feature = "import-worker-fixtures")]
mod control_parity;
mod game_view_custom;
mod game_view_persistence;
mod game_view_scale;
mod headless_panel_consumer;

fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let registry = acacia_editor_protocol::EditorRegistry::default();
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
