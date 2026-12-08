//! The UI package's canvases in a play session: what the Game View mirrors of
//! them, and the documents they load at Play entry.

use std::collections::HashSet;
use std::path::Path;

use acacia_core::AssetId;
use acacia_ecs::{IncludeInactive, World};
use acacia_editor_play::{PlayError, PlayUiCanvasSnapshot};
use acacia_editor_runtime::play_ui::PlayUiProvider;
use acacia_loader::{AssetLoader, LoadContext};

const UI_CANVASES: PlayUiProvider = PlayUiProvider {
    package: "acacia-ui",
    canvas_snapshots,
    hydrate_documents,
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(UI_CANVASES);
}

fn canvas_snapshots(world: &World) -> Result<Vec<PlayUiCanvasSnapshot>, PlayError> {
    let Some(store) = world.get_resource::<acacia_ui_mount::UiDocumentStore>() else {
        return Ok(Vec::new());
    };
    let mut snapshots = Vec::new();
    for (entity, state) in store.iter() {
        let node_id = world.get_entity_id(*entity).ok_or_else(|| {
            PlayError::backend(format!(
                "live UICanvas entity {entity:?} has no node id for Game View mirroring"
            ))
        })?;
        snapshots.push(PlayUiCanvasSnapshot {
            node_id,
            presentation: acacia_ui_mount::snapshot::capture(state)
                .map_err(|error| PlayError::backend(error.to_string()))?,
        });
    }
    Ok(snapshots)
}

fn hydrate_documents(world: &mut World, project_root: &Path) -> Result<usize, acacia_asset::AssetRegistryError> {
    let mut pending = HashSet::new();
    world.for_each_instance::<acacia_ui_mount::UICanvas>(IncludeInactive, |_entity, canvas| {
        let id = canvas.document.id();
        if id != AssetId::NIL && canvas.document.get().is_none() {
            pending.insert(id);
        }
    });

    if pending.is_empty() {
        return Ok(0);
    }

    let loader = acacia_ui_core::CompiledUiDocumentLoader;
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
        let Some(assets) = world.get_resource_mut::<acacia_ui_mount::UiDocumentAssets>() else {
            continue;
        };
        assets.insert(asset_id, document);
        loaded += 1;
    }
    Ok(loaded)
}

#[cfg(test)]
mod tests {
    use super::hydrate_documents;

    #[test]
    fn hydrate_documents_skips_nil_canvas_asset_ids() {
        let temp = tempfile::tempdir().unwrap();
        let not_a_dir = temp.path().join("not-a-dir");
        std::fs::write(&not_a_dir, b"x").unwrap();
        let mut world = acacia_ecs::World::new();
        world.register_component::<acacia_ui_mount::UICanvas>("UICanvas");
        let entity = world.spawn();
        let canvas = acacia_editor_test_support::ui_fixtures::screen_space_canvas(acacia_loader::Handle::new(
            acacia_core::AssetId::NIL,
        ));
        world.add_component(entity, canvas);

        let loaded = hydrate_documents(&mut world, &not_a_dir).unwrap();
        assert_eq!(loaded, 0);
    }
}
