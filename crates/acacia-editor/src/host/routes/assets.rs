use acacia_asset::PlatformProfile;
use acacia_project::manifest::ProjectManifest;

use crate::{
    host::{
        command_response, importer_descriptor_value, EditorHost, EditorHostErrorKind,
        EditorHostRequest, EditorHostResponse, EditorHostValue,
    },
    service::EditorCommandResult,
};

pub(in crate::host) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match request.api.as_str() {
        "Acacia.Editor.Assets.EditorAssets.Import" => Some(host.import_asset_route(request)),
        #[cfg(feature = "editor-package-acacia-render3d")]
        "Acacia.Editor.Assets.EditorAssets.CreatePrimitiveMesh" => {
            Some(host.assets_create_primitive_route(request))
        }
        #[cfg(feature = "editor-package-acacia-render")]
        "Acacia.Editor.Assets.EditorAssets.CreateMaterial" => {
            Some(host.assets_create_material_route(request))
        }
        "Acacia.Editor.Assets.EditorAssets.CreateDataAsset" => {
            Some(host.assets_create_data_asset_route(request))
        }
        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.Assets.EditorAssets.CreateUIDocument" => {
            Some(host.assets_create_ui_document_route(request))
        }
        #[cfg(feature = "editor-package-acacia-animation")]
        "Acacia.Editor.Assets.EditorAssets.CreateAnimationClip" => {
            Some(host.assets_create_animation_clip_route(request))
        }
        #[cfg(feature = "editor-package-acacia-timeline")]
        "Acacia.Editor.Assets.EditorAssets.CreateTimeline" => {
            Some(host.assets_create_timeline_route(request))
        }
        "Acacia.Editor.Assets.AssetImporterRegistry.GetImporters" => {
            Some(importer_registry_route(host))
        }
        "Acacia.Editor.Assets.ManagedAssetImporter.Commit" => {
            Some(host.commit_managed_import_route(request))
        }
        "Acacia.Editor.Assets.EditorAssets.Refresh" => Some(host.refresh_assets_route(request)),
        "Acacia.Editor.Assets.EditorAssets.GetFolders" => Some(host.asset_folders_route(request)),
        "Acacia.Editor.Assets.EditorAssets.GetAssets" => Some(host.assets_in_folder_route(request)),
        "Acacia.Editor.Assets.EditorAssets.GetAsset" => Some(host.asset_by_id_route(request)),
        "Acacia.Editor.Assets.EditorAssets.GetAssetAtPath" => {
            Some(host.asset_at_path_route(request))
        }
        "Acacia.Editor.Assets.EditorAssets.GetPath" => Some(host.asset_path_route(request)),
        "Acacia.Editor.Assets.EditorAssets.Search" => Some(host.search_assets_route(request)),
        "Acacia.Editor.Assets.EditorAssets.GetPreview" => Some(host.asset_preview_route(request)),
        "Acacia.Editor.Assets.EditorAssets.GetDependencies" => {
            Some(host.asset_dependencies_route(request))
        }
        "Acacia.Editor.Assets.EditorAssets.Reimport" => Some(host.reimport_asset_route(request)),
        "Acacia.Editor.Assets.EditorAssets.Rename" => Some(host.rename_asset_route(request)),
        "Acacia.Editor.Assets.EditorAssets.Move" => Some(host.move_asset_route(request)),
        "Acacia.Editor.Assets.EditorAssets.Delete" => Some(host.delete_asset_route(request)),
        "Acacia.Editor.Assets.EditorAssets.CreateFolder" => {
            Some(host.create_asset_folder_route(request))
        }
        "Acacia.Editor.Assets.EditorAssets.DeleteFolder" => {
            Some(host.delete_asset_folder_route(request))
        }
        "Acacia.Editor.Assets.EditorAssets.GetLabels" => Some(host.asset_labels_route(request)),
        "Acacia.Editor.Assets.EditorAssets.SetLabels" => Some(host.set_asset_labels_route(request)),
        "Acacia.Editor.Assets.EditorAssets.SetField" => Some(host.set_asset_field_route(request)),
        "Acacia.Editor.Assets.NodeAssets.SetNodeField" => {
            Some(host.set_node_asset_node_field_route(request))
        }
        "Acacia.Editor.Assets.CssAssets.SetStylesheetField" => {
            Some(host.set_css_stylesheet_field_route(request))
        }
        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.UI.UIDocuments.SetElementField" => {
            Some(host.set_ui_document_element_field_route(request))
        }
        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.UI.UIDocuments.SetStylesheetField" => {
            Some(host.set_ui_document_stylesheet_field_route(request))
        }
        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.UI.UIDocuments.SetStyleProperty" => {
            Some(host.set_ui_document_style_property_route(request))
        }
        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.UI.UIDocuments.InsertElementTemplate" => {
            Some(host.insert_ui_document_element_template_route(request))
        }
        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.UI.UIDocuments.PrepareAuthoringIds" => {
            Some(host.prepare_ui_document_authoring_ids_route(request))
        }
        "Acacia.Editor.Assets.EditorAssets.StartAssetEditing"
        | "Acacia.Editor.Assets.EditorAssets.StopAssetEditing" => Some(command_response(
            EditorCommandResult::no_op(
                "Asset editing batch boundary recorded.",
                "assets",
                Vec::new(),
            ),
            None,
        )),
        _ => None,
    }
}

fn importer_registry_route(host: &EditorHost) -> EditorHostResponse {
    let project_path = host.service.project_path();
    if project_path.is_empty() {
        return EditorHostResponse::error(EditorHostErrorKind::State, "No project is open.");
    }
    let manifest = match ProjectManifest::load(std::path::Path::new(project_path)) {
        Ok(manifest) => manifest,
        Err(err) => {
            return EditorHostResponse::error(EditorHostErrorKind::Project, err.to_string());
        }
    };
    let packages = match manifest.resolve_engine_packages() {
        Ok(packages) => packages,
        Err(err) => {
            return EditorHostResponse::error(EditorHostErrorKind::Project, err.to_string());
        }
    };
    EditorHostResponse::success(Some(EditorHostValue::List(
        acacia_import::ImporterRegistry::with_profile_and_packages(
            PlatformProfile::default(),
            &packages,
        )
        .descriptors()
        .into_iter()
        .map(importer_descriptor_value)
        .collect(),
    )))
}
