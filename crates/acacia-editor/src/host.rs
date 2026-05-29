use std::{collections::BTreeMap, ptr, slice, str};

use acacia_api_desc::DescriptorManifest;
use serde::{Deserialize, Serialize};

use crate::{
    recent::{LauncherProjectResult, LauncherService, LauncherServiceError, RecentProjectEntry},
    service::{
        EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus, EditorJobId,
        EditorJobKind, EditorJobOperation, EditorJobRequest, EditorJobSnapshot, EditorService,
    },
    state::{AssetEntry, EditorPanelSnapshot, SceneNode},
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum EditorHostValue {
    Null,
    Bool(bool),
    I64(i64),
    U64(u64),
    F64(f64),
    String(String),
    List(Vec<EditorHostValue>),
    Object(BTreeMap<String, EditorHostValue>),
}

impl EditorHostValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(value) => Some(*value),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Self::U64(value) => Some(*value),
            Self::I64(value) => (*value >= 0).then_some(*value as u64),
            _ => None,
        }
    }
}

impl From<&str> for EditorHostValue {
    fn from(value: &str) -> Self {
        Self::String(value.to_string())
    }
}

impl From<String> for EditorHostValue {
    fn from(value: String) -> Self {
        Self::String(value)
    }
}

impl From<bool> for EditorHostValue {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<u64> for EditorHostValue {
    fn from(value: u64) -> Self {
        Self::U64(value)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EditorHostRequest {
    pub api: String,
    pub arguments: BTreeMap<String, EditorHostValue>,
    pub expects_result: bool,
}

impl EditorHostRequest {
    pub fn value(api: impl Into<String>) -> Self {
        Self {
            api: api.into(),
            arguments: BTreeMap::new(),
            expects_result: true,
        }
    }

    pub fn command(api: impl Into<String>) -> Self {
        Self {
            api: api.into(),
            arguments: BTreeMap::new(),
            expects_result: false,
        }
    }

    pub fn with_argument(mut self, name: impl Into<String>, value: EditorHostValue) -> Self {
        self.arguments.insert(name.into(), value);
        self
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum EditorHostErrorKind {
    MissingRoute,
    InvalidArguments,
    Project,
    State,
    Asset,
    Validation,
    ExternalTool,
    Io,
    HostFailure,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct EditorHostError {
    pub kind: EditorHostErrorKind,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EditorHostResponse {
    pub value: Option<EditorHostValue>,
    pub error: Option<EditorHostError>,
    pub message: String,
    pub refresh_hints: Vec<String>,
}

impl EditorHostResponse {
    pub fn success(value: Option<EditorHostValue>) -> Self {
        Self {
            value,
            error: None,
            message: String::new(),
            refresh_hints: Vec::new(),
        }
    }

    pub fn error(kind: EditorHostErrorKind, message: impl Into<String>) -> Self {
        Self {
            value: None,
            error: Some(EditorHostError {
                kind,
                message: message.into(),
            }),
            message: String::new(),
            refresh_hints: Vec::new(),
        }
    }

    pub fn is_success(&self) -> bool {
        self.error.is_none()
    }
}

#[derive(Debug)]
pub struct EditorHost {
    service: EditorService,
    launcher: LauncherService,
    /// Built-in component descriptors injected by the shell. Retained so it can
    /// be re-applied to the freshly built service after a project open/create,
    /// which replaces `service` wholesale.
    component_manifest: Option<DescriptorManifest>,
}

impl Default for EditorHost {
    fn default() -> Self {
        Self::new()
    }
}

impl EditorHost {
    pub fn new() -> Self {
        Self {
            service: EditorService::new(),
            launcher: LauncherService::new(),
            component_manifest: None,
        }
    }

    pub fn with_service(service: EditorService) -> Self {
        Self {
            service,
            launcher: LauncherService::new(),
            component_manifest: None,
        }
    }

    pub fn with_parts(service: EditorService, launcher: LauncherService) -> Self {
        Self {
            service,
            launcher,
            component_manifest: None,
        }
    }

    /// Install the built-in component manifest. Applies it to the current
    /// service immediately and retains it so it survives a project open/create
    /// (both of which replace the service with a freshly opened one).
    pub fn set_component_manifest(&mut self, manifest: DescriptorManifest) {
        self.service.set_component_manifest(manifest.clone());
        self.component_manifest = Some(manifest);
    }

    /// Re-apply the retained component manifest (if any) to the current service.
    /// Called after a project open/create swaps in a brand-new service that
    /// would otherwise have no manifest and fall back to raw inspector rows.
    fn reapply_component_manifest(&mut self) {
        if let Some(manifest) = &self.component_manifest {
            self.service.set_component_manifest(manifest.clone());
        }
    }

    pub fn service(&self) -> &EditorService {
        &self.service
    }

    pub fn service_mut(&mut self) -> &mut EditorService {
        &mut self.service
    }

    pub fn dispatch(&mut self, request: EditorHostRequest) -> EditorHostResponse {
        match request.api.as_str() {
            "Acacia.Editor.EditorApplication.Session" => {
                EditorHostResponse::success(Some(session_value(&self.service.snapshot())))
            }
            "Acacia.Editor.EditorApplication.PlayModeState" => {
                EditorHostResponse::success(Some("Edit".into()))
            }
            "Acacia.Editor.EditorApplication.SaveCurrentScene"
            | "Acacia.Editor.EditorApplication.SaveAll"
            | "Acacia.Editor.Scene.SceneDocument.Save" => {
                command_response(self.service.save_scene(), None)
            }
            "Acacia.Editor.EditorApplication.RepaintAll" => command_response(
                EditorCommandResult::no_op("Repaint requested.", "editor", Vec::new()),
                None,
            ),
            "Acacia.Editor.Launcher.Launcher.RecentProjects" => {
                EditorHostResponse::success(Some(EditorHostValue::List(
                    self.launcher
                        .recent_projects()
                        .into_iter()
                        .map(recent_project_value)
                        .collect(),
                )))
            }
            "Acacia.Editor.Launcher.Launcher.OpenProject" => self.open_project_route(&request),
            "Acacia.Editor.Launcher.Launcher.CreateProject" => self.create_project_route(&request),
            "Acacia.Editor.Assets.EditorAssets.Import" => self.import_asset_route(&request),
            "Acacia.Editor.Assets.AssetImporterRegistry.GetImporters" => {
                EditorHostResponse::success(Some(EditorHostValue::List(
                    acacia_import::ImporterRegistry::with_defaults()
                        .descriptors()
                        .into_iter()
                        .map(importer_descriptor_value)
                        .collect(),
                )))
            }
            "Acacia.Editor.Assets.ManagedAssetImporter.Commit" => {
                self.commit_managed_import_route(&request)
            }
            "Acacia.Editor.Assets.EditorAssets.Refresh" => {
                command_response(self.service.refresh_assets(), None)
            }
            "Acacia.Editor.Assets.EditorAssets.GetAssetAtPath" => {
                self.asset_at_path_route(&request)
            }
            "Acacia.Editor.Assets.EditorAssets.GetPath" => self.asset_path_route(&request),
            "Acacia.Editor.Assets.EditorAssets.Reimport" => self.reimport_asset_route(&request),
            "Acacia.Editor.Assets.EditorAssets.Rename" => self.rename_asset_route(&request),
            "Acacia.Editor.Assets.EditorAssets.Move" => self.move_asset_route(&request),
            "Acacia.Editor.Assets.EditorAssets.Delete" => self.delete_asset_route(&request),
            "Acacia.Editor.Undo.EditorUndo.CanUndo" => {
                EditorHostResponse::success(Some(self.service.snapshot().can_undo.into()))
            }
            "Acacia.Editor.Undo.EditorUndo.CanRedo" => {
                EditorHostResponse::success(Some(self.service.snapshot().can_redo.into()))
            }
            "Acacia.Editor.Undo.EditorUndo.NextUndoLabel" => {
                nullable_string_response(self.service.snapshot().undo_label)
            }
            "Acacia.Editor.Undo.EditorUndo.NextRedoLabel" => {
                nullable_string_response(self.service.snapshot().redo_label)
            }
            "Acacia.Editor.Undo.EditorUndo.Undo" => command_response(self.service.undo(), None),
            "Acacia.Editor.Undo.EditorUndo.Redo" => command_response(self.service.redo(), None),
            "Acacia.Editor.Scene.SceneHierarchy.GetRootNodes" => {
                let roots = self
                    .service
                    .snapshot()
                    .scene_nodes
                    .into_iter()
                    .filter(|node| node.parent_id.is_none())
                    .map(scene_node_value)
                    .collect::<Vec<_>>();
                EditorHostResponse::success(Some(EditorHostValue::List(roots)))
            }
            "Acacia.Editor.Scene.SceneHierarchy.Rename" => self.rename_scene_node_route(&request),
            "Acacia.Editor.Scene.SceneHierarchy.CreateEntity" => {
                command_response(self.service.create_scene_node(), None)
            }
            "Acacia.Editor.Scene.SceneHierarchy.Duplicate" => {
                self.scene_node_command_route(&request, SceneNodeCommand::Duplicate)
            }
            "Acacia.Editor.Scene.SceneHierarchy.Delete" => {
                self.scene_node_command_route(&request, SceneNodeCommand::Delete)
            }
            "Acacia.Editor.Scene.SceneHierarchy.Reparent" => self.reparent_node_route(&request),
            "Acacia.Editor.Scene.SceneInspector.SetComponentField" => {
                self.set_component_field_route(&request)
            }
            "Acacia.Editor.Scene.SceneInspector.SetScriptField" => {
                self.set_script_field_route(&request)
            }
            "Acacia.Editor.Service.Jobs.EnqueueImportAsset" => {
                self.enqueue_import_asset_job_route(&request)
            }
            "Acacia.Editor.Service.Jobs.RunNext" => {
                command_response(self.service.run_next_job(), None)
            }
            "Acacia.Editor.Service.Jobs.Run" => self.run_job_route(&request),
            "Acacia.Editor.Service.Jobs.List" => EditorHostResponse::success(Some(
                EditorHostValue::List(self.service.jobs().into_iter().map(job_value).collect()),
            )),
            _ => EditorHostResponse::error(
                EditorHostErrorKind::MissingRoute,
                format!("The editor host has no route for '{}'.", request.api),
            ),
        }
    }

    pub fn dispatch_json(&mut self, request_json: &str) -> String {
        let response = match serde_json::from_str::<EditorHostRequest>(request_json) {
            Ok(request) => self.dispatch(request),
            Err(err) => EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!("Invalid editor host request JSON: {err}"),
            ),
        };
        response_json(response)
    }

    fn open_project_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        let launcher_result = match self.launcher.open_project(&path) {
            Ok(result) => result,
            Err(err) => return launcher_error_response("Open project failed", err),
        };
        match EditorService::open_project(&path) {
            Ok((service, _)) => {
                self.service = service;
                self.reapply_component_manifest();
                EditorHostResponse::success(Some(launcher_project_result_value(launcher_result)))
            }
            Err(err) => project_error_response("Open project failed", err),
        }
    }

    fn create_project_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        let launcher_result = match self.launcher.create_project(&path) {
            Ok(result) => result,
            Err(err) => return launcher_error_response("Create project failed", err),
        };
        match EditorService::open_project(&path) {
            Ok((service, _)) => {
                self.service = service;
                self.reapply_component_manifest();
                EditorHostResponse::success(Some(launcher_project_result_value(launcher_result)))
            }
            Err(err) => project_error_response("Create project failed", err),
        }
    }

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

    fn asset_at_path_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        EditorHostResponse::success(asset_by_path(&self.service.snapshot(), &path).map(asset_value))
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

    fn rename_scene_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let entity = match string_arg(request, "entity") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        self.service.select_node(&entity);
        command_response(self.service.rename_selected_node(&name), None)
    }

    fn scene_node_command_route(
        &mut self,
        request: &EditorHostRequest,
        command: SceneNodeCommand,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "entity") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        self.service.select_node(&entity);
        let result = match command {
            SceneNodeCommand::Duplicate => self.service.duplicate_selected_node(),
            SceneNodeCommand::Delete => self.service.delete_selected_node(),
        };
        command_response(result, None)
    }

    fn reparent_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let child_id = match string_arg(request, "childId") {
            Ok(child_id) => child_id,
            Err(response) => return response,
        };
        let new_parent_id = optional_string_arg(request, "newParentId");
        command_response(
            self.service
                .reparent_node(&child_id, new_parent_id.as_deref()),
            None,
        )
    }

