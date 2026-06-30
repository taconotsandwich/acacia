use std::{collections::BTreeMap, path::PathBuf, ptr, slice, str};

#[path = "host/routes/mod.rs"]
mod routes;

use acacia_api_desc::DescriptorManifest;
use acacia_asset::ImportManifest;
use serde::{Deserialize, Serialize};

#[cfg(test)]
use crate::state::NodeDimension;

#[cfg(test)]
use crate::play::{PlayLog, PlayLogLevel, PlayStepResult};
use crate::{
    play::{PlayModeBackend, ScriptReloadResult},
    recent::{
        LauncherProjectResult, LauncherService, LauncherServiceError, RecentProjectEntry,
        RecentProjectStatus,
    },
    service::{
        EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus, EditorJobSnapshot,
        EditorService, ScriptChangePolicy, ScriptReloadState,
    },
    state::{
        console_entries_with_diagnostics, AssetEntry, ConsoleEntry, EditorDiagnostic,
        EditorDiagnosticScope, EditorPanelSnapshot, InspectorField, Node,
    },
};

pub const EDITOR_PROTOCOL_VERSION: &str = "2026-06-18";
pub const EDITOR_ROUTE_SCHEMA_VERSION: u64 = 1;

type ComponentManifestResolver = fn(&std::path::Path) -> Result<DescriptorManifest, String>;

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

    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::I64(value) => Some(*value),
            Self::U64(value) => i64::try_from(*value).ok(),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::F64(value) => Some(*value),
            Self::I64(value) => Some(*value as f64),
            Self::U64(value) => Some(*value as f64),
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
    play_mode_state: String,
    console_error_pause_enabled: bool,
    console_collapse_enabled: bool,
    console_clear_on_play: bool,
    inspector_editor_registry: BTreeMap<String, EditorHostValue>,
    /// Built-in component descriptors injected by the shell. Retained so it can
    /// be re-applied to the freshly built service after a project open/create,
    /// which replaces `service` wholesale.
    component_manifest: Option<DescriptorManifest>,
    component_manifest_resolver: Option<ComponentManifestResolver>,
    /// Optional live-engine backend that powers real play mode. When absent the
    /// play-mode routes keep their lightweight authoring-only behavior (state
    /// string transitions); when present they drive a headless runtime.
    play_backend: Option<Box<dyn PlayModeBackend>>,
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
            play_mode_state: "Edit".to_string(),
            console_error_pause_enabled: false,
            console_collapse_enabled: false,
            console_clear_on_play: false,
            inspector_editor_registry: BTreeMap::new(),
            component_manifest: None,
            component_manifest_resolver: None,
            play_backend: None,
        }
    }

    pub fn with_service(service: EditorService) -> Self {
        Self {
            service,
            launcher: LauncherService::new(),
            play_mode_state: "Edit".to_string(),
            console_error_pause_enabled: false,
            console_collapse_enabled: false,
            console_clear_on_play: false,
            inspector_editor_registry: BTreeMap::new(),
            component_manifest: None,
            component_manifest_resolver: None,
            play_backend: None,
        }
    }

    pub fn with_parts(service: EditorService, launcher: LauncherService) -> Self {
        Self {
            service,
            launcher,
            play_mode_state: "Edit".to_string(),
            console_error_pause_enabled: false,
            console_collapse_enabled: false,
            console_clear_on_play: false,
            inspector_editor_registry: BTreeMap::new(),
            component_manifest: None,
            component_manifest_resolver: None,
            play_backend: None,
        }
    }

    /// Install a live-engine play backend (see [`PlayModeBackend`]). With a
    /// backend installed, the play-mode routes drive a real headless runtime.
    pub fn set_play_backend(&mut self, backend: Box<dyn PlayModeBackend>) {
        self.play_backend = Some(backend);
    }

    /// Install the built-in component manifest. Applies it to the current
    /// service immediately and retains it so it survives a project open/create
    /// (both of which replace the service with a freshly opened one).
    pub fn set_component_manifest(&mut self, manifest: DescriptorManifest) {
        self.service.set_component_manifest(manifest.clone());
        self.component_manifest = Some(manifest);
    }

    pub fn set_component_manifest_resolver(&mut self, resolver: ComponentManifestResolver) {
        self.component_manifest_resolver = Some(resolver);
    }

    fn refresh_component_manifest_for_project(
        &mut self,
        path: &std::path::Path,
    ) -> Result<(), String> {
        if let Some(resolver) = self.component_manifest_resolver {
            let manifest = resolver(path)?;
            self.set_component_manifest(manifest);
        } else {
            self.reapply_component_manifest();
        }
        Ok(())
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

    pub fn supported_routes() -> &'static [&'static str] {
        routes::descriptors::SUPPORTED_ROUTES
    }

    pub fn protocol_version() -> &'static str {
        EDITOR_PROTOCOL_VERSION
    }

    pub fn route_schema_version() -> u64 {
        EDITOR_ROUTE_SCHEMA_VERSION
    }

    pub fn dispatch(&mut self, request: EditorHostRequest) -> EditorHostResponse {
        if let Some(response) = routes::headless::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::application::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::authoring::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::build::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::packages::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::world_document::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::launcher::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::assets::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::undo::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::world::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::inspection::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::diagnostics::dispatch(self, &request) {
            return response;
        }
        if let Some(response) = routes::jobs::dispatch(self, &request) {
            return response;
        }

        EditorHostResponse::error(
            EditorHostErrorKind::MissingRoute,
            format!("The editor host has no route for '{}'.", request.api),
        )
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

fn no_world_document_response() -> EditorHostResponse {
    EditorHostResponse::error(EditorHostErrorKind::State, "No world document is loaded.")
}

fn optional_string_arg(request: &EditorHostRequest, name: &str) -> Option<String> {
    request
        .arguments
        .get(name)
        .and_then(EditorHostValue::as_str)
        .map(str::to_string)
}

fn asset_refresh_options_arg(
    request: &EditorHostRequest,
) -> Result<crate::project::ProjectAssetRefreshOptions, EditorHostResponse> {
    let Some(options) = request.arguments.get("options").and_then(object_field) else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires object argument 'options'.",
                request.api
            ),
        ));
    };
    let Some(mode) = object_string_field(options, "mode") else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires options.mode.", request.api),
        ));
    };
    let mode = match mode.as_str() {
        "ScanOnly" => crate::project::ProjectAssetRefreshMode::ScanOnly,
        "ImportStale" => crate::project::ProjectAssetRefreshMode::ImportStale,
        _ => {
            return Err(EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' received unknown asset refresh mode '{mode}'.",
                    request.api
                ),
            ))
        }
    };
    Ok(crate::project::ProjectAssetRefreshOptions { mode })
}

