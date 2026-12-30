extern crate acacia_graph_editor;

#[cfg(feature = "host")]
mod host;
// The Graph panel in the editor shell, which registers with the shell from
// this crate's `shell` module.
#[cfg(feature = "shell")]
mod shell;

#[cfg(feature = "host")]
fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|_registry| {
        acacia_graph_editor::register(_registry);
        #[cfg(feature = "shell")]
        acacia_editor_ui::register(_registry);
    });
}

/// Serialize tests in this binary that load the process-global CoreCLR editor
/// session so parallel test threads do not replace each other's assemblies.
#[cfg(feature = "host")]
pub(crate) fn managed_editor_turn() -> std::sync::MutexGuard<'static, ()> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
