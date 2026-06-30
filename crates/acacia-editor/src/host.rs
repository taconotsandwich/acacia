use std::{collections::BTreeMap, ptr, slice, str};

#[path = "host/route_args.rs"]
mod route_args;
#[path = "host/routes/mod.rs"]
mod routes;
#[path = "host/values.rs"]
mod values;

use acacia_api_desc::DescriptorManifest;
use serde::{Deserialize, Serialize};

pub(crate) use route_args::*;
pub use values::overlay_live_transforms;
pub(crate) use values::*;

#[cfg(test)]
use crate::state::NodeDimension;

#[cfg(test)]
use crate::play::{PlayLog, PlayLogLevel, PlayStepResult};
use crate::{play::PlayModeBackend, recent::LauncherService, service::EditorService};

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
