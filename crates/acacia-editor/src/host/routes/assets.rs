use crate::session::EditorSession;
mod create;
mod mutations;
mod query;
mod registry;
#[cfg(feature = "editor-package-acacia-ui")]
mod ui_documents;

use acacia_editor_protocol::{routes::AssetsRoute, EditorHostRequest, EditorHostResponse};

#[cfg(any(
    not(feature = "editor-package-acacia-render3d"),
    not(feature = "editor-package-acacia-render"),
    not(feature = "editor-package-acacia-ui"),
    not(feature = "editor-package-acacia-animation"),
    not(feature = "editor-package-acacia-timeline")
))]
use acacia_editor_protocol::EditorHostErrorKind;

use crate::{host::command_response, session::EditorCommandResult};

pub(in crate::host) fn dispatch(
    host: &mut EditorSession,
    route: AssetsRoute,
    request: &EditorHostRequest,
) -> EditorHostResponse {
    match route {
        AssetsRoute::AssetsEditorAssetsImport => host.import_asset_route(request),
        #[cfg(feature = "editor-package-acacia-render3d")]
        AssetsRoute::AssetsEditorAssetsCreatePrimitiveMesh => {
            host.assets_create_primitive_route(request)
        }
        #[cfg(not(feature = "editor-package-acacia-render3d"))]
        AssetsRoute::AssetsEditorAssetsCreatePrimitiveMesh => unavailable("acacia-render3d"),
        #[cfg(feature = "editor-package-acacia-render")]
        AssetsRoute::AssetsEditorAssetsCreateMaterial => host.assets_create_material_route(request),
        #[cfg(not(feature = "editor-package-acacia-render"))]
        AssetsRoute::AssetsEditorAssetsCreateMaterial => unavailable("acacia-render"),
        AssetsRoute::AssetsEditorAssetsCreateDataAsset => {
            host.assets_create_data_asset_route(request)
        }
        #[cfg(feature = "editor-package-acacia-ui")]
        AssetsRoute::AssetsEditorAssetsCreateUIDocument => {
            with_ui_package(host, |host| host.assets_create_ui_document_route(request))
        }
        #[cfg(not(feature = "editor-package-acacia-ui"))]
        AssetsRoute::AssetsEditorAssetsCreateUIDocument => unavailable("acacia-ui"),
        #[cfg(feature = "editor-package-acacia-animation")]
        AssetsRoute::AssetsEditorAssetsCreateAnimationClip => {
            host.assets_create_animation_clip_route(request)
        }
        #[cfg(not(feature = "editor-package-acacia-animation"))]
        AssetsRoute::AssetsEditorAssetsCreateAnimationClip => unavailable("acacia-animation"),
        #[cfg(feature = "editor-package-acacia-timeline")]
        AssetsRoute::AssetsEditorAssetsCreateTimeline => host.assets_create_timeline_route(request),
        #[cfg(not(feature = "editor-package-acacia-timeline"))]
        AssetsRoute::AssetsEditorAssetsCreateTimeline => unavailable("acacia-timeline"),
        AssetsRoute::AssetsAssetImporterRegistryGetImporters => {
            registry::importer_registry_route(host)
        }
        AssetsRoute::AssetsManagedAssetImporterCommit => host.commit_managed_import_route(request),
        AssetsRoute::AssetsEditorAssetsRefresh => host.refresh_assets_route(request),
        AssetsRoute::AssetsEditorAssetsGetFolders => host.asset_folders_route(request),
        AssetsRoute::AssetsEditorAssetsGetAssets => host.assets_in_folder_route(request),
        AssetsRoute::AssetsEditorAssetsGetAsset => host.asset_by_id_route(request),
        AssetsRoute::AssetsEditorAssetsGetAssetAtPath => host.asset_at_path_route(request),
        AssetsRoute::AssetsEditorAssetsGetPath => host.asset_path_route(request),
        AssetsRoute::AssetsEditorAssetsSearch => host.search_assets_route(request),
        AssetsRoute::AssetsEditorAssetsGetPreview => host.asset_preview_route(request),
        AssetsRoute::AssetsEditorAssetsGetDependencies => host.asset_dependencies_route(request),
        AssetsRoute::AssetsEditorAssetsReimport => host.reimport_asset_route(request),
        AssetsRoute::AssetsEditorAssetsRename => host.rename_asset_route(request),
        AssetsRoute::AssetsEditorAssetsMove => host.move_asset_route(request),
        AssetsRoute::AssetsEditorAssetsDelete => host.delete_asset_route(request),
        AssetsRoute::AssetsEditorAssetsCreateFolder => host.create_asset_folder_route(request),
        AssetsRoute::AssetsEditorAssetsDeleteFolder => host.delete_asset_folder_route(request),
        AssetsRoute::AssetsEditorAssetsGetLabels => host.asset_labels_route(request),
        AssetsRoute::AssetsEditorAssetsSetLabels => host.set_asset_labels_route(request),
        AssetsRoute::AssetsEditorAssetsSetField => host.set_asset_field_route(request),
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
    not(feature = "editor-package-acacia-render3d"),
    not(feature = "editor-package-acacia-render"),
    not(feature = "editor-package-acacia-ui"),
    not(feature = "editor-package-acacia-animation"),
    not(feature = "editor-package-acacia-timeline")
))]
fn unavailable(package: &str) -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::MissingRoute,
        format!("This editor build does not include engine package '{package}'."),
    )
}