    fn set_component_field_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let entity = match string_arg(request, "entity") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let component = match string_arg(request, "component") {
            Ok(component) => component,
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
        self.service.select_node(&entity);
        command_response(
            self.service
                .set_selected_node_component_field(&component, &field, &value),
            None,
        )
    }

    fn set_script_field_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let entity = match string_arg(request, "entity") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let script = match string_arg(request, "script") {
            Ok(script) => script,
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
        self.service.select_node(&entity);
        command_response(
            self.service
                .set_selected_node_script_field(&script, &field, &value),
            None,
        )
    }

    fn enqueue_import_asset_job_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        let label =
            optional_string_arg(request, "label").unwrap_or_else(|| format!("Import {path}"));
        let id = self.service.enqueue_job_request(
            EditorJobRequest::new(EditorJobKind::ImportAssets, label)
                .with_operation(EditorJobOperation::ImportAsset(path)),
        );
        EditorHostResponse::success(Some(id.as_u64().into()))
    }

    fn run_job_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let id = match u64_arg(request, "id") {
            Ok(id) => id,
            Err(response) => return response,
        };
        command_response(self.service.run_job(EditorJobId::from_u64(id)), None)
    }
}

#[repr(C)]
pub struct AcaciaEditorHostBuffer {
    pub ptr: *mut u8,
    pub len: usize,
}