/// Parse an optional RGBA color argument (a list of exactly 4 numbers).
/// Coerce a host value to an `f64` (`F64`/`I64`/`U64`), or `None`.
fn host_number(value: &EditorHostValue) -> Option<f64> {
    match value {
        EditorHostValue::F64(value) => Some(*value),
        EditorHostValue::I64(value) => Some(*value as f64),
        EditorHostValue::U64(value) => Some(*value as f64),
        _ => None,
    }
}

/// Read a numeric argument (`F64`/`I64`/`U64`) as an `f64`, or `None` if absent
/// or not a number.
fn request_number(request: &EditorHostRequest, name: &str) -> Option<f64> {
    request.arguments.get(name).and_then(host_number)
}

/// Coerce a host value to a 3-component vector (a list of exactly 3 numbers).
#[cfg(feature = "editor-package-acacia-render3d")]
fn host_vec3(value: &EditorHostValue) -> Option<[f32; 3]> {
    match value {
        EditorHostValue::List(items) if items.len() == 3 => {
            let mut out = [0.0f32; 3];
            for (index, item) in items.iter().enumerate() {
                out[index] = host_number(item)? as f32;
            }
            Some(out)
        }
        _ => None,
    }
}

/// Coerce a host value to a 4-component vector (a list of exactly 4 numbers).
#[cfg(feature = "editor-package-acacia-render")]
fn host_vec4(value: &EditorHostValue) -> Option<[f32; 4]> {
    match value {
        EditorHostValue::List(items) if items.len() == 4 => {
            let mut out = [0.0f32; 4];
            for (index, item) in items.iter().enumerate() {
                out[index] = host_number(item)? as f32;
            }
            Some(out)
        }
        _ => None,
    }
}

/// Encode a 3-component vector as a host list value.
#[cfg(feature = "editor-package-acacia-render3d")]
fn vec3_value(value: [f32; 3]) -> EditorHostValue {
    EditorHostValue::List(vec![
        EditorHostValue::F64(value[0] as f64),
        EditorHostValue::F64(value[1] as f64),
        EditorHostValue::F64(value[2] as f64),
    ])
}

/// Parse the optional `directionalLights` argument for a lighting bake.
#[cfg(feature = "editor-package-acacia-render3d")]
fn parse_bake_directional_lights(
    request: &EditorHostRequest,
) -> Result<Vec<acacia_light::BakeDirectionalLight>, EditorHostResponse> {
    let mut lights = Vec::new();
    if let Some(EditorHostValue::List(items)) = request.arguments.get("directionalLights") {
        for item in items {
            let EditorHostValue::Object(fields) = item else {
                return Err(EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    "'directionalLights' entries must be objects { color, intensity }.",
                ));
            };
            let color = fields.get("color").and_then(host_vec3).unwrap_or([1.0; 3]);
            let intensity = fields.get("intensity").and_then(host_number).unwrap_or(1.0) as f32;
            lights.push(acacia_light::BakeDirectionalLight { color, intensity });
        }
    }
    Ok(lights)
}

