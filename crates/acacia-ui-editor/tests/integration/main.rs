mod hud_corpus_round_trip;
#[cfg(all(unix, feature = "runtime"))]
mod runtime_ui;

#[cfg(all(unix, feature = "runtime"))]
fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        acacia_ui_editor::register(registry);
        acacia_rendering_editor::register(registry);
    });
}