impl AcaciaEditorHostBuffer {
    fn empty() -> Self {
        Self {
            ptr: ptr::null_mut(),
            len: 0,
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_editor_host_create() -> *mut EditorHost {
    Box::into_raw(Box::new(EditorHost::new()))
}

#[no_mangle]
pub unsafe extern "C" fn acacia_editor_host_destroy(host: *mut EditorHost) {
    if host.is_null() {
        return;
    }

    drop(Box::from_raw(host));
}

#[no_mangle]
pub unsafe extern "C" fn acacia_editor_host_dispatch_json(
    host: *mut EditorHost,
    request_ptr: *const u8,
    request_len: usize,
) -> AcaciaEditorHostBuffer {
    if host.is_null() {
        return string_buffer(response_json(EditorHostResponse::error(
            EditorHostErrorKind::HostFailure,
            "The editor host pointer was null.",
        )));
    }

    if request_ptr.is_null() && request_len != 0 {
        return string_buffer(response_json(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            "The editor host request pointer was null.",
        )));
    }

    let request_bytes = slice::from_raw_parts(request_ptr, request_len);
    let request_json = match str::from_utf8(request_bytes) {
        Ok(value) => value,
        Err(err) => {
            return string_buffer(response_json(EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!("Invalid editor host request UTF-8: {err}"),
            )));
        }
    };

    string_buffer((*host).dispatch_json(request_json))
}

#[no_mangle]
pub unsafe extern "C" fn acacia_editor_host_free_buffer(buffer: AcaciaEditorHostBuffer) {
    if buffer.ptr.is_null() {
        return;
    }

    drop(Vec::from_raw_parts(buffer.ptr, buffer.len, buffer.len));
}

enum SceneNodeCommand {
    Duplicate,
    Delete,
}

fn string_arg(request: &EditorHostRequest, name: &str) -> Result<String, EditorHostResponse> {
    request
        .arguments
        .get(name)
        .and_then(EditorHostValue::as_str)
        .map(str::to_string)
        .ok_or_else(|| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!("Route '{}' requires string argument '{name}'.", request.api),
            )
        })
}

