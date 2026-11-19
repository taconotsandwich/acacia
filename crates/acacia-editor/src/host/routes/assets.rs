use crate::session::EditorSession;
mod bytes;
mod create;
pub(in crate::host) mod fields;
mod mutations;
#[cfg(feature = "editor-package-acacia-ui")]
mod ui_documents;

use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, routes::AssetsRoute};

#[cfg(any(
    not(feature = "editor-package-acacia-rendering3d"),
    not(feature = "editor-package-acacia-rendering"),
    not(feature = "editor-package-acacia-ui"),
    not(feature = "editor-package-acacia-animation3d"),
    not(feature = "editor-package-acacia-timeline")
))]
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
        #[cfg(feature = "editor-package-acacia-rendering")]
        AssetsRoute::AssetsEditorAssetsCreateMaterial => host.assets_create_material_route(request),
        #[cfg(not(feature = "editor-package-acacia-rendering"))]
        AssetsRoute::AssetsEditorAssetsCreateMaterial => unavailable("acacia-rendering"),
        AssetsRoute::AssetsEditorAssetsCreateDataAsset => {
            host.assets_create_data_asset_route(request)
        }
        #[cfg(feature = "editor-package-acacia-ui")]
        AssetsRoute::AssetsEditorAssetsCreateUIDocument => {
            with_ui_package(host, |host| host.assets_create_ui_document_route(request))
        }
        #[cfg(not(feature = "editor-package-acacia-ui"))]
        AssetsRoute::AssetsEditorAssetsCreateUIDocument => unavailable("acacia-ui"),
        #[cfg(feature = "editor-package-acacia-animation3d")]
        AssetsRoute::AssetsEditorAssetsCreateAnimationClip => {
            host.assets_create_animation_clip_route(request)
        }
        #[cfg(not(feature = "editor-package-acacia-animation3d"))]
        AssetsRoute::AssetsEditorAssetsCreateAnimationClip => unavailable("acacia-animation3d"),
        #[cfg(feature = "editor-package-acacia-timeline")]
        AssetsRoute::AssetsEditorAssetsCreateTimeline => host.assets_create_timeline_route(request),
        #[cfg(not(feature = "editor-package-acacia-timeline"))]
        AssetsRoute::AssetsEditorAssetsCreateTimeline => unavailable("acacia-timeline"),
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
        #[cfg(feature = "editor-package-acacia-ui")]
        AssetsRoute::AssetsCssAssetsSetStylesheetField => {
            host.set_css_stylesheet_field_route(request)
        }
        #[cfg(feature = "editor-package-acacia-ui")]
        AssetsRoute::UIUIDocumentsSetElementField => with_ui_package(host, |host| {
            host.set_ui_document_element_field_route(request)
        }),
        #[cfg(feature = "editor-package-acacia-ui")]
        AssetsRoute::UIUIDocumentsSetStylesheetField => with_ui_package(host, |host| {
            host.set_ui_document_stylesheet_field_route(request)
        }),
        #[cfg(feature = "editor-package-acacia-ui")]
        AssetsRoute::UIUIDocumentsSetStyleProperty => with_ui_package(host, |host| {
            host.set_ui_document_style_property_route(request)
        }),
        #[cfg(feature = "editor-package-acacia-ui")]
        AssetsRoute::UIUIDocumentsInsertElementTemplate => with_ui_package(host, |host| {
            host.insert_ui_document_element_template_route(request)
        }),
        #[cfg(feature = "editor-package-acacia-ui")]
        AssetsRoute::UIUIDocumentsPrepareAuthoringIds => with_ui_package(host, |host| {
            host.prepare_ui_document_authoring_ids_route(request)
        }),
        #[cfg(not(feature = "editor-package-acacia-ui"))]
        AssetsRoute::AssetsCssAssetsSetStylesheetField
        | AssetsRoute::UIUIDocumentsSetElementField
        | AssetsRoute::UIUIDocumentsSetStylesheetField
        | AssetsRoute::UIUIDocumentsSetStyleProperty
        | AssetsRoute::UIUIDocumentsInsertElementTemplate
        | AssetsRoute::UIUIDocumentsPrepareAuthoringIds => unavailable("acacia-ui"),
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

#[cfg(feature = "editor-package-acacia-ui")]
fn with_ui_package(
    host: &mut EditorSession,
    action: impl FnOnce(&mut EditorSession) -> EditorHostResponse,
) -> EditorHostResponse {
    match ui_documents::require_ui_package(host) {
        Ok(()) => action(host),
        Err(response) => response,
    }
}

#[cfg(any(
    not(feature = "editor-package-acacia-rendering3d"),
    not(feature = "editor-package-acacia-rendering"),
    not(feature = "editor-package-acacia-ui"),
    not(feature = "editor-package-acacia-animation3d"),
    not(feature = "editor-package-acacia-timeline")
))]
fn unavailable(package: &str) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::MissingRoute,
        format!("This editor build does not include engine package '{package}'."),
    )
}
