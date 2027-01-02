//! The UI package's canvases in a play session: what the Game View mirrors of
//! them, and the documents they load at Play entry.

use acacia_ui_mount::engine::UICanvasDocumentHandle;
use std::collections::HashSet;
use std::path::Path;

use acacia_core::AssetId;
use acacia_ecs::{IncludeInactive, World};
use acacia_editor_play::{PlayError, PlayUICanvasSnapshot};
use acacia_editor_runtime::play_ui::PlayUIProvider;
use acacia_loader::{AssetLoader, LoadContext};

const UI_CANVASES: PlayUIProvider = PlayUIProvider {
    package: "acacia-ui",
    canvas_snapshots,
    hydrate_documents,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(UI_CANVASES);
}

fn canvas_snapshots(world: &World) -> Result<Vec<PlayUICanvasSnapshot>, PlayError> {
    let Some(store) = world.get_resource::<acacia_ui_mount::UIDocumentStore>() else {
        return Ok(Vec::new());
    };
    let mut snapshots = Vec::new();
    for (entity, state) in store.iter() {
        let node_id = world.get_entity_id(*entity).ok_or_else(|| {
            PlayError::backend(format!(
                "live UICanvas entity {entity:?} has no node id for Game View mirroring"
            ))
        })?;
        snapshots.push(PlayUICanvasSnapshot {
            node_id,
            presentation: acacia_ui_mount::snapshot::capture(world, state)
                .map_err(|error| PlayError::backend(error.to_string()))?,
        });
    }
    Ok(snapshots)
}

fn hydrate_documents(
    world: &mut World,
    project_root: &Path,
    failed_loads: &mut Vec<acacia_asset::FailedLoad>,
) -> Result<usize, acacia_asset::AssetRegistryError> {
    let mut pending = HashSet::new();
    world.for_each_instance::<acacia_ui_mount::UICanvas>(IncludeInactive, |_entity, canvas| {
        let id = canvas.document_id().id();
        if id != AssetId::NIL && canvas.document_id_handle().get().is_none() {
            pending.insert(id);
        }
    });

    if pending.is_empty() {
        return Ok(0);
    }

    let loader = acacia_node::NodeAssetLoader;
    let mut loaded = 0;
    let target = acacia_asset::ImportTarget::default();
    let store = acacia_asset::ProjectImportStore::open(project_root)?;
    for asset_id in pending {
        let Some(bytes) = store.read_output(&target, asset_id)? else {
            continue;
        };
        let mut ctx = LoadContext::new(asset_id);
        let document = match loader
            .load(&bytes, &mut ctx)
            .map_err(|error| error.to_string())
            .and_then(|asset| {
                acacia_ui_core::UINodeDocument::from_node_asset(&asset)
                    .map(|_| asset)
                    .map_err(|error| error.to_string())
            }) {
            Ok(document) => document,
            Err(error) => {
                let message = format!("UI document {asset_id} does not decode: {error}");
                failed_loads.extend(store.failed_load(&target, asset_id, message));
                continue;
            }
        };
        let Some(mut assets) = world.get_resource_mut::<acacia_ui_mount::UIDocumentAssets>() else {
            continue;
        };
        assets.insert(asset_id, document);
        loaded += 1;
    }
    Ok(loaded)
}

#[cfg(test)]
#[path = "tests/play.rs"]
mod tests;
