//! The crate's one integration test binary.

#[cfg(feature = "import-worker-fixtures")]
mod authored_renderer;
#[cfg(feature = "import-worker-fixtures")]
mod control_parity;
mod game_view_custom;
mod game_view_persistence;
mod game_view_scale;
mod headless_panel_consumer;

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
}