/// Parse the optional `pointLights` argument for a lighting bake.
#[cfg(feature = "editor-package-acacia-render3d")]
fn parse_bake_point_lights(
    request: &EditorHostRequest,
) -> Result<Vec<acacia_light::BakePointLight>, EditorHostResponse> {
    let mut lights = Vec::new();
    if let Some(EditorHostValue::List(items)) = request.arguments.get("pointLights") {
        for item in items {
            let EditorHostValue::Object(fields) = item else {
                return Err(EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    "'pointLights' entries must be objects { position, color, intensity, range }.",
                ));
            };
            let position = fields.get("position").and_then(host_vec3).ok_or_else(|| {
                EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    "each point light needs a 'position' [x, y, z].",
                )
            })?;
            let color = fields.get("color").and_then(host_vec3).unwrap_or([1.0; 3]);
            let intensity = fields.get("intensity").and_then(host_number).unwrap_or(1.0) as f32;
            let range = fields.get("range").and_then(host_number).unwrap_or(0.0) as f32;
            lights.push(acacia_light::BakePointLight {
                position,
                color,
                intensity,
                range,
            });
        }
    }
    Ok(lights)
}

#[cfg(feature = "editor-package-acacia-render")]
fn optional_color_arg(
    request: &EditorHostRequest,
    name: &str,
) -> Result<Option<[f32; 4]>, EditorHostResponse> {
    let Some(value) = request.arguments.get(name) else {
        return Ok(None);
    };
    let EditorHostValue::List(items) = value else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Argument '{name}' must be a list of 4 numbers (RGBA)."),
        ));
    };
    if items.len() != 4 {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Argument '{name}' must contain exactly 4 numbers (RGBA)."),
        ));
    }
    let mut color = [0.0f32; 4];
    for (index, item) in items.iter().enumerate() {
        let component = match item {
            EditorHostValue::F64(value) => *value,
            EditorHostValue::I64(value) => *value as f64,
            EditorHostValue::U64(value) => *value as f64,
            _ => {
                return Err(EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    format!("Argument '{name}' contains a non-number component."),
                ))
            }
        };
        color[index] = component as f32;
    }
    Ok(Some(color))
}

fn list_string_arg(
    request: &EditorHostRequest,
    name: &str,
) -> Result<Vec<String>, EditorHostResponse> {
    let Some(EditorHostValue::List(values)) = request.arguments.get(name) else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires string list argument '{name}'.",
                request.api
            ),
        ));
    };
    values
        .iter()
        .map(|value| {
            value.as_str().map(str::to_string).ok_or_else(|| {
                EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    format!(
                        "Route '{}' requires every '{name}' item to be a string.",
                        request.api
                    ),
                )
            })
        })
        .collect()
}

fn write_engine_packages(
    project_root: &std::path::Path,
    requested: &[String],
) -> Result<(), String> {
    let manifest_path = project_root.join("acacia.toml");
    let text = std::fs::read_to_string(&manifest_path)
        .map_err(|err| format!("failed to read {}: {err}", manifest_path.display()))?;
    let mut document = text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|err| format!("failed to parse {}: {err}", manifest_path.display()))?;
    let mut enabled = toml_edit::Array::default();
    for package in requested {
        enabled.push(package.as_str());
    }
    enabled.set_trailing_comma(false);
    document["engine"]["packages"]["enabled"] = toml_edit::value(enabled);
    std::fs::write(&manifest_path, document.to_string())
        .map_err(|err| format!("failed to write {}: {err}", manifest_path.display()))?;
    Ok(())
}

fn project_path_from_options(request: &EditorHostRequest) -> Result<String, EditorHostResponse> {
    let Some(options) = request.arguments.get("options").and_then(object_field) else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires string argument 'path' or object argument 'options'.",
                request.api
            ),
        ));
    };
    let Some(name) = object_string_field(options, "name") else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires options.name.", request.api),
        ));
    };
    let Some(location) = object_string_field(options, "location") else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires options.location.", request.api),
        ));
    };
    Ok(PathBuf::from(location).join(name).display().to_string())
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

fn bool_arg(request: &EditorHostRequest, name: &str) -> Result<bool, EditorHostResponse> {
    request
        .arguments
        .get(name)
        .and_then(EditorHostValue::as_bool)
        .ok_or_else(|| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires boolean argument '{name}'.",
                    request.api
                ),
            )
        })
}