fn optional_string_arg(request: &EditorHostRequest, name: &str) -> Option<String> {
    request
        .arguments
        .get(name)
        .and_then(EditorHostValue::as_str)
        .map(str::to_string)
}

fn u64_arg(request: &EditorHostRequest, name: &str) -> Result<u64, EditorHostResponse> {
    request
        .arguments
        .get(name)
        .and_then(EditorHostValue::as_u64)
        .ok_or_else(|| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires integer argument '{name}'.",
                    request.api
                ),
            )
        })
}

fn object_string_field(fields: &BTreeMap<String, EditorHostValue>, name: &str) -> Option<String> {
    fields
        .get(name)
        .and_then(EditorHostValue::as_str)
        .map(str::to_string)
}

fn command_response(
    result: EditorCommandResult,
    value: Option<EditorHostValue>,
) -> EditorHostResponse {
    if result.status == EditorCommandStatus::Failed {
        return EditorHostResponse {
            value: None,
            error: Some(EditorHostError {
                kind: result
                    .error_kind
                    .as_ref()
                    .map(command_error_kind)
                    .unwrap_or(EditorHostErrorKind::HostFailure),
                message: result.message,
            }),
            message: String::new(),
            refresh_hints: result
                .refresh_hints
                .into_iter()
                .map(|hint| format!("{hint:?}"))
                .collect(),
        };
    }

    EditorHostResponse {
        value,
        error: None,
        message: result.message,
        refresh_hints: result
            .refresh_hints
            .into_iter()
            .map(|hint| format!("{hint:?}"))
            .collect(),
    }
}

fn command_error_kind(kind: &EditorCommandErrorKind) -> EditorHostErrorKind {
    match kind {
        EditorCommandErrorKind::Project => EditorHostErrorKind::Project,
        EditorCommandErrorKind::State => EditorHostErrorKind::State,
        EditorCommandErrorKind::Asset => EditorHostErrorKind::Asset,
        EditorCommandErrorKind::Validation => EditorHostErrorKind::Validation,
        EditorCommandErrorKind::ExternalTool => EditorHostErrorKind::ExternalTool,
        EditorCommandErrorKind::Io => EditorHostErrorKind::Io,
        EditorCommandErrorKind::Unknown => EditorHostErrorKind::HostFailure,
    }
}

fn project_error_response(
    prefix: &str,
    err: crate::project::EditorProjectError,
) -> EditorHostResponse {
    EditorHostResponse::error(EditorHostErrorKind::Project, format!("{prefix}: {err}"))
}

fn launcher_error_response(prefix: &str, err: LauncherServiceError) -> EditorHostResponse {
    let kind = match err {
        LauncherServiceError::EmptyPath | LauncherServiceError::InvalidPath(_) => {
            EditorHostErrorKind::Validation
        }
        LauncherServiceError::Project(_) | LauncherServiceError::Manifest(_) => {
            EditorHostErrorKind::Project
        }
        LauncherServiceError::Io(_) => EditorHostErrorKind::Io,
    };
    EditorHostResponse::error(kind, format!("{prefix}: {err}"))
}

