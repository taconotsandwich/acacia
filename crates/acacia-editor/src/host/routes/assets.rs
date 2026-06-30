use std::collections::BTreeMap;

use acacia_asset::PlatformProfile;
use acacia_core::AssetId;
use acacia_project::manifest::ProjectManifest;

#[cfg(feature = "editor-package-acacia-render")]
use crate::host::optional_color_arg;
#[cfg(any(
    feature = "editor-package-acacia-animation",
    feature = "editor-package-acacia-timeline"
))]
use crate::host::request_number;
use crate::{
    asset_tree::{
        asset_parent_folder, immediate_child_folder, is_user_visible_path, join_asset_folder,
        normalize_folder_arg,
    },
    host::{
        asset_by_id, asset_by_path, asset_folder_path, asset_folder_path_allow_root,
        asset_preview_dimensions, asset_refresh_options_arg, asset_refresh_outcome_value,
        asset_value, command_response, importer_descriptor_value, list_string_arg, object,
        object_field, object_list_string_field, object_string_field, optional_string_arg,
        read_editor_import_manifest, string_arg, EditorHost, EditorHostErrorKind,
        EditorHostRequest, EditorHostResponse, EditorHostValue,
    },
    service::{EditorCommandResult, EditorCommandStatus},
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

impl EditorHost {
    fn import_asset_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        let force = request
            .arguments
            .get("force")
            .and_then(EditorHostValue::as_bool)
            .unwrap_or(false);
        let importer_id = optional_string_arg(request, "importerId");
        let result = self
            .service
            .import_asset_with_options(&path, force, importer_id.as_deref());
        let value = if result.status == EditorCommandStatus::Failed {
            None
        } else {
            asset_by_path(&self.service.snapshot(), &path).map(|asset| asset.id.into())
        };
        command_response(result, value)
    }

    fn refresh_assets_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let options = match asset_refresh_options_arg(request) {
            Ok(options) => options,
            Err(response) => return response,
        };
        let (result, outcome) = self.service.refresh_assets_with_options(options);
        let value = outcome.map(asset_refresh_outcome_value);
        command_response(result, value)
    }

    #[cfg(feature = "editor-package-acacia-render3d")]
    fn assets_create_primitive_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let shape = match string_arg(request, "shape") {
            Ok(shape) => shape,
            Err(response) => return response,
        };
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        let (result, asset_id) = self.service.create_primitive_mesh(&shape, &name);
        command_response(result, asset_id.map(EditorHostValue::String))
    }

    #[cfg(feature = "editor-package-acacia-render")]
    fn assets_create_material_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        let base_color = match optional_color_arg(request, "baseColor") {
            Ok(color) => color.unwrap_or([1.0, 1.0, 1.0, 1.0]),
            Err(response) => return response,
        };
        let (result, asset_id) = self.service.create_material(&name, base_color);
        command_response(result, asset_id.map(EditorHostValue::String))
    }

    fn assets_create_data_asset_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let type_name = match string_arg(request, "typeName") {
            Ok(type_name) => type_name,
            Err(response) => return response,
        };
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        let (result, asset_id) = self.service.create_data_asset(&type_name, &name);
        command_response(result, asset_id.map(EditorHostValue::String))
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    fn assets_create_ui_document_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        let (result, path) = self.service.create_ui_document(&name);
        command_response(result, path.map(EditorHostValue::String))
    }

    #[cfg(feature = "editor-package-acacia-animation")]
    fn assets_create_animation_clip_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        let duration = request_number(request, "duration").unwrap_or(1.0) as f32;
        let sample_rate = request_number(request, "sampleRate").unwrap_or(30.0) as f32;
        let (result, path) = self
            .service
            .create_animation_clip(&name, duration, sample_rate);
        command_response(result, path.map(EditorHostValue::String))
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    fn assets_create_timeline_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        let duration = request_number(request, "duration").unwrap_or(5.0) as f32;
        let (result, path) = self.service.create_timeline(&name, duration);
        command_response(result, path.map(EditorHostValue::String))
    }

    fn asset_at_path_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        EditorHostResponse::success(asset_by_path(&self.service.snapshot(), &path).map(asset_value))
    }

    fn asset_by_id_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let id = match string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        let Some(asset) = asset_by_id(&self.service.snapshot(), &id) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::Asset,
                format!("Asset '{id}' was not found."),
            );
        };
        EditorHostResponse::success(Some(asset_value(asset)))
    }

    fn assets_in_folder_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let folder = match string_arg(request, "folder") {
            Ok(folder) => normalize_folder_arg(&folder),
            Err(response) => return response,
        };
        let assets = self
            .service
            .snapshot()
            .assets
            .into_iter()
            .filter(|asset| asset_parent_folder(&asset.path) == folder)
            .map(asset_value)
            .collect();
        EditorHostResponse::success(Some(EditorHostValue::List(assets)))
    }

    fn asset_folders_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let folder = match string_arg(request, "path") {
            Ok(folder) => normalize_folder_arg(&folder),
            Err(response) => return response,
        };
        let snapshot = self.service.snapshot();
        let mut folders = BTreeMap::<String, (u64, u64)>::new();
        if let Ok(parent_path) = asset_folder_path_allow_root(&snapshot, &folder) {
            if let Ok(entries) = std::fs::read_dir(parent_path) {
                for entry in entries.flatten() {
                    if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                        let name = entry.file_name().to_string_lossy().to_string();
                        let child = join_asset_folder(&folder, &name);
                        if !is_user_visible_path(&child) {
                            continue;
                        }
                        folders.entry(child).or_default();
                    }
                }
            }
        }
        for asset in &snapshot.assets {
            if !is_user_visible_path(&asset.path) {
                continue;
            }
            let parent = asset_parent_folder(&asset.path);
            if parent == folder {
                continue;
            }
            if let Some(child) = immediate_child_folder(&folder, &parent) {
                folders.entry(child).or_default().1 += 1;
            }
        }
        for asset in &snapshot.assets {
            if !is_user_visible_path(&asset.path) {
                continue;
            }
            let parent = asset_parent_folder(&asset.path);
            if let Some((asset_count, _)) = folders.get_mut(&parent) {
                *asset_count += 1;
            }
        }
        EditorHostResponse::success(Some(EditorHostValue::List(
            folders
                .into_iter()
                .map(|(path, (asset_count, child_count))| {
                    let name = path.rsplit('/').next().unwrap_or(&path).to_string();
                    object([
                        ("path", path.into()),
                        ("name", name.into()),
                        ("assetCount", asset_count.into()),
                        ("childFolderCount", child_count.into()),
                    ])
                })
                .collect(),
        )))
    }

    fn search_assets_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let query = request.arguments.get("query");
        let text = query
            .and_then(object_field)
            .and_then(|fields| object_string_field(fields, "text"))
            .unwrap_or_default()
            .to_lowercase();
        let folder = query
            .and_then(object_field)
            .and_then(|fields| object_string_field(fields, "folder"))
            .map(|folder| normalize_folder_arg(&folder));
        let type_name = query
            .and_then(object_field)
            .and_then(|fields| object_string_field(fields, "typeName"));
        let assets = self
            .service
            .snapshot()
            .assets
            .into_iter()
            .filter(|asset| {
                text.is_empty()
                    || asset.name.to_lowercase().contains(&text)
                    || asset.path.to_lowercase().contains(&text)
            })
            .filter(|asset| {
                folder.as_ref().is_none_or(|folder| {
                    asset.path == *folder || asset.path.starts_with(&format!("{folder}/"))
                })
            })
            .filter(|asset| {
                type_name
                    .as_ref()
                    .is_none_or(|type_name| &asset.kind == type_name)
            })
            .filter(|asset| {
                let labels = query
                    .and_then(object_field)
                    .and_then(|fields| object_list_string_field(fields, "labels"));
                labels
                    .as_ref()
                    .is_none_or(|labels| labels.iter().all(|label| asset.labels.contains(label)))
            })
            .map(asset_value)
            .collect::<Vec<_>>();
        EditorHostResponse::success(Some(object([
            ("totalCount", (assets.len() as u64).into()),
            ("assets", EditorHostValue::List(assets)),
        ])))
    }

    fn asset_preview_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let id = match string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        let snapshot = self.service.snapshot();
        let Some(asset) = asset_by_id(&snapshot, &id) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::Asset,
                format!("Asset '{id}' was not found."),
            );
        };
        let dimensions = match asset_preview_dimensions(&snapshot, &asset) {
            Ok(dimensions) => dimensions,
            Err(response) => return response,
        };
        let (width, height) = dimensions.unwrap_or((0, 0));
        EditorHostResponse::success(Some(object([
            ("asset", id.into()),
            ("width", u64::from(width).into()),
            ("height", u64::from(height).into()),
            ("texture", EditorHostValue::Null),
        ])))
    }

    fn asset_dependencies_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let id = match string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        let snapshot = self.service.snapshot();
        if asset_by_id(&snapshot, &id).is_none() {
            return EditorHostResponse::error(
                EditorHostErrorKind::Asset,
                format!("Asset '{id}' was not found."),
            );
        }
        let Ok(asset_id) = id.parse::<AssetId>() else {
            return EditorHostResponse::error(
                EditorHostErrorKind::Asset,
                format!("Asset '{id}' has an invalid id."),
            );
        };
        let manifest = read_editor_import_manifest(&snapshot);
        let (direct_dependencies, referenced_by) = match manifest {
            Ok(manifest) => (
                manifest
                    .dependencies_of(asset_id)
                    .into_iter()
                    .map(|id| EditorHostValue::String(id.to_string()))
                    .collect(),
                manifest
                    .dependents_of(asset_id)
                    .into_iter()
                    .map(|id| EditorHostValue::String(id.to_string()))
                    .collect(),
            ),
            Err(err) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::Asset,
                    format!("Failed to read asset dependency manifest: {err}"),
                );
            }
        };
        EditorHostResponse::success(Some(object([
            ("asset", id.into()),
            (
                "directDependencies",
                EditorHostValue::List(direct_dependencies),
            ),
            ("referencedBy", EditorHostValue::List(referenced_by)),
        ])))
    }

    fn asset_labels_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let id = match string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        let Some(asset) = asset_by_id(&self.service.snapshot(), &id) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::Asset,
                format!("Asset '{id}' was not found."),
            );
        };
        EditorHostResponse::success(Some(EditorHostValue::List(
            asset
                .labels
                .into_iter()
                .map(EditorHostValue::String)
                .collect(),
        )))
    }

    fn set_asset_labels_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let id = match string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        let labels = match list_string_arg(request, "labels") {
            Ok(labels) => labels,
            Err(response) => return response,
        };
        command_response(self.service.set_asset_labels(&id, labels), None)
    }

    fn set_asset_field_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let id = match string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        let field = match string_arg(request, "field") {
            Ok(field) => field,
            Err(response) => return response,
        };
        let value = match string_arg(request, "value") {
            Ok(value) => value,
            Err(response) => return response,
        };
        command_response(self.service.set_asset_field(&id, &field, &value), None)
    }

    fn set_node_asset_node_field_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let asset = match string_arg(request, "asset") {
            Ok(asset) => asset,
            Err(response) => return response,
        };
        let node = match string_arg(request, "node") {
            Ok(node) => node,
            Err(response) => return response,
        };
        let field = match string_arg(request, "field") {
            Ok(field) => field,
            Err(response) => return response,
        };
        let value = match string_arg(request, "value") {
            Ok(value) => value,
            Err(response) => return response,
        };
        command_response(
            self.service
                .set_node_asset_node_field(&asset, &node, &field, &value),
            None,
        )
    }

    fn set_css_stylesheet_field_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let asset = match string_arg(request, "asset") {
            Ok(asset) => asset,
            Err(response) => return response,
        };
        let field = match string_arg(request, "field") {
            Ok(field) => field,
            Err(response) => return response,
        };
        let value = match string_arg(request, "value") {
            Ok(value) => value,
            Err(response) => return response,
        };
        command_response(
            self.service
                .set_css_stylesheet_field(&asset, &field, &value),
            None,
        )
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    fn set_ui_document_element_field_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let asset = match string_arg(request, "asset") {
            Ok(asset) => asset,
            Err(response) => return response,
        };
        let element = match string_arg(request, "element") {
            Ok(element) => element,
            Err(response) => return response,
        };
        let field = match string_arg(request, "field") {
            Ok(field) => field,
            Err(response) => return response,
        };
        let value = match string_arg(request, "value") {
            Ok(value) => value,
            Err(response) => return response,
        };
        command_response(
            self.service
                .set_ui_document_element_field(&asset, &element, &field, &value),
            None,
        )
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    fn set_ui_document_stylesheet_field_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let asset = match string_arg(request, "asset") {
            Ok(asset) => asset,
            Err(response) => return response,
        };
        let href = match string_arg(request, "href") {
            Ok(href) => href,
            Err(response) => return response,
        };
        let field = match string_arg(request, "field") {
            Ok(field) => field,
            Err(response) => return response,
        };
        let value = match string_arg(request, "value") {
            Ok(value) => value,
            Err(response) => return response,
        };
        command_response(
            self.service
                .set_ui_document_stylesheet_field(&asset, &href, &field, &value),
            None,
        )
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    fn set_ui_document_style_property_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let asset = match string_arg(request, "asset") {
            Ok(asset) => asset,
            Err(response) => return response,
        };
        let element = match string_arg(request, "element") {
            Ok(element) => element,
            Err(response) => return response,
        };
        let property = match string_arg(request, "property") {
            Ok(property) => property,
            Err(response) => return response,
        };
        let value = match string_arg(request, "value") {
            Ok(value) => value,
            Err(response) => return response,
        };
        command_response(
            self.service
                .set_ui_document_style_property(&asset, &element, &property, &value),
            None,
        )
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    fn insert_ui_document_element_template_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let asset = match string_arg(request, "asset") {
            Ok(asset) => asset,
            Err(response) => return response,
        };
        let parent = optional_string_arg(request, "parent").unwrap_or_default();
        let template = match string_arg(request, "template") {
            Ok(template) => template,
            Err(response) => return response,
        };
        let (result, inserted_id) = self
            .service
            .insert_ui_document_template(&asset, &parent, &template);
        command_response(result, inserted_id.map(EditorHostValue::String))
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    fn prepare_ui_document_authoring_ids_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let asset = match string_arg(request, "asset") {
            Ok(asset) => asset,
            Err(response) => return response,
        };
        command_response(self.service.prepare_ui_document_authoring_ids(&asset), None)
    }

    fn asset_path_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let id = match string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        let Some(asset) = self
            .service
            .snapshot()
            .assets
            .into_iter()
            .find(|asset| asset.id == id)
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::Asset,
                format!("Asset '{id}' was not found."),
            );
        };
        EditorHostResponse::success(Some(asset.path.into()))
    }

    fn reimport_asset_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let id = match string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        let result = self.service.reimport_asset(&id);
        command_response(result, Some(id.into()))
    }

    fn rename_asset_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let id = match string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        let new_name = match string_arg(request, "newName") {
            Ok(new_name) => new_name,
            Err(response) => return response,
        };
        command_response(self.service.rename_asset(&id, &new_name), None)
    }

    fn move_asset_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let id = match string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        let target_folder = match string_arg(request, "targetFolder") {
            Ok(target_folder) => target_folder,
            Err(response) => return response,
        };
        command_response(self.service.move_asset(&id, &target_folder), None)
    }

    fn delete_asset_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let id = match string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        command_response(self.service.delete_asset(&id), None)
    }

    fn create_asset_folder_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let parent = match string_arg(request, "parent") {
            Ok(parent) => parent,
            Err(response) => return response,
        };
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        command_response(self.service.create_asset_folder(&parent, &name), None)
    }

    fn delete_asset_folder_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => normalize_folder_arg(&path),
            Err(response) => return response,
        };
        let snapshot = self.service.snapshot();
        let folder_path = match asset_folder_path(&snapshot, &path) {
            Ok(path) => path,
            Err(response) => return response,
        };
        match std::fs::remove_dir(&folder_path) {
            Ok(()) => command_response(
                EditorCommandResult::succeeded(
                    format!("Deleted asset folder {path}."),
                    "assets",
                    vec![crate::service::EditorRefreshHint::Assets],
                ),
                None,
            ),
            Err(err) => EditorHostResponse::error(
                EditorHostErrorKind::Io,
                format!("Delete asset folder failed: {err}"),
            ),
        }
    }

    fn commit_managed_import_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let outputs = match request.arguments.get("outputs") {
            Some(EditorHostValue::List(outputs)) => outputs,
            _ => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    format!("Route '{}' requires list argument 'outputs'.", request.api),
                );
            }
        };
        if outputs.is_empty() {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!("Route '{}' requires at least one output.", request.api),
            );
        }

        let mut parsed_outputs = Vec::new();
        for output in outputs {
            let EditorHostValue::Object(fields) = output else {
                return EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    format!("Route '{}' requires output objects.", request.api),
                );
            };
            let asset_id = match object_string_field(fields, "asset") {
                Some(value) => value,
                None => {
                    return EditorHostResponse::error(
                        EditorHostErrorKind::InvalidArguments,
                        format!("Route '{}' requires output asset ids.", request.api),
                    );
                }
            };
            let path = match object_string_field(fields, "path") {
                Some(value) => value,
                None => {
                    return EditorHostResponse::error(
                        EditorHostErrorKind::InvalidArguments,
                        format!("Route '{}' requires output paths.", request.api),
                    );
                }
            };
            let type_name = match object_string_field(fields, "typeName") {
                Some(value) => value,
                None => {
                    return EditorHostResponse::error(
                        EditorHostErrorKind::InvalidArguments,
                        format!("Route '{}' requires output type names.", request.api),
                    );
                }
            };

            parsed_outputs.push(crate::project::ManagedProjectAssetOutput {
                asset_id,
                path,
                type_name,
            });
        }

        let first_asset_id = parsed_outputs[0].asset_id.clone();
        let result = self.service.register_managed_asset_outputs(&parsed_outputs);
        let value = (result.status != EditorCommandStatus::Failed)
            .then_some(EditorHostValue::String(first_asset_id));
        command_response(result, value)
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
