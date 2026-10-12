use std::path::Path;

#[cfg(feature = "editor-package-acacia-ui")]
use acacia_ecs::IncludeInactive;
use acacia_ecs::World;
use acacia_editor_play::{PlayError, PlayUiCanvasSnapshot};

use super::session::PlaySession;

#[cfg(feature = "editor-package-acacia-ui")]
use acacia_core::AssetId;
#[cfg(feature = "editor-package-acacia-ui")]
use acacia_loader::{AssetLoader, LoadContext};

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn canvas_snapshots(
    session: &PlaySession,
) -> Result<Vec<PlayUiCanvasSnapshot>, PlayError> {
    let Some(store) = session
        .app
        .world
        .get_resource::<acacia_ui::UiDocumentStore>()
    else {
        return Ok(Vec::new());
    };
    let mut snapshots = Vec::new();
    for (entity, state) in store.iter() {
        let node_id = session.app.world.get_entity_id(*entity).ok_or_else(|| {
            PlayError::backend(format!(
                "live UICanvas entity {entity:?} has no node id for Game View mirroring"
            ))
        })?;
        snapshots.push(PlayUiCanvasSnapshot {
            node_id,
            presentation: acacia_ui::snapshot::capture(state)
                .map_err(|error| PlayError::backend(error.to_string()))?,
        });
    }
    Ok(snapshots)
}

#[cfg(not(feature = "editor-package-acacia-ui"))]
pub(super) fn canvas_snapshots(
    _session: &PlaySession,
) -> Result<Vec<PlayUiCanvasSnapshot>, PlayError> {
    Ok(Vec::new())
}

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn hydrate_documents_from_project(
    world: &mut World,
    project_root: &Path,
) -> Result<usize, acacia_asset::AssetRegistryError> {
    let mut pending = std::collections::HashSet::new();
    world.for_each_instance::<acacia_ui::UICanvas>(IncludeInactive, |_entity, canvas| {
        let id = canvas.document.id();
        if id != AssetId::NIL && canvas.document.get().is_none() {
            pending.insert(id);
        }
    });

    if pending.is_empty() {
        return Ok(0);
    }

    let loader = acacia_ui::CompiledUiDocumentLoader;
    let mut loaded = 0;
    let target = acacia_asset::ImportTarget::default();
    let store = acacia_asset::ProjectImportStore::open(project_root)?;
    for asset_id in pending {
        let Some(bytes) = store.read_output(&target, asset_id)? else {
            continue;
        };
        let mut ctx = LoadContext::new(asset_id);
        let document = match loader.load(&bytes, &mut ctx) {
            Ok(document) => document,
            Err(_) => continue,
        };
        let Some(assets) = world.get_resource_mut::<acacia_ui::UiDocumentAssets>() else {
            continue;
        };
        assets.insert(asset_id, document);
        loaded += 1;
    }
    Ok(loaded)
}

#[cfg(not(feature = "editor-package-acacia-ui"))]
pub(super) fn hydrate_documents_from_project(
    _world: &mut World,
    _project_root: &Path,
) -> Result<usize, acacia_asset::AssetRegistryError> {
    Ok(0)
}
