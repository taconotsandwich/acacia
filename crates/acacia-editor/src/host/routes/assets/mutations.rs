use crate::{
    asset_tree::normalize_folder_arg,
    host::{
        asset_by_path, asset_folder_path, asset_refresh_options_arg, asset_refresh_outcome_value,
        command_response, list_string_arg, object_string_field, optional_string_arg, string_arg,
        EditorHost, EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
    },
    service::{EditorCommandResult, EditorCommandStatus},
};

pub(super) fn dispatch(
    host: &mut EditorHost,
    request: &EditorHostRequest,
) -> Option<EditorHostResponse> {
    match request.api.as_str() {
        "Acacia.Editor.Assets.EditorAssets.Import" => Some(host.import_asset_route(request)),
        "Acacia.Editor.Assets.ManagedAssetImporter.Commit" => {
            Some(host.commit_managed_import_route(request))
        }
        "Acacia.Editor.Assets.EditorAssets.Refresh" => Some(host.refresh_assets_route(request)),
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
        "Acacia.Editor.Assets.EditorAssets.SetLabels" => Some(host.set_asset_labels_route(request)),
        "Acacia.Editor.Assets.EditorAssets.SetField" => Some(host.set_asset_field_route(request)),
        "Acacia.Editor.Assets.NodeAssets.SetNodeField" => {
            Some(host.set_node_asset_node_field_route(request))
        }
        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.Assets.CssAssets.SetStylesheetField" => {
            Some(host.set_css_stylesheet_field_route(request))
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
    pub(super) fn import_asset_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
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

    pub(super) fn refresh_assets_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let options = match asset_refresh_options_arg(request) {
            Ok(options) => options,
            Err(response) => return response,
        };
        let (result, outcome) = self.service.refresh_assets_with_options(options);
        let value = outcome.map(asset_refresh_outcome_value);
        command_response(result, value)
    }

    pub(super) fn set_asset_labels_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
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

    pub(super) fn set_asset_field_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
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

    pub(super) fn set_node_asset_node_field_route(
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

    #[cfg(feature = "editor-package-acacia-ui")]
    pub(super) fn set_css_stylesheet_field_route(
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

    pub(super) fn reimport_asset_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let id = match string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        let result = self.service.reimport_asset(&id);
        command_response(result, Some(id.into()))
    }

    pub(super) fn rename_asset_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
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

    pub(super) fn move_asset_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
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

    pub(super) fn delete_asset_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let id = match string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        command_response(self.service.delete_asset(&id), None)
    }

    pub(super) fn create_asset_folder_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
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

    pub(super) fn delete_asset_folder_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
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

    pub(super) fn commit_managed_import_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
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