fn i32_arg(request: &EditorHostRequest, name: &str) -> Result<i32, EditorHostResponse> {
    request
        .arguments
        .get(name)
        .and_then(EditorHostValue::as_i64)
        .and_then(|value| i32::try_from(value).ok())
        .ok_or_else(|| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires 32-bit integer argument '{name}'.",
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

fn object_list_string_field(
    fields: &BTreeMap<String, EditorHostValue>,
    name: &str,
) -> Option<Vec<String>> {
    let EditorHostValue::List(values) = fields.get(name)? else {
        return None;
    };
    values
        .iter()
        .map(|value| value.as_str().map(str::to_string))
        .collect()
}

fn object_bool_field(fields: &BTreeMap<String, EditorHostValue>, name: &str) -> Option<bool> {
    fields.get(name).and_then(EditorHostValue::as_bool)
}

fn object_i64_field(fields: &BTreeMap<String, EditorHostValue>, name: &str) -> Option<i64> {
    fields.get(name).and_then(EditorHostValue::as_i64)
}

fn object_f64_field(fields: &BTreeMap<String, EditorHostValue>, name: &str) -> Option<f64> {
    fields.get(name).and_then(EditorHostValue::as_f64)
}

fn object_field(value: &EditorHostValue) -> Option<&BTreeMap<String, EditorHostValue>> {
    match value {
        EditorHostValue::Object(fields) => Some(fields),
        _ => None,
    }
}

fn vec2_arg(
    request: &EditorHostRequest,
    object: Option<&BTreeMap<String, EditorHostValue>>,
    name: &str,
) -> Result<[f32; 2], EditorHostResponse> {
    fixed_f32_arg(request, object, name).and_then(|values| {
        values.try_into().map_err(|values: Vec<f32>| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires argument '{name}' to have 2 numbers, got {}.",
                    request.api,
                    values.len()
                ),
            )
        })
    })
}

fn vec3_arg(
    request: &EditorHostRequest,
    object: Option<&BTreeMap<String, EditorHostValue>>,
    name: &str,
) -> Result<[f32; 3], EditorHostResponse> {
    fixed_f32_arg(request, object, name).and_then(|values| {
        values.try_into().map_err(|values: Vec<f32>| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires argument '{name}' to have 3 numbers, got {}.",
                    request.api,
                    values.len()
                ),
            )
        })
    })
}

fn quat_arg(
    request: &EditorHostRequest,
    object: Option<&BTreeMap<String, EditorHostValue>>,
    name: &str,
) -> Result<[f32; 4], EditorHostResponse> {
    fixed_f32_arg(request, object, name).and_then(|values| {
        values.try_into().map_err(|values: Vec<f32>| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires argument '{name}' to have 4 numbers, got {}.",
                    request.api,
                    values.len()
                ),
            )
        })
    })
}

fn f32_arg(
    request: &EditorHostRequest,
    object: Option<&BTreeMap<String, EditorHostValue>>,
    name: &str,
) -> Result<f32, EditorHostResponse> {
    let value = match object {
        Some(fields) => fields.get(name),
        None => request.arguments.get(name),
    }
    .ok_or_else(|| {
        EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires argument '{name}'.", request.api),
        )
    })?;
    match value {
        EditorHostValue::String(value) => value.parse::<f32>().map_err(|err| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' has invalid numeric value in argument '{name}': {err}.",
                    request.api
                ),
            )
        }),
        _ => value.as_f64().map(|value| value as f32).ok_or_else(|| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires argument '{name}' to be a number.",
                    request.api
                ),
            )
        }),
    }
}

fn fixed_f32_arg(
    request: &EditorHostRequest,
    object: Option<&BTreeMap<String, EditorHostValue>>,
    name: &str,
) -> Result<Vec<f32>, EditorHostResponse> {
    let value = match object {
        Some(fields) => fields.get(name),
        None => request.arguments.get(name),
    }
    .ok_or_else(|| {
        EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires argument '{name}'.", request.api),
        )
    })?;
    match value {
        EditorHostValue::List(values) => values
            .iter()
            .map(|value| {
                value.as_f64().map(|value| value as f32).ok_or_else(|| {
                    EditorHostResponse::error(
                        EditorHostErrorKind::InvalidArguments,
                        format!(
                            "Route '{}' requires numeric values in argument '{name}'.",
                            request.api
                        ),
                    )
                })
            })
            .collect(),
        EditorHostValue::String(value) => value
            .split(',')
            .map(str::trim)
            .map(|part| {
                part.parse::<f32>().map_err(|err| {
                    EditorHostResponse::error(
                        EditorHostErrorKind::InvalidArguments,
                        format!(
                            "Route '{}' has invalid numeric value in argument '{name}': {err}.",
                            request.api
                        ),
                    )
                })
            })
            .collect(),
        _ => Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires argument '{name}' to be a number list or comma-separated string.",
                request.api
            ),
        )),
    }
}

/// Serialize a runtime-readback [`NodeFile`] into an [`EditorHostValue`] tree so
/// it can be returned as the value of the `PlayStateSnapshot` route.
fn node_file_to_host_value(node_file: &acacia_node::NodeFile) -> EditorHostValue {
    match serde_json::to_value(node_file) {
        Ok(value) => json_to_host_value(value),
        Err(_) => EditorHostValue::Null,
    }
}

