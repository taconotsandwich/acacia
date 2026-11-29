use std::collections::HashSet;

use acacia_core::AssetId;
use acacia_ecs::{IncludeInactive, World};
use acacia_editor_host::world_view::extensions::{
    WorldViewAssetStatus, WorldViewExtension, WorldViewExtensionProvider,
};
use acacia_loader::AssetServer;

/// Loads the documents the World View's canvases name, and counts them
/// until they load.
struct UiDocumentAssets;

impl WorldViewExtension for UiDocumentAssets {
    fn preload_assets(&self, world: &World) {
        if let Some(server) = world.get_resource::<AssetServer>() {
            for id in ui_document_refs(world) {
                server.load::<acacia_ui_core::CompiledUiDocument>(id);
            }
        }
    }

    fn asset_status(&self, world: &World) -> WorldViewAssetStatus {
        let documents = ui_document_refs(world);
        let mut status = WorldViewAssetStatus {
            ui_documents: documents.len(),
            ..Default::default()
        };
        match world.get_resource::<AssetServer>() {
            Some(server) => {
                status.count_handles::<acacia_ui_core::CompiledUiDocument>(&server, &documents)
            }
            None => status.missing += documents.len(),
        }
        status
    }
}

fn ui_document_refs(world: &World) -> HashSet<AssetId> {
    let mut documents = HashSet::new();
    world.for_each_instance::<acacia_ui_mount::UICanvas>(IncludeInactive, |_, canvas| {
        let id = canvas.document.id();
        if id != AssetId::NIL {
            documents.insert(id);
        }
    });
    documents
}

const UI_DOCUMENT_ASSETS: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-ui",
    order: 30,
    create: || Box::new(UiDocumentAssets),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(UI_DOCUMENT_ASSETS);
}
