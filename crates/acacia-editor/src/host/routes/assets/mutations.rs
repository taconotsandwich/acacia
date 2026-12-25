use crate::asset_tree::asset_path_in_folder;
use crate::host::{
    queries::assets::missing_asset_response,
    route_args::{asset_refresh_options_arg, list_string_arg, string_arg, string_args},
    values::{
        AssetImportRequest, asset_import_report, asset_import_request, asset_refresh_outcome_value, command_response,
    },
};
use crate::session::EditorSession;
use acacia_editor_protocol::{EditorHostRequest, EditorHostResponse, EditorHostValue};

impl EditorSession {
    /// A bare session imports before it answers.
    pub(super) fn import_assets_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let AssetImportRequest { paths, force } = match asset_import_request(request) {
            Ok(import) => import,
            Err(response) => return response,
        };
        let (result, imported) = self.import_assets(&paths, force);
        let value = imported.map(|assets| EditorHostValue::from_json(asset_import_report(&assets)));
        command_response(result, value)
    }

    pub(super) fn refresh_assets_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let options = match asset_refresh_options_arg(request) {
            Ok(options) => options,
            Err(response) => return response,
        };
        let (result, outcome) = self.refresh_assets_with_options(options);
        let value = outcome.map(asset_refresh_outcome_value);
        command_response(result, value)
    }

    pub(super) fn set_asset_labels_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let id = match string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        let labels = match list_string_arg(request, "labels") {
            Ok(labels) => labels,
            Err(response) => return response,
        };
        command_response(self.set_asset_labels(&id, labels), None)
    }

    pub(super) fn set_asset_field_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let [id, field, value] = match string_args(request, ["id", "field", "value"]) {
            Ok(args) => args,
            Err(response) => return response,
        };
        command_response(self.set_asset_field(&id, &field, &value), None)
    }

    pub(super) fn set_node_asset_node_field_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let [asset, node, field, value] = match string_args(request, ["asset", "node", "field", "value"]) {
            Ok(args) => args,
            Err(response) => return response,
        };
        command_response(self.set_node_asset_node_field(&asset, &node, &field, &value), None)
    }

    pub(super) fn rename_asset_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let [id, new_name] = match string_args(request, ["id", "newName"]) {
            Ok(args) => args,
            Err(response) => return response,
        };
        command_response(self.rename_asset(&id, &new_name), None)
    }

    /// Move an asset into the folder the request names, in the spelling the
    /// folder routes take. The asset keeps its file name.
    pub(super) fn move_asset_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let [id, target_folder] = match string_args(request, ["id", "targetFolder"]) {
            Ok(args) => args,
            Err(response) => return response,
        };
        let Some(asset) = self.assets().iter().find(|asset| asset.id == id) else {
            return missing_asset_response(&id);
        };
        let target_path = asset_path_in_folder(&asset.path, &target_folder);
        command_response(self.move_asset(&id, &target_path), None)
    }

    pub(super) fn delete_asset_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let id = match string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        command_response(self.delete_asset(&id), None)
    }

    pub(super) fn create_asset_folder_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let [parent, name] = match string_args(request, ["parent", "name"]) {
            Ok(args) => args,
            Err(response) => return response,
        };
        command_response(self.create_asset_folder(&parent, &name), None)
    }

    pub(super) fn delete_asset_folder_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        command_response(self.delete_asset_folder(&path), None)
    }
}