/// Convert ordinary JSON into the host value tree (numbers narrow to the
/// tightest of `U64`/`I64`/`F64`).
fn json_to_host_value(value: serde_json::Value) -> EditorHostValue {
    match value {
        serde_json::Value::Null => EditorHostValue::Null,
        serde_json::Value::Bool(value) => EditorHostValue::Bool(value),
        serde_json::Value::Number(number) => {
            if let Some(value) = number.as_u64() {
                EditorHostValue::U64(value)
            } else if let Some(value) = number.as_i64() {
                EditorHostValue::I64(value)
            } else {
                EditorHostValue::F64(number.as_f64().unwrap_or_default())
            }
        }
        serde_json::Value::String(value) => EditorHostValue::String(value),
        serde_json::Value::Array(values) => {
            EditorHostValue::List(values.into_iter().map(json_to_host_value).collect())
        }
        serde_json::Value::Object(fields) => EditorHostValue::Object(
            fields
                .into_iter()
                .map(|(key, value)| (key, json_to_host_value(value)))
                .collect(),
        ),
    }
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

fn session_value(snapshot: &EditorPanelSnapshot, play_mode_state: &str) -> EditorHostValue {
    object([
        ("projectPath", snapshot.project_path.clone().into()),
        ("projectName", snapshot.project_name.clone().into()),
        ("engineVersion", env!("CARGO_PKG_VERSION").into()),
        ("isDirty", snapshot.is_project_dirty.into()),
        ("playModeState", play_mode_state.to_string().into()),
    ])
}

fn snapshot_value(snapshot: &EditorPanelSnapshot) -> EditorHostValue {
    object([
        ("projectName", snapshot.project_name.clone().into()),
        ("projectPath", snapshot.project_path.clone().into()),
        (
            "nodes",
            EditorHostValue::List(
                snapshot
                    .nodes
                    .clone()
                    .into_iter()
                    .map(world_node_value)
                    .collect(),
            ),
        ),
        (
            "inspectorFields",
            EditorHostValue::List(
                snapshot
                    .inspector_fields
                    .clone()
                    .into_iter()
                    .map(inspector_field_value)
                    .collect(),
            ),
        ),
        (
            "assets",
            EditorHostValue::List(
                snapshot
                    .assets
                    .clone()
                    .into_iter()
                    .map(asset_value)
                    .collect(),
            ),
        ),
        (
            "consoleEntries",
            EditorHostValue::List(
                console_entries_with_diagnostics(snapshot)
                    .into_iter()
                    .map(console_entry_value)
                    .collect(),
            ),
        ),
        (
            "diagnostics",
            EditorHostValue::List(
                snapshot
                    .diagnostics
                    .clone()
                    .into_iter()
                    .map(diagnostic_value)
                    .collect(),
            ),
        ),
        (
            "nodeDiagnostics",
            EditorHostValue::List(
                snapshot
                    .diagnostics
                    .iter()
                    .filter(|diagnostic| diagnostic.node_id().is_some())
                    .cloned()
                    .map(diagnostic_value)
                    .collect(),
            ),
        ),
        ("selectedNodeId", snapshot.selected_node_id.clone().into()),
        (
            "selectedNodeName",
            snapshot.selected_node_name.clone().into(),
        ),
        (
            "selectedNodePosition",
            snapshot.selected_node_position.clone().into(),
        ),
        (
            "selectedNodeRotation",
            snapshot.selected_node_rotation.clone().into(),
        ),
        (
            "selectedNodeScale",
            snapshot.selected_node_scale.clone().into(),
        ),
        ("selectedAssetId", snapshot.selected_asset_id.clone().into()),
        (
            "inspectorTargetId",
            snapshot.inspector_target_id.clone().into(),
        ),
        (
            "inspectorTargetType",
            snapshot.inspector_target_type.clone().into(),
        ),
        (
            "inspectorSelectionCount",
            (snapshot.inspector_selection_count as u64).into(),
        ),
        ("inspectorLocked", snapshot.inspector_locked.into()),
        ("inspectorDebug", snapshot.inspector_debug.into()),
        ("activeTool", snapshot.active_tool.id().into()),
        ("viewportStatus", snapshot.viewport_status.clone().into()),
        ("isWorldDirty", snapshot.is_world_dirty.into()),
        (
            "isAssetRegistryDirty",
            snapshot.is_asset_registry_dirty.into(),
        ),
        (
            "isProjectSettingsDirty",
            snapshot.is_project_settings_dirty.into(),
        ),
        ("areScriptsDirty", snapshot.are_scripts_dirty.into()),
        ("isProjectDirty", snapshot.is_project_dirty.into()),
        ("canSaveWorld", snapshot.can_save_world.into()),
        ("canUndo", snapshot.can_undo.into()),
        ("canRedo", snapshot.can_redo.into()),
        ("undoLabel", snapshot.undo_label.clone().into()),
        ("redoLabel", snapshot.redo_label.clone().into()),
    ])
}

fn world_node_value(node: Node) -> EditorHostValue {
    object([
        ("node", node.id.into()),
        ("name", node.name.into()),
        (
            "parent",
            node.parent_id
                .map(EditorHostValue::String)
                .unwrap_or(EditorHostValue::Null),
        ),
        ("siblingIndex", EditorHostValue::I64(node.order.into())),
        ("isActive", node.active.into()),
        ("children", EditorHostValue::List(Vec::new())),
    ])
}

fn world_node_value_with_children(snapshot: &EditorPanelSnapshot, node: Node) -> EditorHostValue {
    let children = snapshot
        .nodes
        .iter()
        .filter(|child| child.parent_id.as_deref() == Some(node.id.as_str()))
        .map(|child| EditorHostValue::String(child.id.clone()))
        .collect();
    object([
        ("node", node.id.into()),
        ("name", node.name.into()),
        (
            "parent",
            node.parent_id
                .map(EditorHostValue::String)
                .unwrap_or(EditorHostValue::Null),
        ),
        ("siblingIndex", EditorHostValue::I64(node.order.into())),
        ("isActive", node.active.into()),
        ("children", EditorHostValue::List(children)),
    ])
}

fn asset_value(asset: AssetEntry) -> EditorHostValue {
    object([
        ("id", asset.id.into()),
        ("name", asset.name.into()),
        ("path", asset.path.into()),
        ("typeName", asset.kind.into()),
        (
            "labels",
            EditorHostValue::List(
                asset
                    .labels
                    .into_iter()
                    .map(EditorHostValue::String)
                    .collect(),
            ),
        ),
        ("lifecycleState", asset.lifecycle_state.label().into()),
    ])
}

fn asset_refresh_outcome_value(
    outcome: crate::project::ProjectAssetRefreshOutcome,
) -> EditorHostValue {
    object([
        (
            "assetCount",
            EditorHostValue::I64(outcome.asset_count as i64),
        ),
        (
            "staleCount",
            EditorHostValue::I64(outcome.stale_count as i64),
        ),
        (
            "importedCount",
            EditorHostValue::I64(outcome.imported_count as i64),
        ),
    ])
}

fn inspector_field_value(field: InspectorField) -> EditorHostValue {
    object([
        ("group", field.group.into()),
        ("name", field.name.into()),
        ("value", field.value.into()),
        ("editable", field.editable.into()),
        ("fieldKey", field.field_key.into()),
        ("component", field.component.into()),
        ("editorKind", field.editor_kind.into()),
        (
            "enumVariants",
            EditorHostValue::List(
                field
                    .enum_variants
                    .into_iter()
                    .map(EditorHostValue::String)
                    .collect(),
            ),
        ),
        ("isScript", field.is_script.into()),
        ("arrayIndex", EditorHostValue::I64(field.array_index as i64)),
    ])
}

fn console_entry_value(entry: ConsoleEntry) -> EditorHostValue {
    object([
        ("level", entry.level.label().into()),
        ("message", entry.message.into()),
        ("source", entry.source.into()),
    ])
}

fn diagnostic_value(diagnostic: EditorDiagnostic) -> EditorHostValue {
    let (node_id, node_name) = match &diagnostic.scope {
        EditorDiagnosticScope::Node { node_id, node_name } => (node_id.clone(), node_name.clone()),
        EditorDiagnosticScope::Project => (String::new(), String::new()),
    };
    object([
        ("code", diagnostic.code.label().into()),
        ("severity", diagnostic.severity.label().into()),
        ("scope", diagnostic.scope_label().into()),
        ("source", diagnostic.source.into()),
        ("subject", diagnostic.subject.into()),
        ("message", diagnostic.message.into()),
        ("remedy", diagnostic.remedy.unwrap_or_default().into()),
        ("nodeId", node_id.into()),
        ("nodeName", node_name.into()),
    ])
}

fn console_command_value(
    id: &'static str,
    display_name: &'static str,
    description: &'static str,
    usage: &'static str,
) -> EditorHostValue {
    object([
        ("id", id.into()),
        ("displayName", display_name.into()),
        ("description", description.into()),
        ("usage", usage.into()),
    ])
}

fn console_command_result_value(success: bool, message: impl Into<String>) -> EditorHostValue {
    let message = message.into();
    object([("success", success.into()), ("message", message.into())])
}

fn console_level_rank(level: &str) -> Option<u8> {
    match level {
        "Verbose" => Some(0),
        "Info" | "Log" => Some(1),
        "Warn" | "Warning" => Some(2),
        "Error" | "Assert" => Some(3),
        _ => None,
    }
}

fn importer_descriptor_value(descriptor: acacia_import::ImporterDescriptor) -> EditorHostValue {
    let display_name = descriptor.id.clone();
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

fn launcher_settings_value() -> EditorHostValue {
    let default_project_directory = dirs::document_dir()
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_default())
        .display()
        .to_string();
    object([
        ("defaultProjectDirectory", default_project_directory.into()),
        ("theme", "System".into()),
    ])
}

fn launcher_project_status_value(
    status: RecentProjectStatus,
    name: String,
    engine_version: String,
) -> EditorHostValue {
    let (kind, message) = match status {
        RecentProjectStatus::Valid => ("Valid", "Project is valid."),
        RecentProjectStatus::DirectoryMissing => {
            ("DirectoryMissing", "Project directory is missing.")
        }
        RecentProjectStatus::ManifestMissing => ("ManifestMissing", "Project manifest is missing."),
        RecentProjectStatus::ManifestInvalid => ("ManifestInvalid", "Project manifest is invalid."),
    };
    object([
        ("kind", kind.into()),
        ("name", name.into()),
        ("engineVersion", engine_version.into()),
        ("message", message.into()),
    ])
}

fn launcher_project_info_value(project: RecentProjectEntry) -> EditorHostValue {
    object([
        ("path", project.path.into()),
        ("name", project.name.into()),
        ("engineVersion", env!("CARGO_PKG_VERSION").into()),
        ("lastOpened", "1970-01-01T00:00:00+00:00".into()),
        ("status", "Valid".into()),
    ])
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

fn asset_by_id(snapshot: &EditorPanelSnapshot, id: &str) -> Option<AssetEntry> {
    snapshot.assets.iter().find(|asset| asset.id == id).cloned()
}

fn asset_preview_dimensions(
    snapshot: &EditorPanelSnapshot,
    asset: &AssetEntry,
) -> Result<Option<(u32, u32)>, EditorHostResponse> {
    if !is_preview_image_path(&asset.path) {
        return Ok(None);
    }
    if snapshot.project_path.is_empty() {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::Project,
            "No project is open.",
        ));
    }
    let path = asset_source_file(snapshot, &asset.path);
    image::image_dimensions(&path).map(Some).map_err(|err| {
        EditorHostResponse::error(
            EditorHostErrorKind::Asset,
            format!(
                "Preview image '{}' could not be read at '{}': {err}",
                asset.path,
                path.display()
            ),
        )
    })
}

