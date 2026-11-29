//! The canvases a play session's game shows, as the Game View mirrors them,
//! and the documents they load at Play entry. A UI package editor crate adds
//! its provider, so the runtime names no UI package.

use std::path::Path;

use acacia_ecs::World;
use acacia_editor_play::{PlayError, PlayUiCanvasSnapshot};

/// One package's canvases in a play session.
pub struct PlayUiProvider {
    pub package: &'static str,
    /// The presentation of each canvas `world` mounts, by node id.
    pub canvas_snapshots: fn(&World) -> Result<Vec<PlayUiCanvasSnapshot>, PlayError>,
    /// Load the documents the canvases of `world` name and lack from the
    /// import store of the project at the path, and say how many loaded.
    pub hydrate_documents: fn(&mut World, &Path) -> Result<usize, acacia_asset::AssetRegistryError>,
}

pub(super) fn canvas_snapshots(world: &World) -> Result<Vec<PlayUiCanvasSnapshot>, PlayError> {
    let mut snapshots = Vec::new();
    for provider in acacia_editor_protocol::editor_registry().entries::<PlayUiProvider>() {
        snapshots.extend((provider.canvas_snapshots)(world)?);
    }
    Ok(snapshots)
}

pub(super) fn hydrate_documents(
    world: &mut World,
    project_root: &Path,
) -> Result<usize, PlayError> {
    let mut loaded = 0;
    for provider in acacia_editor_protocol::editor_registry().entries::<PlayUiProvider>() {
        loaded += (provider.hydrate_documents)(world, project_root).map_err(|error| {
            PlayError::backend(format!(
                "failed to hydrate UI documents from the import manifest: {error}"
            ))
        })?;
    }
    Ok(loaded)
}
