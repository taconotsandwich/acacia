use crate::session::EditorSession;
use crate::{
    asset_tree::normalize_folder_arg,
    host::{
        asset_by_path, asset_folder_path, asset_refresh_options_arg, asset_refresh_outcome_value,
        command_response, list_string_arg, string_arg,
    },
    session::{EditorCommandResult, EditorCommandStatus},
};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
    routes::{job_finished_value, job_start_value},
};

/// A bare session imports before it answers, so the job is already over.
fn finished_import(result: EditorCommandResult, asset_id: Option<String>) -> EditorHostResponse {
    let value = match asset_id.filter(|_| result.status != EditorCommandStatus::Failed) {
        Some(asset_id) => job_finished_value(
            result.message.clone(),
            EditorHostValue::from_json(serde_json::json!({ "assetId": asset_id })),
        ),
        None => job_start_value(None, result.message.clone()),
    };
    command_response(result, Some(value))
}

impl EditorSession {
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
        let result = self.import_asset_with_options(&path, force);
        let asset_id = asset_by_path(&self.snapshot(), &path).map(|asset| asset.id);
        finished_import(result, asset_id)
    }

    pub(super) fn refresh_assets_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let options = match asset_refresh_options_arg(request) {
            Ok(options) => options,
            Err(response) => return response,
        };
        let (result, outcome) = self.refresh_assets_with_options(options);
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
        command_response(self.set_asset_labels(&id, labels), None)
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
        command_response(self.set_asset_field(&id, &field, &value), None)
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
            self.set_node_asset_node_field(&asset, &node, &field, &value),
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
        command_response(self.set_css_stylesheet_field(&asset, &field, &value), None)
    }

    pub(super) fn reimport_asset_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let id = match string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        let result = self.reimport_asset(&id);
        finished_import(result, Some(id))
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
        command_response(self.rename_asset(&id, &new_name), None)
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
        command_response(self.move_asset(&id, &target_folder), None)
    }

    pub(super) fn delete_asset_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let id = match string_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        command_response(self.delete_asset(&id), None)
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
        command_response(self.create_asset_folder(&parent, &name), None)
    }

    pub(super) fn delete_asset_folder_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => normalize_folder_arg(&path),
            Err(response) => return response,
        };
        let snapshot = self.snapshot();
        let folder_path = match asset_folder_path(&snapshot, &path) {
            Ok(path) => path,
            Err(response) => return response,
        };
        match std::fs::remove_dir(&folder_path) {
            Ok(()) => command_response(
                EditorCommandResult::succeeded(
                    format!("Deleted asset folder {path}."),
                    "assets",
                    vec![crate::session::EditorRefreshHint::Assets],
                ),
                None,
            ),
            Err(err) => EditorHostResponse::error(
                EditorHostErrorKind::Io,
                format!("Delete asset folder failed: {err}"),
            ),
        }
    }
}
