#[cfg(all(unix, feature = "import-worker-fixtures", feature = "test-support"))]
mod editor_ui_play_imports;

#[cfg(all(unix, feature = "import-worker-fixtures", feature = "test-support"))]
fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|_| {});
}
