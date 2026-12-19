use acacia_app::App;

#[cfg(not(target_arch = "wasm32"))]
use crate::RuntimeConfig;
use crate::RuntimeError;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn load_startup_node(
    app: &mut App,
    data_dir: &std::path::Path,
    config: &RuntimeConfig,
) -> Result<(), RuntimeError> {
    let Some(node_path) = config.startup_node_bin.as_deref().map(|path| data_dir.join(path)) else {
        tracing::info!("no startup node configured; starting with an empty world");
        return Ok(());
    };

    if !node_path.exists() {
        return Err(RuntimeError::Startup(format!(
            "startup node {} does not exist",
            node_path.display()
        )));
    }

    let display_path = node_path.display().to_string();
    let bytes = std::fs::read(&node_path)?;
    load_startup_node_bytes(app, &display_path, &bytes)?;
    tracing::info!(
        "loaded startup node {}{}",
        display_path,
        config
            .startup_world
            .as_deref()
            .map(|world| format!(" from {world}"))
            .unwrap_or_default()
    );
    Ok(())
}

pub(crate) fn load_startup_node_bytes(app: &mut App, path_display: &str, bytes: &[u8]) -> Result<(), RuntimeError> {
    let node_file = acacia_node::binary::read::read_binary(bytes)?;
    acacia_node::load_registered_node_file(&mut app.world, path_display, &node_file)?;
    Ok(())
}

#[cfg(all(test, feature = "server"))]
#[path = "tests/world_boot/server_world_tests/mod.rs"]
mod server_world_tests;
