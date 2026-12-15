//! The canvases a play session's game shows, as the Game View mirrors them,
//! and the documents they load at Play entry. A UI package editor crate adds
//! its provider, so the runtime names no UI package.

use std::path::Path;

use acacia_ecs::World;
use acacia_editor_play::{PlayError, PlayUICanvasSnapshot};

/// One package's canvases in a play session.
pub struct PlayUIProvider {
    pub package: &'static str,
    /// The presentation of each canvas `world` mounts, by node id.
    pub canvas_snapshots: fn(&World) -> Result<Vec<PlayUICanvasSnapshot>, PlayError>,
    /// Load the documents the canvases of `world` name and lack from the
    /// import store of the project at the path, and say how many loaded.
    /// The loads whose imported bytes do not decode join the failed loads.
    pub hydrate_documents:
        fn(&mut World, &Path, &mut Vec<acacia_asset::FailedLoad>) -> Result<usize, acacia_asset::AssetRegistryError>,
}

pub(super) fn canvas_snapshots(world: &World) -> Result<Vec<PlayUICanvasSnapshot>, PlayError> {
    let mut snapshots = Vec::new();
    for provider in acacia_editor_protocol::editor_registry().entries::<PlayUIProvider>() {
        snapshots.extend((provider.canvas_snapshots)(world)?);
    }
    Ok(snapshots)
}

/// Load the documents the canvases of `world` lack, and note in the world's
/// failed loads those that do not decode.
pub(super) fn hydrate_documents(world: &mut World, project_root: &Path) -> Result<usize, PlayError> {
    let mut loaded = 0;
    let mut failed_loads = Vec::new();
    for provider in acacia_editor_protocol::editor_registry().entries::<PlayUIProvider>() {
        loaded += (provider.hydrate_documents)(world, project_root, &mut failed_loads).map_err(|error| {
            PlayError::backend(format!(
                "failed to hydrate UI documents from the import manifest: {error}"
            ))
        })?;
    }
    let failed_loads = failed_loads
        .into_iter()
        .map(super::failed_loads::play_failed_load)
        .collect();
    super::failed_loads::note(world, failed_loads);
    Ok(loaded)
}