fn is_preview_image_path(path: &str) -> bool {
    let path = path.split('#').next().unwrap_or(path);
    matches!(
        path.rsplit('.')
            .next()
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("png" | "jpg" | "jpeg" | "tga" | "bmp" | "hdr" | "exr")
    )
}

fn asset_source_file(snapshot: &EditorPanelSnapshot, asset_path: &str) -> PathBuf {
    PathBuf::from(&snapshot.project_path).join(asset_path.split('#').next().unwrap_or(asset_path))
}

fn read_editor_import_manifest(
    snapshot: &EditorPanelSnapshot,
) -> Result<ImportManifest, Box<dyn std::error::Error>> {
    if snapshot.project_path.is_empty() {
        return Ok(ImportManifest::new());
    }
    for manifest_path in [
        PathBuf::from(&snapshot.project_path).join(".acacia-cache/imports/import.manifest"),
        PathBuf::from(&snapshot.project_path).join(".acacia-cache/import.manifest"),
    ] {
        if !manifest_path.exists() {
            continue;
        }
        let contents = std::fs::read_to_string(manifest_path)?;
        return Ok(ImportManifest::from_toml(&contents)?);
    }
    Ok(ImportManifest::new())
}

fn asset_folder_path(
    snapshot: &EditorPanelSnapshot,
    folder: &str,
) -> Result<PathBuf, EditorHostResponse> {
    if folder.is_empty() {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            "Asset folder path cannot be empty.",
        ));
    }
    asset_folder_path_allow_root(snapshot, folder)
}

