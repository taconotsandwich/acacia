use std::collections::BTreeMap;

#[path = "host/ffi.rs"]
mod ffi;
#[path = "host/protocol.rs"]
mod protocol;
#[path = "host/route_args.rs"]
mod route_args;
#[path = "host/routes/mod.rs"]
mod routes;
#[path = "host/values.rs"]
mod values;

use acacia_api_desc::DescriptorManifest;

pub use ffi::{
    acacia_editor_host_create, acacia_editor_host_destroy, acacia_editor_host_dispatch_json,
    acacia_editor_host_free_buffer, AcaciaEditorHostBuffer,
};
pub use protocol::{
    EditorHostError, EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue,
    EDITOR_PROTOCOL_VERSION, EDITOR_ROUTE_SCHEMA_VERSION,
};
pub(crate) use route_args::*;
pub use values::overlay_live_transforms;
pub(crate) use values::*;

#[cfg(test)]
use crate::state::NodeDimension;

#[cfg(test)]
use crate::play::{PlayLog, PlayLogLevel, PlayStepResult};
use crate::{play::PlayModeBackend, recent::LauncherService, service::EditorService};

type ComponentManifestResolver = fn(&std::path::Path) -> Result<DescriptorManifest, String>;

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

#[cfg(test)]
#[path = "host/tests.rs"]
mod tests;
