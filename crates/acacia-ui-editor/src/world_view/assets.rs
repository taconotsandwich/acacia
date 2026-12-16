use acacia_ecs::World;
use acacia_editor_host::world_view::extensions::{
    WorldViewAssetStatus, WorldViewExtension, WorldViewExtensionProvider, collect_world_view_asset_ids,
    preload_world_view_assets, single_world_view_asset_status,
};

/// Loads the documents the World View's canvases name, and counts them
/// until they load.
struct UIDocumentAssets;

impl WorldViewExtension for UIDocumentAssets {
    fn preload_assets(&self, world: &World) {
        preload_world_view_assets::<acacia_ui_core::CompiledUIDocument>(
            world,
            collect_world_view_asset_ids::<acacia_ui_mount::UICanvas>(world, |canvas| canvas.document_id.id()),
        );
    }

    fn asset_status(&self, world: &World) -> WorldViewAssetStatus {
        single_world_view_asset_status::<acacia_ui_mount::UICanvas, acacia_ui_core::CompiledUIDocument>(
            world,
            |canvas| canvas.document_id.id(),
            |status, count| status.ui_documents = count,
        )
    }
}

const UI_DOCUMENT_ASSETS: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-ui",
    order: 30,
    create: || Box::new(UIDocumentAssets),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(UI_DOCUMENT_ASSETS);
}