fn asset_folder_path_allow_root(
    snapshot: &EditorPanelSnapshot,
    folder: &str,
) -> Result<PathBuf, EditorHostResponse> {
    if snapshot.project_path.is_empty() {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::Project,
            "No project is open.",
        ));
    }
    if folder
        .split('/')
        .any(|part| !part.is_empty() && (part == "." || part == ".."))
    {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Invalid asset folder path '{folder}'."),
        ));
    }
    Ok(PathBuf::from(&snapshot.project_path)
        .join("assets")
        .join(folder))
}

fn object(entries: impl IntoIterator<Item = (&'static str, EditorHostValue)>) -> EditorHostValue {
    EditorHostValue::Object(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

/// Overlay a live play-world snapshot's transforms onto an authored world,
/// matched by stable node id. The authored world supplies render components
/// (cameras, meshes, UI assets) while the live snapshot supplies the running
/// positions. Used by headless render screenshots and by the editor shell's
/// live PlayMode mirror.
pub fn overlay_live_transforms(authored: &mut acacia_node::NodeFile, live: &acacia_node::NodeFile) {
    let by_id: BTreeMap<_, _> = live.nodes.iter().map(|node| (node.id, node)).collect();
    for node in &mut authored.nodes {
        let Some(live_node) = by_id.get(&node.id) else {
            continue;
        };
        if let (Some(authored_transform), Some(live_transform)) =
            (node.transform_3d.as_mut(), live_node.transform_3d.as_ref())
        {
            *authored_transform = live_transform.clone();
        }
        if let (Some(authored_transform), Some(live_transform)) =
            (node.transform_2d.as_mut(), live_node.transform_2d.as_ref())
        {
            *authored_transform = live_transform.clone();
        }
    }
}

fn render_frame_value(frame: &crate::play::RenderedFrame) -> EditorHostValue {
    object([
        ("path", frame.path.display().to_string().into()),
        ("width", (frame.width as u64).into()),
        ("height", (frame.height as u64).into()),
        ("nonBlank", frame.non_blank.into()),
        ("meanLuma", EditorHostValue::F64(frame.mean_luma as f64)),
    ])
}

fn script_reload_result_value(result: &ScriptReloadResult) -> EditorHostValue {
    object([
        (
            "mode",
            match result.mode {
                crate::play::ScriptReloadMode::Patch => "Patch",
                crate::play::ScriptReloadMode::Full => "Full",
            }
            .into(),
        ),
        ("message", result.message.clone().into()),
    ])
}

fn script_reload_state_label(state: ScriptReloadState) -> &'static str {
    match state {
        ScriptReloadState::Idle => "Idle",
        ScriptReloadState::Building => "Building",
        ScriptReloadState::ReloadPending => "ReloadPending",
        ScriptReloadState::Reloading => "Reloading",
        ScriptReloadState::ReloadFailed => "ReloadFailed",
    }
}

fn script_change_policy_label(policy: ScriptChangePolicy) -> &'static str {
    match policy {
        ScriptChangePolicy::ReloadAndContinue => "ReloadAndContinue",
        ScriptChangePolicy::ReloadAfterPlay => "ReloadAfterPlay",
        ScriptChangePolicy::StopPlayAndReload => "StopPlayAndReload",
    }
}

fn parse_script_change_policy(value: &str) -> Option<ScriptChangePolicy> {
    match value {
        "ReloadAndContinue" => Some(ScriptChangePolicy::ReloadAndContinue),
        "ReloadAfterPlay" => Some(ScriptChangePolicy::ReloadAfterPlay),
        "StopPlayAndReload" => Some(ScriptChangePolicy::StopPlayAndReload),
        _ => None,
    }
}

/// Parse a flat list of numbers (ints or floats) into `f32`s. Returns `None`
/// if the argument is absent, not a list, or contains a non-numeric element.
#[cfg(any(
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d"
))]
fn f32_list_arg(request: &EditorHostRequest, name: &str) -> Option<Vec<f32>> {
    match request.arguments.get(name) {
        Some(EditorHostValue::List(items)) => {
            items.iter().map(|v| v.as_f64().map(|n| n as f32)).collect()
        }
        _ => None,
    }
}