fn nullable_string_response(value: String) -> EditorHostResponse {
    if value.is_empty() {
        EditorHostResponse::success(Some(EditorHostValue::Null))
    } else {
        EditorHostResponse::success(Some(value.into()))
    }
}

fn session_value(snapshot: &EditorPanelSnapshot) -> EditorHostValue {
    object([
        ("projectPath", snapshot.project_path.clone().into()),
        ("projectName", snapshot.project_name.clone().into()),
        ("engineVersion", env!("CARGO_PKG_VERSION").into()),
        ("isDirty", snapshot.is_project_dirty.into()),
        ("playModeState", "Edit".into()),
    ])
}

fn scene_node_value(node: SceneNode) -> EditorHostValue {
    object([
        ("entity", node.id.into()),
        ("name", node.name.into()),
        (
            "parent",
            node.parent_id
                .map(EditorHostValue::String)
                .unwrap_or(EditorHostValue::Null),
        ),
        ("siblingIndex", EditorHostValue::I64(node.order.into())),
        ("isActive", true.into()),
    ])
}

fn asset_value(asset: AssetEntry) -> EditorHostValue {
    object([
        ("id", asset.id.into()),
        ("name", asset.name.into()),
        ("path", asset.path.into()),
        ("typeName", asset.kind.into()),
        ("lifecycleState", asset.lifecycle_state.label().into()),
    ])
}

fn importer_descriptor_value(descriptor: acacia_import::ImporterDescriptor) -> EditorHostValue {
    let display_name = if descriptor.is_fallback {
        format!("{} (fallback)", descriptor.id)
    } else {
        descriptor.id.clone()
    };
    object([
        ("id", descriptor.id.into()),
        ("displayName", display_name.into()),
        (
            "extensions",
            EditorHostValue::List(
                descriptor
                    .extensions
                    .into_iter()
                    .map(EditorHostValue::String)
                    .collect(),
            ),
        ),
        ("version", 1_u64.into()),
    ])
}

fn recent_project_value(project: RecentProjectEntry) -> EditorHostValue {
    object([("name", project.name.into()), ("path", project.path.into())])
}

fn launcher_project_result_value(result: LauncherProjectResult) -> EditorHostValue {
    object([
        ("action", format!("{:?}", result.action).into()),
        (
            "project",
            result
                .project
                .map(recent_project_value)
                .unwrap_or(EditorHostValue::Null),
        ),
        (
            "recentProjects",
            EditorHostValue::List(
                result
                    .recent_projects
                    .into_iter()
                    .map(recent_project_value)
                    .collect(),
            ),
        ),
        ("message", result.message.into()),
    ])
}

fn job_value(job: EditorJobSnapshot) -> EditorHostValue {
    object([
        ("id", job.id.as_u64().into()),
        ("kind", format!("{:?}", job.kind).into()),
        ("label", job.label.into()),
        ("status", format!("{:?}", job.status).into()),
        ("progressPercent", u64::from(job.progress_percent).into()),
        ("message", job.message.into()),
    ])
}

fn asset_by_path(snapshot: &EditorPanelSnapshot, path: &str) -> Option<AssetEntry> {
    snapshot
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .cloned()
}

