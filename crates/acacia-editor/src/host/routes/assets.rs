use crate::session::EditorSession;
mod bytes;
mod create;
pub(in crate::host) mod fields;
mod mutations;

use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, routes::AssetsRoute};

use acacia_editor_protocol::EditorHostErrorKind;

use crate::{
    host::{command_response, queries::assets as snapshot_queries},
    session::EditorCommandResult,
};

pub(in crate::host) fn dispatch(
    host: &mut EditorSession,
    route: AssetsRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        AssetsRoute::AssetsTileset3DGetTiles => {
            snapshot_queries::tileset_tiles(&host.snapshot(), request)
        }
        AssetsRoute::AssetsEditorAssetsImport => host.import_asset_route(request),
        #[cfg(feature = "editor-package-acacia-rendering3d")]
        AssetsRoute::AssetsEditorAssetsCreatePrimitiveMesh => {
            host.assets_create_primitive_route(request)
        }
        #[cfg(not(feature = "editor-package-acacia-rendering3d"))]
        AssetsRoute::AssetsEditorAssetsCreatePrimitiveMesh => unavailable("acacia-rendering3d"),
        AssetsRoute::AssetsEditorAssetsCreateMaterial => host.assets_create_material_route(request),
        AssetsRoute::AssetsEditorAssetsCreateDataAsset => {
            host.assets_create_data_asset_route(request)
        }
        AssetsRoute::AssetsEditorAssetsCreateAnimationClip => {
            match crate::package::new_asset("animation-clip").and_then(|kind| kind.create_route) {
                Some(route) => route(host, request),
                None => unavailable("acacia-animation3d"),
            }
        }
        AssetsRoute::AssetsEditorAssetsCreateTimeline => {
            match crate::package::new_asset("timeline").and_then(|kind| kind.create_route) {
                Some(route) => route(host, request),
                None => unavailable("acacia-timeline"),
            }
        }
        AssetsRoute::AssetsAssetImporterRegistryGetImporters => {
            snapshot_queries::importer_registry(&host.snapshot())
        }
        AssetsRoute::AssetsEditorAssetsRefresh => host.refresh_assets_route(request),
        AssetsRoute::AssetsEditorAssetsGetFolders => {
            snapshot_queries::asset_folders(&host.snapshot(), request)
        }
        AssetsRoute::AssetsEditorAssetsGetAssets => {
            snapshot_queries::assets_in_folder(&host.snapshot(), request)
        }
        AssetsRoute::AssetsEditorAssetsGetAsset => {
            snapshot_queries::asset_by_id_route(&host.snapshot(), request)
        }
        AssetsRoute::AssetsEditorAssetsGetAssetAtPath => {
            snapshot_queries::asset_at_path(&host.snapshot(), request)
        }
        AssetsRoute::AssetsEditorAssetsGetPath => {
            snapshot_queries::asset_path(&host.snapshot(), request)
        }
        AssetsRoute::AssetsEditorAssetsSearch => {
            snapshot_queries::search_assets(&host.snapshot(), request)
        }
        AssetsRoute::AssetsEditorAssetsGetPreview => {
            snapshot_queries::asset_preview(&host.snapshot(), request)
        }
        AssetsRoute::AssetsEditorAssetsGetDependencies => {
            snapshot_queries::asset_dependencies(&host.snapshot(), request)
        }
        AssetsRoute::AssetsEditorAssetsReimport => host.reimport_asset_route(request),
        AssetsRoute::AssetsEditorAssetsRename => host.rename_asset_route(request),
        AssetsRoute::AssetsEditorAssetsMove => host.move_asset_route(request),
        AssetsRoute::AssetsEditorAssetsDelete => host.delete_asset_route(request),
        AssetsRoute::AssetsEditorAssetsCreateFolder => host.create_asset_folder_route(request),
        AssetsRoute::AssetsEditorAssetsDeleteFolder => host.delete_asset_folder_route(request),
        AssetsRoute::AssetsEditorAssetsGetLabels => {
            snapshot_queries::asset_labels(&host.snapshot(), request)
        }
        AssetsRoute::AssetsEditorAssetsSetLabels => host.set_asset_labels_route(request),
        AssetsRoute::AssetsEditorAssetsSetField => host.set_asset_field_route(request),
        AssetsRoute::AssetsEditorAssetsReadBytes => {
            snapshot_queries::asset_bytes(&host.snapshot(), request)
        }
        AssetsRoute::AssetsEditorAssetsWriteBytes => host.write_asset_bytes_route(request),
        AssetsRoute::AssetsEditorAssetsGetSourceRevision => {
            snapshot_queries::asset_source_revision(&host.snapshot(), request)
        }
        AssetsRoute::AssetsEditorAssetsEditFields => host.edit_asset_fields_route(request),
        AssetsRoute::AssetsNodeAssetsSetNodeField => host.set_node_asset_node_field_route(request),
        AssetsRoute::AssetsEditorAssetsStartAssetEditing
        | AssetsRoute::AssetsEditorAssetsStopAssetEditing => command_response(
            EditorCommandResult::no_op(
                "Asset editing batch boundary recorded.",
                "assets",
                Vec::new(),
            ),
            None,
        ),
    }
}

fn unavailable(package: &str) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::MissingRoute,
        format!("This editor build does not include engine package '{package}'."),
    )
}