/// Parse a flat list of non-negative integers into `u32`s. Returns `None` if
/// the argument is absent, not a list, or contains a non-`u32` element.
#[cfg(any(
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d"
))]
fn u32_list_arg(request: &EditorHostRequest, name: &str) -> Option<Vec<u32>> {
    match request.arguments.get(name) {
        Some(EditorHostValue::List(items)) => items
            .iter()
            .map(|v| v.as_u64().and_then(|n| u32::try_from(n).ok()))
            .collect(),
        _ => None,
    }
}

/// Read an optional numeric argument as `f32`.
#[cfg(any(
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d"
))]
fn optional_f32_arg(request: &EditorHostRequest, name: &str) -> Option<f32> {
    request
        .arguments
        .get(name)
        .and_then(EditorHostValue::as_f64)
        .map(|n| n as f32)
}

#[cfg(any(
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d"
))]
fn nav_bake_report_value(report: &crate::play::NavBakeReport) -> EditorHostValue {
    object([
        ("polygonCount", (report.polygon_count as u64).into()),
        ("vertexCount", (report.vertex_count as u64).into()),
        ("boundsMin", float3_value(report.bounds_min)),
        ("boundsMax", float3_value(report.bounds_max)),
    ])
}

#[cfg(any(
    feature = "editor-package-acacia-navigation2d",
    feature = "editor-package-acacia-navigation3d"
))]
fn float3_value(values: [f32; 3]) -> EditorHostValue {
    EditorHostValue::List(
        values
            .iter()
            .map(|&v| EditorHostValue::F64(v as f64))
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
#[path = "host/tests.rs"]
mod tests;