fn object(entries: impl IntoIterator<Item = (&'static str, EditorHostValue)>) -> EditorHostValue {
    EditorHostValue::Object(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

fn response_json(response: EditorHostResponse) -> String {
    serde_json::to_string(&response).unwrap_or_else(|err| {
        format!(
            r#"{{"value":null,"error":{{"kind":"HostFailure","message":"Failed to encode editor host response: {err}"}},"message":"","refresh_hints":[]}}"#
        )
    })
}

fn string_buffer(value: String) -> AcaciaEditorHostBuffer {
    if value.is_empty() {
        return AcaciaEditorHostBuffer::empty();
    }

    let mut bytes = value.into_bytes();
    let buffer = AcaciaEditorHostBuffer {
        ptr: bytes.as_mut_ptr(),
        len: bytes.len(),
    };
    std::mem::forget(bytes);
    buffer
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::EditorState;
    use acacia_api_desc::{
        ComponentCategory, ComponentClassification, ComponentDescriptor, DescriptorKey,
        DescriptorManifest, FieldDescriptor, FieldType,
    };

    fn audio_listener_host() -> (EditorHost, String) {
        let mut descriptor = ComponentDescriptor::new(
            DescriptorKey::new("acacia.audio.AudioListener").unwrap(),
            "AudioListener",
            "Audio Listener",
            ComponentCategory::Audio,
            ComponentClassification::authoring(),
        );
        descriptor
            .fields
            .push(FieldDescriptor::new("volume", "Volume", FieldType::F32));
        let mut manifest = DescriptorManifest::new();
        manifest.components.push(descriptor);

        let node_id = uuid::Uuid::new_v4().to_string();
        let mut node = SceneNode::new(node_id.clone(), "Audio Core", "Node");
        let mut listener = toml::Table::new();
        listener.insert("volume".to_string(), toml::Value::Float(1.0));
        node.components
            .insert("AudioListener".to_string(), toml::Value::Table(listener));

        let mut state = EditorState::default();
        state.set_component_manifest(manifest);
        state.set_scene_nodes(vec![node]);
        (
            EditorHost::with_service(EditorService::from_state(state)),
            node_id,
        )
    }

    fn string_field<'a>(value: &'a EditorHostValue, name: &str) -> &'a str {
        let EditorHostValue::Object(fields) = value else {
            panic!("expected object value");
        };
        fields
            .get(name)
            .and_then(EditorHostValue::as_str)
            .expect("expected string field")
    }

    #[test]
    fn host_routes_session_from_service_snapshot() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) = EditorService::create_project(&project_dir).unwrap();
        let mut host = EditorHost::with_service(service);

        let response = host.dispatch(EditorHostRequest::value(
            "Acacia.Editor.EditorApplication.Session",
        ));

        assert!(response.is_success());
        let value = response.value.unwrap();
        assert_eq!(string_field(&value, "projectName"), "sample-project");
    }

    #[test]
    fn host_routes_import_asset_job_into_service() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) = EditorService::create_project(&project_dir).unwrap();
        let mut host = EditorHost::with_service(service);
        let asset_path = project_dir.join("assets/custom/route.txt");
        std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
        std::fs::write(&asset_path, "route").unwrap();

        let enqueue = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Service.Jobs.EnqueueImportAsset")
                .with_argument("path", "assets/custom/route.txt".into()),
        );
        let job_id = enqueue.value.unwrap().as_u64().unwrap();
        let run = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Service.Jobs.Run")
                .with_argument("id", job_id.into()),
        );

        assert!(run.is_success());
        assert!(host
            .service()
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/route.txt"
                && asset.lifecycle_state.label() == "Imported"));
    }

    #[test]
    fn host_routes_asset_rename_delete_and_undo() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) = EditorService::create_project(&project_dir).unwrap();
        let asset_path = project_dir.join("assets/custom/player.txt");
        std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
        std::fs::write(&asset_path, "player").unwrap();
        service.register_asset("assets/custom/player.txt");
        let asset_id = service
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/custom/player.txt")
            .unwrap()
            .id
            .clone();
        let mut host = EditorHost::with_service(service);

        let renamed = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Assets.EditorAssets.Rename")
                .with_argument("id", asset_id.clone().into())
                .with_argument("newName", "hero.txt".into()),
        );
        assert!(renamed.is_success());
        assert!(project_dir.join("assets/custom/hero.txt").exists());

        let undone = host.dispatch(EditorHostRequest::command(
            "Acacia.Editor.Undo.EditorUndo.Undo",
        ));
        assert!(undone.is_success());
        assert!(project_dir.join("assets/custom/player.txt").exists());

        let deleted = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Assets.EditorAssets.Delete")
                .with_argument("id", asset_id.into()),
        );
        assert!(deleted.is_success());
        assert!(!project_dir.join("assets/custom/player.txt").exists());
    }

    #[test]
    fn host_routes_scene_rename_by_entity_id() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) = EditorService::create_project(&project_dir).unwrap();
        let root_id = service.snapshot().scene_nodes[0].id.clone();
        let mut host = EditorHost::with_service(service);

        let response = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Scene.SceneHierarchy.Rename")
                .with_argument("entity", root_id.clone().into())
                .with_argument("name", "Player".into()),
        );

        assert!(response.is_success());
        assert!(host
            .service()
            .snapshot()
            .scene_nodes
            .iter()
            .any(|node| node.id == root_id && node.name == "Player"));
    }

    #[test]
    fn host_routes_scene_reparent_by_child_id() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) = EditorService::create_project(&project_dir).unwrap();
        let root_id = service.snapshot().scene_nodes[0].id.clone();
        service.create_scene_node();
        let first_child = service.snapshot().selected_node_id.clone();
        service.select_node(&root_id);
        service.create_scene_node();
        let second_child = service.snapshot().selected_node_id.clone();
        let mut host = EditorHost::with_service(service);

        let response = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Scene.SceneHierarchy.Reparent")
                .with_argument("childId", second_child.clone().into())
                .with_argument("newParentId", first_child.clone().into()),
        );

        assert!(response.is_success());
        assert!(host.service().snapshot().scene_nodes.iter().any(|node| {
            node.id == second_child && node.parent_id.as_deref() == Some(first_child.as_str())
        }));
    }

    #[test]
    fn host_reparent_requires_child_id_argument() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) = EditorService::create_project(&project_dir).unwrap();
        let mut host = EditorHost::with_service(service);

        let response = host.dispatch(EditorHostRequest::command(
            "Acacia.Editor.Scene.SceneHierarchy.Reparent",
        ));

        assert_eq!(
            response.error.unwrap().kind,
            EditorHostErrorKind::InvalidArguments
        );
    }

    #[test]
    fn host_routes_component_field_edit_by_entity_id() {
        let (mut host, node_id) = audio_listener_host();

        let response = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Scene.SceneInspector.SetComponentField")
                .with_argument("entity", node_id.clone().into())
                .with_argument("component", "AudioListener".into())
                .with_argument("field", "volume".into())
                .with_argument("value", "0.5".into()),
        );

        assert!(response.is_success());
        let volume = host
            .service()
            .snapshot()
            .inspector_fields
            .into_iter()
            .find(|field| field.group == "Audio Listener" && field.name == "Volume")
            .unwrap()
            .value;
        assert_eq!(volume, "0.5");
    }

    #[test]
    fn host_component_field_edit_requires_value_argument() {
        let (mut host, node_id) = audio_listener_host();

        let response = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Scene.SceneInspector.SetComponentField")
                .with_argument("entity", node_id.into())
                .with_argument("component", "AudioListener".into())
                .with_argument("field", "volume".into()),
        );

        assert_eq!(
            response.error.unwrap().kind,
            EditorHostErrorKind::InvalidArguments
        );
    }

    #[test]
    fn host_routes_launcher_open_project_and_recents() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let recents = temp.path().join("recents.toml");
        let launcher = LauncherService::with_recents_path(&recents);
        launcher.create_project(&project_dir).unwrap();
        let mut host = EditorHost::with_parts(EditorService::new(), launcher);

        let opened = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Launcher.Launcher.OpenProject")
                .with_argument("path", project_dir.display().to_string().into()),
        );
        let recents_response = host.dispatch(EditorHostRequest::value(
            "Acacia.Editor.Launcher.Launcher.RecentProjects",
        ));

        assert!(opened.is_success());
        assert_eq!(host.service().snapshot().project_name, "sample-project");
        let Some(EditorHostValue::List(recents)) = recents_response.value else {
            panic!("expected recent project list");
        };
        assert_eq!(recents.len(), 1);
    }

    fn audio_listener_manifest() -> DescriptorManifest {
        let mut descriptor = ComponentDescriptor::new(
            DescriptorKey::new("acacia.audio.AudioListener").unwrap(),
            "AudioListener",
            "Audio Listener",
            ComponentCategory::Audio,
            ComponentClassification::authoring(),
        );
        descriptor
            .fields
            .push(FieldDescriptor::new("volume", "Volume", FieldType::F32));
        let mut manifest = DescriptorManifest::new();
        manifest.components.push(descriptor);
        manifest
    }

    /// The shell installs the built-in manifest once, but `OpenProject` replaces
    /// the service wholesale. This proves the host re-applies the retained
    /// manifest to the freshly opened service: a node carrying `AudioListener`
    /// must render as the typed "Audio Listener / Volume" group rather than
    /// degrading to raw rows.
    #[test]
    fn host_reapplies_component_manifest_after_open_project() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");

        // Author a project on disk whose startup scene's root node carries an
        // AudioListener component, then persist it.
        let mut authoring = EditorState::default();
        crate::project::create_project_into_state(&mut authoring, &project_dir).unwrap();
        let mut nodes = authoring.snapshot().scene_nodes;
        let mut listener = toml::Table::new();
        listener.insert("volume".to_string(), toml::Value::Float(0.25));
        nodes[0]
            .components
            .insert("AudioListener".to_string(), toml::Value::Table(listener));
        authoring.set_scene_nodes(nodes);
        crate::project::save_project_scene_from_state(&authoring).unwrap();

        // Fresh host with the manifest installed, then open the authored project.
        let recents = temp.path().join("recents.toml");
        let mut host = EditorHost::with_parts(
            EditorService::new(),
            LauncherService::with_recents_path(&recents),
        );
        host.set_component_manifest(audio_listener_manifest());

        let opened = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Launcher.Launcher.OpenProject")
                .with_argument("path", project_dir.display().to_string().into()),
        );
        assert!(opened.is_success());

        // Select the loaded root node and confirm the typed component group.
        let root_id = host.service().snapshot().scene_nodes[0].id.clone();
        host.service_mut().select_node(&root_id);
        let typed = host
            .service()
            .snapshot()
            .inspector_fields
            .into_iter()
            .find(|field| field.group == "Audio Listener" && field.name == "Volume");
        assert!(
            typed.is_some(),
            "manifest must be re-applied after open so AudioListener renders typed"
        );
    }

    #[test]
    fn host_reports_missing_routes_and_bad_arguments() {
        let mut host = EditorHost::new();

        let missing = host.dispatch(EditorHostRequest::command("missing.route"));
        assert_eq!(
            missing.error.unwrap().kind,
            EditorHostErrorKind::MissingRoute
        );

        let invalid = host.dispatch(EditorHostRequest::command(
            "Acacia.Editor.Assets.EditorAssets.Import",
        ));
        assert_eq!(
            invalid.error.unwrap().kind,
            EditorHostErrorKind::InvalidArguments
        );
    }

    #[test]
    fn host_lists_builtin_importer_descriptors() {
        let mut host = EditorHost::new();

        let response = host.dispatch(EditorHostRequest::value(
            "Acacia.Editor.Assets.AssetImporterRegistry.GetImporters",
        ));

        let Some(EditorHostValue::List(importers)) = response.value else {
            panic!("expected importer list");
        };
        assert!(importers
            .iter()
            .any(|value| string_field(value, "id") == "copy"));
        assert!(importers
            .iter()
            .any(|value| string_field(value, "id") == "image"));
    }

    #[test]
    fn host_commits_managed_import_outputs_to_project_assets() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) = EditorService::create_project(&project_dir).unwrap();
        let asset_path = project_dir.join("assets/custom/sample.managed");
        std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
        std::fs::write(&asset_path, "managed").unwrap();
        let mut host = EditorHost::with_service(service);
        let asset_id = "11111111-1111-4111-8111-111111111111";

        let response = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Assets.ManagedAssetImporter.Commit")
                .with_argument(
                    "outputs",
                    EditorHostValue::List(vec![object([
                        ("asset", asset_id.into()),
                        ("path", "assets/custom/sample.managed".into()),
                        ("typeName", "ManagedSample".into()),
                    ])]),
                ),
        );

        assert!(response.is_success());
        assert_eq!(response.value, Some(asset_id.into()));
        assert!(host.service().snapshot().assets.iter().any(|asset| {
            asset.id == asset_id
                && asset.path == "assets/custom/sample.managed"
                && asset.kind == "ManagedSample"
        }));
    }

    #[test]
    fn host_rejects_managed_import_batch_without_partial_commit() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) = EditorService::create_project(&project_dir).unwrap();
        let first_path = project_dir.join("assets/custom/first.managed");
        let second_path = project_dir.join("assets/custom/second.managed");
        std::fs::create_dir_all(first_path.parent().unwrap()).unwrap();
        std::fs::write(&first_path, "first").unwrap();
        std::fs::write(&second_path, "second").unwrap();
        let mut host = EditorHost::with_service(service);

        let response = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Assets.ManagedAssetImporter.Commit")
                .with_argument(
                    "outputs",
                    EditorHostValue::List(vec![
                        object([
                            ("asset", "11111111-1111-4111-8111-111111111111".into()),
                            ("path", "assets/custom/first.managed".into()),
                            ("typeName", "ManagedSample".into()),
                        ]),
                        object([
                            ("asset", "not-an-asset-id".into()),
                            ("path", "assets/custom/second.managed".into()),
                            ("typeName", "ManagedSample".into()),
                        ]),
                    ]),
                ),
        );

        assert!(!response.is_success());
        assert!(host.service().snapshot().assets.iter().all(|asset| {
            asset.path != "assets/custom/first.managed"
                && asset.path != "assets/custom/second.managed"
        }));
    }

    #[test]
    fn host_dispatches_serialized_json_requests() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) = EditorService::create_project(&project_dir).unwrap();
        let mut host = EditorHost::with_service(service);
        let request = serde_json::to_string(&EditorHostRequest::value(
            "Acacia.Editor.EditorApplication.Session",
        ))
        .unwrap();

        let response_json = host.dispatch_json(&request);
        let response: EditorHostResponse = serde_json::from_str(&response_json).unwrap();

        assert!(response.is_success());
        let value = response.value.unwrap();
        assert_eq!(string_field(&value, "projectName"), "sample-project");
    }

    #[test]
    fn host_serialized_dispatch_reports_bad_payloads() {
        let mut host = EditorHost::new();

        let response_json = host.dispatch_json("{");
        let response: EditorHostResponse = serde_json::from_str(&response_json).unwrap();

        let error = response.error.unwrap();
        assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
        assert!(error.message.contains("Invalid editor host request JSON"));
    }

    #[test]
    fn host_c_abi_dispatches_json_requests() {
        let host = acacia_editor_host_create();
        let request = serde_json::to_string(&EditorHostRequest::value(
            "Acacia.Editor.EditorApplication.PlayModeState",
        ))
        .unwrap();

        let response_json = unsafe {
            let buffer = acacia_editor_host_dispatch_json(host, request.as_ptr(), request.len());
            let bytes = std::slice::from_raw_parts(buffer.ptr, buffer.len);
            let response = std::str::from_utf8(bytes).unwrap().to_string();
            acacia_editor_host_free_buffer(buffer);
            acacia_editor_host_destroy(host);
            response
        };
        let response: EditorHostResponse = serde_json::from_str(&response_json).unwrap();

        assert_eq!(response.value, Some("Edit".into()));
    }
}
