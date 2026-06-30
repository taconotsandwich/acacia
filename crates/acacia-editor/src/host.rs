use std::{collections::BTreeMap, path::PathBuf, ptr, slice, str};

use acacia_api_desc::{
    ComponentDescriptor, DescriptorManifest, DescriptorValue, FieldDescriptor, FieldType,
};
use acacia_asset::{ImportManifest, PlatformProfile};
use acacia_core::AssetId;
use acacia_engine_packages::{
    catalog, resolve_engine_packages, EnginePackageDomain, EnginePackageKind,
};
use acacia_node::Transform2DData;
use acacia_project::manifest::ProjectManifest;
use serde::{Deserialize, Serialize};

use crate::{
    asset_tree::{
        asset_parent_folder, immediate_child_folder, is_user_visible_path, join_asset_folder,
        normalize_folder_arg,
    },
    play::{PlayLog, PlayLogLevel, PlayModeBackend, PlayStepResult, ScriptReloadResult},
    recent::{
        LauncherProjectResult, LauncherService, LauncherServiceError, RecentProjectEntry,
        RecentProjectStatus,
    },
    service::{
        EditorCommandErrorKind, EditorCommandResult, EditorCommandStatus, EditorJobId,
        EditorJobKind, EditorJobOperation, EditorJobRequest, EditorJobSnapshot, EditorService,
        ScriptChangePolicy, ScriptReloadState,
    },
    state::{
        console_entries_with_diagnostics, AssetEntry, ConsoleEntry, ConsoleLevel, EditorDiagnostic,
        EditorDiagnosticScope, EditorPanelSnapshot, InspectorField, NewNodeParent, Node,
        NodeDimension,
    },
};

pub const EDITOR_PROTOCOL_VERSION: &str = "2026-06-18";
pub const EDITOR_ROUTE_SCHEMA_VERSION: u64 = 1;

const SUPPORTED_ROUTES: &[&str] = &[
    "Acacia.Editor.Headless.Snapshot",
    "Acacia.Editor.Headless.DescribeRoute",
    "Acacia.Editor.Headless.DescribeRoutes",
    "Acacia.Editor.EditorApplication.Session",
    "Acacia.Editor.EditorApplication.PlayModeState",
    "Acacia.Editor.EditorApplication.EnterPlayMode",
    "Acacia.Editor.EditorApplication.PausePlayMode",
    "Acacia.Editor.EditorApplication.StepFrame",
    "Acacia.Editor.EditorApplication.ExitPlayMode",
    "Acacia.Editor.EditorApplication.PlayStateSnapshot",
    "Acacia.Editor.EditorApplication.SendCommand",
    "Acacia.Editor.EditorApplication.SendInput",
    "Acacia.Editor.EditorApplication.SendPointer",
    "Acacia.Editor.EditorApplication.RenderFrame",
    #[cfg(any(
        feature = "editor-package-acacia-navigation2d",
        feature = "editor-package-acacia-navigation3d"
    ))]
    "Acacia.Editor.Authoring.Navigation.Bake",
    #[cfg(feature = "editor-package-acacia-render3d")]
    "Acacia.Editor.Authoring.Lighting.BakeProbes",
    #[cfg(feature = "editor-package-acacia-render")]
    "Acacia.Editor.Authoring.ShaderGraph.Compile",
    "Acacia.Editor.EditorApplication.SaveCurrentWorld",
    "Acacia.Editor.EditorApplication.SaveAll",
    "Acacia.Editor.EditorApplication.RepaintAll",
    "Acacia.Editor.Build.BuildScripts",
    "Acacia.Editor.Scripting.ScriptReloadState",
    "Acacia.Editor.Scripting.SetScriptChangePolicy",
    "Acacia.Editor.Scripting.ReloadScripts",
    "Acacia.Editor.Scripting.LockScriptReload",
    "Acacia.Editor.Scripting.UnlockScriptReload",
    "Acacia.Editor.Build.BuildPlayer",
    "Acacia.Editor.Build.CreateScript",
    "Acacia.Editor.Packages.EnginePackages.GetPackages",
    "Acacia.Editor.Packages.EnginePackages.SetEnabled",
    "Acacia.Editor.World.WorldDocument.Current",
    "Acacia.Editor.World.WorldDocument.New",
    "Acacia.Editor.World.WorldDocument.Open",
    "Acacia.Editor.World.WorldDocument.Save",
    "Acacia.Editor.World.WorldDocument.SaveAs",
    "Acacia.Editor.World.WorldDocument.Close",
    "Acacia.Editor.World.WorldDocument.Path",
    "Acacia.Editor.World.WorldDocument.Name",
    "Acacia.Editor.World.WorldDocument.IsDirty",
    "Acacia.Editor.World.WorldDocument.Roots",
    "Acacia.Editor.Launcher.Launcher.RecentProjects",
    "Acacia.Editor.Launcher.Launcher.Settings",
    "Acacia.Editor.Launcher.Launcher.ValidateProjectPath",
    "Acacia.Editor.Launcher.Launcher.OpenProject",
    "Acacia.Editor.Launcher.Launcher.CreateProject",
    "Acacia.Editor.Launcher.Launcher.RegisterExistingProject",
    "Acacia.Editor.Launcher.Launcher.RemoveRecentProject",
    "Acacia.Editor.Assets.EditorAssets.Import",
    #[cfg(feature = "editor-package-acacia-render3d")]
    "Acacia.Editor.Assets.EditorAssets.CreatePrimitiveMesh",
    #[cfg(feature = "editor-package-acacia-render")]
    "Acacia.Editor.Assets.EditorAssets.CreateMaterial",
    "Acacia.Editor.Assets.EditorAssets.CreateDataAsset",
    #[cfg(feature = "editor-package-acacia-ui")]
    "Acacia.Editor.Assets.EditorAssets.CreateUIDocument",
    #[cfg(feature = "editor-package-acacia-animation")]
    "Acacia.Editor.Assets.EditorAssets.CreateAnimationClip",
    #[cfg(feature = "editor-package-acacia-timeline")]
    "Acacia.Editor.Assets.EditorAssets.CreateTimeline",
    "Acacia.Editor.Assets.AssetImporterRegistry.GetImporters",
    "Acacia.Editor.Assets.ManagedAssetImporter.Commit",
    "Acacia.Editor.Assets.EditorAssets.Refresh",
    "Acacia.Editor.Assets.EditorAssets.GetFolders",
    "Acacia.Editor.Assets.EditorAssets.GetAssets",
    "Acacia.Editor.Assets.EditorAssets.GetAsset",
    "Acacia.Editor.Assets.EditorAssets.GetAssetAtPath",
    "Acacia.Editor.Assets.EditorAssets.GetPath",
    "Acacia.Editor.Assets.EditorAssets.Search",
    "Acacia.Editor.Assets.EditorAssets.GetPreview",
    "Acacia.Editor.Assets.EditorAssets.GetDependencies",
    "Acacia.Editor.Assets.EditorAssets.Reimport",
    "Acacia.Editor.Assets.EditorAssets.Rename",
    "Acacia.Editor.Assets.EditorAssets.Move",
    "Acacia.Editor.Assets.EditorAssets.Delete",
    "Acacia.Editor.Assets.EditorAssets.CreateFolder",
    "Acacia.Editor.Assets.EditorAssets.DeleteFolder",
    "Acacia.Editor.Assets.EditorAssets.GetLabels",
    "Acacia.Editor.Assets.EditorAssets.SetLabels",
    "Acacia.Editor.Assets.EditorAssets.SetField",
    "Acacia.Editor.Assets.NodeAssets.SetNodeField",
    "Acacia.Editor.Assets.CssAssets.SetStylesheetField",
    #[cfg(feature = "editor-package-acacia-ui")]
    "Acacia.Editor.UI.UIDocuments.SetElementField",
    #[cfg(feature = "editor-package-acacia-ui")]
    "Acacia.Editor.UI.UIDocuments.SetStylesheetField",
    #[cfg(feature = "editor-package-acacia-ui")]
    "Acacia.Editor.UI.UIDocuments.SetStyleProperty",
    #[cfg(feature = "editor-package-acacia-ui")]
    "Acacia.Editor.UI.UIDocuments.InsertElementTemplate",
    #[cfg(feature = "editor-package-acacia-ui")]
    "Acacia.Editor.UI.UIDocuments.PrepareAuthoringIds",
    "Acacia.Editor.Assets.EditorAssets.StartAssetEditing",
    "Acacia.Editor.Assets.EditorAssets.StopAssetEditing",
    "Acacia.Editor.Undo.EditorUndo.CanUndo",
    "Acacia.Editor.Undo.EditorUndo.CanRedo",
    "Acacia.Editor.Undo.EditorUndo.NextUndoLabel",
    "Acacia.Editor.Undo.EditorUndo.NextRedoLabel",
    "Acacia.Editor.Undo.EditorUndo.Undo",
    "Acacia.Editor.Undo.EditorUndo.Redo",
    "Acacia.Editor.World.Selection.Nodes",
    "Acacia.Editor.World.Selection.Active",
    "Acacia.Editor.World.Selection.Set",
    "Acacia.Editor.World.Selection.Clear",
    "Acacia.Editor.World.WorldNodes.GetRootNodes",
    "Acacia.Editor.World.WorldNodes.GetChildren",
    "Acacia.Editor.World.WorldNodes.GetNode",
    "Acacia.Editor.World.WorldNodes.Rename",
    "Acacia.Editor.World.WorldNodes.CreateNode",
    "Acacia.Editor.World.WorldNodes.Duplicate",
    "Acacia.Editor.World.WorldNodes.Delete",
    "Acacia.Editor.World.WorldNodes.Reparent",
    "Acacia.Editor.World.WorldNodes.Reorder",
    "Acacia.Editor.World.WorldNodes.SetEnabled",
    "Acacia.Editor.World.WorldNodes.GetTransform2D",
    "Acacia.Editor.World.WorldNodes.SetTransform2D",
    "Acacia.Editor.World.WorldNodes.GetTransform3D",
    "Acacia.Editor.World.WorldNodes.SetTransform3D",
    "Acacia.Editor.World.WorldNodes.FindByName",
    "Acacia.Editor.Inspection.Inspector.Inspect",
    "Acacia.Editor.Inspection.Inspector.GetComponentSchemas",
    "Acacia.Editor.Inspection.Inspector.GetAttachableComponents",
    "Acacia.Editor.Inspection.Inspector.AttachComponent",
    "Acacia.Editor.Inspection.Inspector.RemoveComponent",
    "Acacia.Editor.Inspection.Inspector.GetAttachableScripts",
    "Acacia.Editor.Inspection.Inspector.AttachScript",
    "Acacia.Editor.Inspection.Inspector.DetachScript",
    "Acacia.Editor.Inspection.Inspector.SetScriptEnabled",
    "Acacia.Editor.Inspection.Inspector.GetValue",
    "Acacia.Editor.Inspection.Inspector.SetValue",
    "Acacia.Editor.Inspection.Inspector.ArrayEdit",
    "Acacia.Editor.Inspection.Inspector.ResetComponent",
    "Acacia.Editor.Inspection.Inspector.RevertProperty",
    "Acacia.Editor.Inspection.Inspector.RevertAll",
    "Acacia.Editor.World.NodeAssets.Instantiate",
    "Acacia.Editor.World.NodeAssets.CreateNodeAsset",
    "Acacia.Editor.Inspection.InspectorEditorRegistry.Register",
    "Acacia.Editor.Inspection.InspectorEditorRegistry.GetRegisteredEditors",
    "Acacia.Editor.World.WorldInspector.SetComponentField",
    "Acacia.Editor.World.WorldInspector.SetScriptField",
    "Acacia.Editor.Diagnostics.EditorConsole.GetEntries",
    "Acacia.Editor.Diagnostics.EditorConsole.Clear",
    "Acacia.Editor.Diagnostics.EditorConsole.SetErrorPauseEnabled",
    "Acacia.Editor.Diagnostics.EditorConsole.SetCollapseEnabled",
    "Acacia.Editor.Diagnostics.EditorConsole.SetClearOnPlay",
    "Acacia.Editor.Diagnostics.EditorConsole.Execute",
    "Acacia.Editor.Diagnostics.EditorConsole.GetCommands",
    "Acacia.Editor.Service.Jobs.EnqueueImportAsset",
    "Acacia.Editor.Service.Jobs.RunNext",
    "Acacia.Editor.Service.Jobs.Run",
    "Acacia.Editor.Service.Jobs.List",
];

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

    /// Forward play-session logs to the editor console so they appear in
    /// `consoleEntries` snapshots alongside editor messages.
    fn forward_play_logs(&mut self, logs: Vec<PlayLog>) {
        let mut pause_for_error = false;
        for log in logs {
            let level = match log.level {
                PlayLogLevel::Info => ConsoleLevel::Info,
                PlayLogLevel::Warn => ConsoleLevel::Warn,
                PlayLogLevel::Error => ConsoleLevel::Error,
            };
            pause_for_error |= self.console_error_pause_enabled && level == ConsoleLevel::Error;
            self.service.push_console_entry(ConsoleEntry {
                level,
                message: log.message,
                source: log.source,
            });
        }
        if pause_for_error && self.play_mode_state == "Playing" {
            self.play_mode_state = "Paused".to_string();
        }
    }

    fn enter_play_with_backend(&mut self) -> EditorHostResponse {
        if !self.service.has_world() {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                "No world document is loaded to play.",
            );
        }
        let node_file = match self.service.to_node_file() {
            Ok(node_file) => node_file,
            Err(err) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Failed to serialize world document for play: {err}"),
                )
            }
        };
        let project_root = PathBuf::from(self.service.project_path());
        let outcome = {
            let backend = self.play_backend.as_mut().expect("backend present");
            backend.enter(&node_file, &project_root)
        };
        self.finish_play_step(outcome, "Entered play mode.")
    }

    fn step_play_with_backend(&mut self, frames: u32) -> EditorHostResponse {
        let outcome = {
            let backend = self.play_backend.as_mut().expect("backend present");
            backend.step(frames)
        };
        self.finish_play_step(outcome, &format!("Stepped {frames} frame(s)."))
    }

    fn finish_play_step(
        &mut self,
        outcome: Result<PlayStepResult, crate::play::PlayError>,
        message: &str,
    ) -> EditorHostResponse {
        match outcome {
            Ok(result) => {
                self.play_mode_state = "Playing".to_string();
                self.forward_play_logs(result.logs);
                command_response(
                    EditorCommandResult::succeeded(
                        message.to_string(),
                        "editor",
                        vec![
                            crate::service::EditorRefreshHint::Project,
                            crate::service::EditorRefreshHint::Console,
                        ],
                    ),
                    None,
                )
            }
            Err(err) => {
                EditorHostResponse::error(EditorHostErrorKind::State, format!("Play failed: {err}"))
            }
        }
    }

    fn play_state_snapshot(&self) -> EditorHostResponse {
        let Some(backend) = self.play_backend.as_ref() else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                "No play backend is installed.",
            );
        };
        if !backend.is_active() {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                "No active play session.",
            );
        }
        match backend.snapshot() {
            Ok(node_file) => EditorHostResponse::success(Some(node_file_to_host_value(&node_file))),
            Err(err) => EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Play snapshot failed: {err}"),
            ),
        }
    }

    pub fn apply_script_build_result_with_reload(
        &mut self,
        result: Result<crate::project::BuildOutcome, crate::project::EditorProjectError>,
    ) -> EditorCommandResult {
        let build_result = self.service.apply_script_build_result(result);
        if build_result.status == EditorCommandStatus::Failed {
            return build_result;
        }

        let Some(backend) = self.play_backend.as_ref() else {
            self.service
                .set_script_reload_state(ScriptReloadState::Idle);
            return build_result;
        };
        if !backend.is_active() || !backend.scripts_loaded() {
            self.service
                .set_script_reload_state(ScriptReloadState::Idle);
            return build_result;
        }

        if self.service.script_reload_locked() {
            self.service
                .set_script_reload_state(ScriptReloadState::ReloadPending);
            self.emit_script_reload_hook(
                "script reload pending",
                "Script reload is locked; reload remains pending.",
                ConsoleLevel::Warn,
            );
            return self.merge_script_reload_message(
                build_result,
                "Script reload pending because reload is locked.",
            );
        }

        match self.service.script_change_policy() {
            ScriptChangePolicy::ReloadAndContinue => match self.reload_active_play_scripts() {
                Ok(reload) => self.merge_script_reload_message(build_result, &reload.message),
                Err(message) => EditorCommandResult::failed(
                    format!("C# scripts built, but script reload failed: {message}"),
                    "scripting",
                    EditorCommandErrorKind::State,
                    vec![
                        crate::service::EditorRefreshHint::Console,
                        crate::service::EditorRefreshHint::Project,
                        crate::service::EditorRefreshHint::Jobs,
                    ],
                ),
            },
            ScriptChangePolicy::ReloadAfterPlay => {
                self.service
                    .set_script_reload_state(ScriptReloadState::ReloadPending);
                self.emit_script_reload_hook(
                    "script reload pending",
                    "Script reload deferred until play mode exits.",
                    ConsoleLevel::Info,
                );
                self.merge_script_reload_message(
                    build_result,
                    "Script reload pending until play mode exits.",
                )
            }
            ScriptChangePolicy::StopPlayAndReload => {
                let exit_result = self
                    .play_backend
                    .as_mut()
                    .expect("backend checked above")
                    .exit();
                match exit_result {
                    Ok(()) => {
                        self.play_mode_state = "Edit".to_string();
                        self.service
                            .set_script_reload_state(ScriptReloadState::Idle);
                        self.emit_script_reload_hook(
                            "script reload after stop",
                            "Stopped play mode; rebuilt scripts will load on the next play session.",
                            ConsoleLevel::Info,
                        );
                        self.merge_script_reload_message(
                            build_result,
                            "Stopped play mode; rebuilt scripts will load on next play.",
                        )
                    }
                    Err(err) => {
                        self.service
                            .set_script_reload_state(ScriptReloadState::ReloadFailed);
                        self.emit_script_reload_hook(
                            "script reload failed",
                            format!("StopPlayAndReload failed: {err}"),
                            ConsoleLevel::Error,
                        );
                        EditorCommandResult::failed(
                            format!("C# scripts built, but stopping play failed: {err}"),
                            "scripting",
                            EditorCommandErrorKind::State,
                            vec![
                                crate::service::EditorRefreshHint::Console,
                                crate::service::EditorRefreshHint::Project,
                                crate::service::EditorRefreshHint::Jobs,
                            ],
                        )
                    }
                }
            }
        }
    }

    fn reload_active_play_scripts(&mut self) -> Result<ScriptReloadResult, String> {
        if self.service.script_reload_locked() {
            self.service
                .set_script_reload_state(ScriptReloadState::ReloadPending);
            return Err("script reload is locked".to_string());
        }
        let Some(backend) = self.play_backend.as_ref() else {
            return Err("no play backend is installed".to_string());
        };
        if !backend.is_active() {
            self.service
                .set_script_reload_state(ScriptReloadState::Idle);
            return Err("no play session is active".to_string());
        }
        if !backend.scripts_loaded() {
            self.service
                .set_script_reload_state(ScriptReloadState::Idle);
            return Err("the active play session has no loaded managed scripts".to_string());
        }

        self.service
            .set_script_reload_state(ScriptReloadState::Reloading);
        self.emit_script_reload_hook(
            "before script reload",
            "Before script reload.",
            ConsoleLevel::Info,
        );
        let project_root = PathBuf::from(self.service.project_path());
        let outcome = self
            .play_backend
            .as_mut()
            .expect("backend checked above")
            .reload_scripts(&project_root);
        match outcome {
            Ok(result) => {
                self.service
                    .set_script_reload_state(ScriptReloadState::Idle);
                self.emit_script_reload_hook(
                    "after script reload",
                    result.message.clone(),
                    ConsoleLevel::Info,
                );
                Ok(result)
            }
            Err(err) => {
                let message = err.to_string();
                self.service
                    .set_script_reload_state(ScriptReloadState::ReloadFailed);
                self.emit_script_reload_hook(
                    "script reload failed",
                    message.clone(),
                    ConsoleLevel::Error,
                );
                Err(message)
            }
        }
    }

    fn merge_script_reload_message(
        &self,
        mut result: EditorCommandResult,
        reload_message: &str,
    ) -> EditorCommandResult {
        result.message = format!("{} {reload_message}", result.message);
        for hint in [
            crate::service::EditorRefreshHint::Console,
            crate::service::EditorRefreshHint::Project,
            crate::service::EditorRefreshHint::Inspector,
        ] {
            if !result.refresh_hints.contains(&hint) {
                result.refresh_hints.push(hint);
            }
        }
        result
    }

    fn emit_script_reload_hook(
        &mut self,
        hook: impl Into<String>,
        message: impl Into<String>,
        level: ConsoleLevel,
    ) {
        self.service.push_console_entry(ConsoleEntry {
            level,
            message: message.into(),
            source: hook.into(),
        });
    }

    fn scripting_reload_state_route(&self) -> EditorHostResponse {
        EditorHostResponse::success(Some(object([
            (
                "state",
                script_reload_state_label(self.service.script_reload_state()).into(),
            ),
            (
                "policy",
                script_change_policy_label(self.service.script_change_policy()).into(),
            ),
            ("locked", self.service.script_reload_locked().into()),
        ])))
    }

    fn set_script_change_policy_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let Some(policy) = request
            .arguments
            .get("policy")
            .and_then(EditorHostValue::as_str)
            .and_then(parse_script_change_policy)
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "SetScriptChangePolicy requires policy: ReloadAndContinue, ReloadAfterPlay, or StopPlayAndReload.",
            );
        };
        self.service.set_script_change_policy(policy);
        command_response(
            EditorCommandResult::succeeded(
                format!(
                    "Script change policy set to {}.",
                    script_change_policy_label(policy)
                ),
                "scripting",
                vec![crate::service::EditorRefreshHint::Project],
            ),
            Some(object([
                ("policy", script_change_policy_label(policy).into()),
                (
                    "state",
                    script_reload_state_label(self.service.script_reload_state()).into(),
                ),
            ])),
        )
    }

    fn reload_scripts_route(&mut self) -> EditorHostResponse {
        match self.reload_active_play_scripts() {
            Ok(result) => command_response(
                EditorCommandResult::succeeded(
                    result.message.clone(),
                    "scripting",
                    vec![
                        crate::service::EditorRefreshHint::Console,
                        crate::service::EditorRefreshHint::Project,
                        crate::service::EditorRefreshHint::Inspector,
                    ],
                ),
                Some(script_reload_result_value(&result)),
            ),
            Err(message) => EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Script reload failed: {message}"),
            ),
        }
    }

    fn build_scripts_route(&mut self) -> EditorCommandResult {
        self.service
            .set_script_reload_state(ScriptReloadState::Building);
        let cancel = crate::project::BuildCancelHandle::new();
        let result = crate::project::prepare_build_scripts_params(self.service.project_path())
            .and_then(|params| crate::project::run_build_scripts_blocking(&params, &cancel));
        self.apply_script_build_result_with_reload(result)
    }

    fn lock_script_reload_route(&mut self) -> EditorHostResponse {
        self.service.lock_script_reload();
        command_response(
            EditorCommandResult::succeeded(
                "Script reload locked.",
                "scripting",
                vec![crate::service::EditorRefreshHint::Project],
            ),
            Some(object([("locked", true.into())])),
        )
    }

    fn unlock_script_reload_route(&mut self) -> EditorHostResponse {
        let unlocked = self.service.unlock_script_reload();
        command_response(
            EditorCommandResult::succeeded(
                if unlocked {
                    "Script reload unlocked."
                } else {
                    "Script reload was not locked."
                },
                "scripting",
                vec![crate::service::EditorRefreshHint::Project],
            ),
            Some(object([(
                "locked",
                self.service.script_reload_locked().into(),
            )])),
        )
    }

    /// Inject a string command into a live play session's script field — the
    /// headless "input" path for command-driven games. Forwards `script`,
    /// `field` (default `"Command"`), and `value` to the runtime backend, which
    /// writes the field so the running script reads it on the next `StepFrame`.
    fn send_command_to_backend(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let Some(backend) = self.play_backend.as_mut() else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                "No play backend is installed.",
            );
        };
        let Some(script) = request
            .arguments
            .get("script")
            .and_then(EditorHostValue::as_str)
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "SendCommand requires a 'script' string argument (the script class name).",
            );
        };
        let field = request
            .arguments
            .get("field")
            .and_then(EditorHostValue::as_str)
            .unwrap_or("Command");
        let Some(value) = request
            .arguments
            .get("value")
            .and_then(EditorHostValue::as_str)
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "SendCommand requires a 'value' string argument.",
            );
        };
        match backend.send_command(script, field, value) {
            Ok(()) => command_response(
                EditorCommandResult::succeeded(
                    format!("Sent command to {script}.{field}."),
                    "editor",
                    vec![crate::service::EditorRefreshHint::Console],
                ),
                None,
            ),
            Err(err) => EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Send command failed: {err}"),
            ),
        }
    }

    /// Drive the live play session's keyboard — the headless "input" path for
    /// real-time games. `keys` is the set of control names held this frame (e.g.
    /// `["ArrowRight", "Space"]`); an absent or empty list releases all keys. The
    /// backend feeds raw device state so a running script reads it through the
    /// normal `Keyboard` API on the next `StepFrame`. The agent is the player.
    fn send_input_to_backend(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let Some(backend) = self.play_backend.as_mut() else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                "No play backend is installed.",
            );
        };
        // Accept a list of control names, a single name string, or nothing
        // (release all). Reject any non-string entry rather than silently
        // dropping it, so a malformed request is visible to the agent.
        let keys: Vec<String> = match request.arguments.get("keys") {
            None => Vec::new(),
            Some(EditorHostValue::List(_)) => {
                match object_list_string_field(&request.arguments, "keys") {
                    Some(keys) => keys,
                    None => {
                        return EditorHostResponse::error(
                            EditorHostErrorKind::InvalidArguments,
                            "SendInput 'keys' must be a list of control-name strings (e.g. \"ArrowLeft\").",
                        )
                    }
                }
            }
            Some(value) => match value.as_str() {
                Some(key) if !key.is_empty() => vec![key.to_string()],
                Some(_) => Vec::new(),
                None => {
                    return EditorHostResponse::error(
                        EditorHostErrorKind::InvalidArguments,
                        "SendInput 'keys' must be a string or a list of strings.",
                    )
                }
            },
        };

        match backend.send_input(&keys) {
            Ok(()) => {
                let message = if keys.is_empty() {
                    "Released all keys.".to_string()
                } else {
                    format!("Holding keys: {}.", keys.join(", "))
                };
                command_response(
                    EditorCommandResult::succeeded(message, "editor", Vec::new()),
                    None,
                )
            }
            Err(err) => EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Send input failed: {err}"),
            ),
        }
    }

    /// Forward a pointer position + held buttons to the running play session
    /// (the pointer counterpart to SendInput). `buttons` accepts a list of names,
    /// a single name, or nothing (release all). Mirrors `send_input_to_backend`.
    fn send_pointer_to_backend(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let (Some(x), Some(y)) = (request_number(request, "x"), request_number(request, "y"))
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "SendPointer requires numeric 'x' and 'y'.",
            );
        };
        let buttons: Vec<String> = match request.arguments.get("buttons") {
            None => Vec::new(),
            Some(EditorHostValue::List(_)) => {
                match object_list_string_field(&request.arguments, "buttons") {
                    Some(buttons) => buttons,
                    None => {
                        return EditorHostResponse::error(
                            EditorHostErrorKind::InvalidArguments,
                            "SendPointer 'buttons' must be a list of button-name strings (e.g. \"LeftButton\").",
                        )
                    }
                }
            }
            Some(value) => match value.as_str() {
                Some(button) if !button.is_empty() => vec![button.to_string()],
                Some(_) => Vec::new(),
                None => {
                    return EditorHostResponse::error(
                        EditorHostErrorKind::InvalidArguments,
                        "SendPointer 'buttons' must be a string or a list of strings.",
                    )
                }
            },
        };
        let Some(backend) = self.play_backend.as_mut() else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                "No play backend is installed.",
            );
        };
        match backend.send_pointer(x as f32, y as f32, &buttons) {
            Ok(()) => {
                let message = if buttons.is_empty() {
                    format!("Pointer at ({x:.1}, {y:.1}), no buttons.")
                } else {
                    format!(
                        "Pointer at ({x:.1}, {y:.1}), holding: {}.",
                        buttons.join(", ")
                    )
                };
                command_response(
                    EditorCommandResult::succeeded(message, "editor", Vec::new()),
                    None,
                )
            }
            Err(err) => EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Send pointer failed: {err}"),
            ),
        }
    }

    /// Render the current world to an image file (a headless "screenshot") so an
    /// agent can see what it is building. Forwards the current world + an output
    /// path and size to the runtime backend, which renders offscreen and writes
    /// the PNG. Returns the path plus a cheap content summary.
    fn render_frame_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        if self.play_backend.is_none() {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                "No play backend is installed.",
            );
        }
        let Some(path) = request
            .arguments
            .get("path")
            .or_else(|| request.arguments.get("output"))
            .and_then(EditorHostValue::as_str)
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "RenderFrame requires a 'path' string argument (the output image file).",
            );
        };
        let width = request
            .arguments
            .get("width")
            .and_then(EditorHostValue::as_u64)
            .unwrap_or(640)
            .clamp(1, 8192) as u32;
        let height = request
            .arguments
            .get("height")
            .and_then(EditorHostValue::as_u64)
            .unwrap_or(360)
            .clamp(1, 8192) as u32;

        let mut node_file = match self.service.to_node_file() {
            Ok(node_file) => node_file,
            Err(err) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Failed to serialize world document for render: {err}"),
                )
            }
        };
        // If a play session is live, overlay its current transforms onto the
        // authored world so the screenshot shows the *running* game (e.g. a
        // moving player) rather than the static start pose. The authored world
        // supplies the render components (camera, meshes) the play tier may not
        // carry; the live world supplies updated positions, matched by node id.
        if let Some(backend) = self.play_backend.as_ref() {
            if backend.is_active() {
                if let Ok(live) = backend.snapshot() {
                    overlay_live_transforms(&mut node_file, &live);
                }
            }
        }
        let project_root = PathBuf::from(self.service.project_path());
        let output = PathBuf::from(path);
        let backend = self.play_backend.as_mut().expect("backend present");
        match backend.render_frame(&node_file, &project_root, width, height, &output) {
            Ok(frame) => EditorHostResponse::success(Some(render_frame_value(&frame))),
            Err(err) => EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Render failed: {err}"),
            ),
        }
    }

    /// Bake a navmesh from triangle geometry supplied by the agent — the
    /// headless authoring entry point for navigation. Expects flat `vertices`
    /// (x,y,z triples) and triangle `indices` number lists, plus optional agent
    /// and voxel parameters; returns the baked mesh's polygon / vertex counts
    /// and bounds. Requires a runtime backend with navigation support; unlike
    /// the play routes it needs no active play session.
    #[cfg(feature = "editor-package-acacia-render")]
    fn shader_graph_compile_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        use acacia_shader::{ShaderGraph, ShaderNode};

        let Some(EditorHostValue::List(node_values)) = request.arguments.get("nodes") else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "ShaderGraph.Compile requires a 'nodes' list.",
            );
        };
        let node_ref = |fields: &std::collections::BTreeMap<String, EditorHostValue>, key: &str| {
            fields.get(key).and_then(host_number).map(|n| n as u32)
        };
        let mut graph = ShaderGraph::new();
        for value in node_values {
            let EditorHostValue::Object(fields) = value else {
                return EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    "each shader-graph node must be an object.",
                );
            };
            let (Some(id), Some(kind)) = (
                node_ref(fields, "id"),
                fields.get("kind").and_then(EditorHostValue::as_str),
            ) else {
                return EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    "each shader-graph node needs a numeric 'id' and a 'kind'.",
                );
            };
            let invalid = |message: &str| {
                EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    message.to_string(),
                )
            };
            let node = match kind {
                "color" => ShaderNode::Color(match fields.get("value").and_then(host_vec4) {
                    Some(color) => color,
                    None => return invalid("a 'color' node needs a 'value' [r, g, b, a]."),
                }),
                "scalar" => ShaderNode::Scalar(
                    fields.get("value").and_then(host_number).unwrap_or(0.0) as f32,
                ),
                "uv" => ShaderNode::Uv,
                "add" | "multiply" => {
                    let (Some(a), Some(b)) = (node_ref(fields, "a"), node_ref(fields, "b")) else {
                        return invalid("an 'add'/'multiply' node needs node ids 'a' and 'b'.");
                    };
                    if kind == "add" {
                        ShaderNode::Add(a, b)
                    } else {
                        ShaderNode::Multiply(a, b)
                    }
                }
                "mix" => {
                    let (Some(a), Some(b), Some(t)) = (
                        node_ref(fields, "a"),
                        node_ref(fields, "b"),
                        node_ref(fields, "t"),
                    ) else {
                        return invalid("a 'mix' node needs node ids 'a', 'b' and 't'.");
                    };
                    ShaderNode::Mix { a, b, t }
                }
                other => return invalid(&format!("unknown shader-graph node kind '{other}'.")),
            };
            graph.insert(id, node);
        }
        let Some(output) = request
            .arguments
            .get("output")
            .and_then(host_number)
            .map(|n| n as u32)
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "ShaderGraph.Compile requires a numeric 'output' node id.",
            );
        };
        graph.set_output(output);
        match graph.compile_wgsl() {
            Ok(wgsl) => EditorHostResponse::success(Some(EditorHostValue::String(wgsl))),
            Err(err) => EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("shader graph compile failed: {err}"),
            ),
        }
    }

    #[cfg(feature = "editor-package-acacia-render3d")]
    fn lighting_bake_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let probes = match request.arguments.get("probes") {
            Some(EditorHostValue::List(items)) => {
                let mut probes = Vec::with_capacity(items.len());
                for item in items {
                    match host_vec3(item) {
                        Some(probe) => probes.push(probe),
                        None => {
                            return EditorHostResponse::error(
                                EditorHostErrorKind::InvalidArguments,
                                "each 'probes' entry must be a [x, y, z] position.",
                            )
                        }
                    }
                }
                probes
            }
            _ => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    "Lighting.BakeProbes requires a 'probes' list of [x, y, z] positions.",
                )
            }
        };
        let ambient = request
            .arguments
            .get("ambient")
            .and_then(host_vec3)
            .unwrap_or([0.0; 3]);
        let directionals = match parse_bake_directional_lights(request) {
            Ok(lights) => lights,
            Err(response) => return response,
        };
        let points = match parse_bake_point_lights(request) {
            Ok(lights) => lights,
            Err(response) => return response,
        };
        let samples = acacia_light::bake_light_probes(ambient, &directionals, &points, &probes);
        let list = samples
            .into_iter()
            .map(|sample| {
                object([
                    ("position", vec3_value(sample.position)),
                    ("irradiance", vec3_value(sample.irradiance)),
                ])
            })
            .collect::<Vec<_>>();
        EditorHostResponse::success(Some(EditorHostValue::List(list)))
    }

    #[cfg(any(
        feature = "editor-package-acacia-navigation2d",
        feature = "editor-package-acacia-navigation3d"
    ))]
    fn bake_navmesh_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let Some(vertices) = f32_list_arg(request, "vertices") else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "Bake requires a 'vertices' list of numbers (flat x, y, z triples).",
            );
        };
        let Some(indices) = u32_list_arg(request, "indices") else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "Bake requires an 'indices' list of non-negative integers (3 per triangle).",
            );
        };
        let params = crate::play::NavBakeParams {
            cell_size: optional_f32_arg(request, "cellSize"),
            cell_height: optional_f32_arg(request, "cellHeight"),
            agent_radius: optional_f32_arg(request, "agentRadius"),
            agent_height: optional_f32_arg(request, "agentHeight"),
            agent_step_height: optional_f32_arg(request, "agentStepHeight"),
            agent_max_slope_degrees: optional_f32_arg(request, "agentMaxSlopeDegrees"),
            two_sided_surfaces: request
                .arguments
                .get("twoSided")
                .and_then(EditorHostValue::as_bool),
        };
        let Some(backend) = self.play_backend.as_mut() else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                "No play backend is installed.",
            );
        };
        match backend.bake_navmesh(&vertices, &indices, &params) {
            Ok(report) => EditorHostResponse::success(Some(nav_bake_report_value(&report))),
            Err(err) => EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Navmesh bake failed: {err}"),
            ),
        }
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
        SUPPORTED_ROUTES
    }

    pub fn protocol_version() -> &'static str {
        EDITOR_PROTOCOL_VERSION
    }

    pub fn route_schema_version() -> u64 {
        EDITOR_ROUTE_SCHEMA_VERSION
    }

    pub fn dispatch(&mut self, request: EditorHostRequest) -> EditorHostResponse {
        match request.api.as_str() {
            "Acacia.Editor.Headless.Snapshot" => {
                EditorHostResponse::success(Some(snapshot_value(&self.service.snapshot())))
            }
            "Acacia.Editor.Headless.DescribeRoute" => self.describe_route_route(&request),
            "Acacia.Editor.Headless.DescribeRoutes" => {
                let descriptors = SUPPORTED_ROUTES
                    .iter()
                    .filter_map(|route| route_descriptor_value(route))
                    .collect::<Vec<_>>();
                debug_assert!(
                    validate_route_descriptor_contract(&descriptors).is_ok(),
                    "built-in route descriptors violate the route contract"
                );
                EditorHostResponse::success(Some(EditorHostValue::List(descriptors)))
            }
            "Acacia.Editor.EditorApplication.Session" => EditorHostResponse::success(Some(
                session_value(&self.service.snapshot(), &self.play_mode_state),
            )),
            "Acacia.Editor.EditorApplication.PlayModeState" => {
                EditorHostResponse::success(Some(self.play_mode_state.clone().into()))
            }
            "Acacia.Editor.EditorApplication.EnterPlayMode" => {
                if self.console_clear_on_play {
                    let _ = self.service.clear_console();
                }
                if self.play_backend.is_some() {
                    self.enter_play_with_backend()
                } else {
                    self.play_mode_state = "Playing".to_string();
                    command_response(
                        EditorCommandResult::succeeded(
                            "Entered play mode.",
                            "editor",
                            vec![crate::service::EditorRefreshHint::Project],
                        ),
                        None,
                    )
                }
            }
            "Acacia.Editor.EditorApplication.PausePlayMode" => {
                self.play_mode_state = "Paused".to_string();
                command_response(
                    EditorCommandResult::succeeded(
                        "Paused play mode.",
                        "editor",
                        vec![crate::service::EditorRefreshHint::Project],
                    ),
                    None,
                )
            }
            "Acacia.Editor.EditorApplication.StepFrame" => {
                if self.play_backend.is_some() {
                    let frames = request
                        .arguments
                        .get("frames")
                        .and_then(EditorHostValue::as_u64)
                        .unwrap_or(1)
                        .max(1) as u32;
                    self.step_play_with_backend(frames)
                } else {
                    if self.play_mode_state == "Edit" {
                        self.play_mode_state = "Paused".to_string();
                    }
                    command_response(
                        EditorCommandResult::succeeded(
                            "Stepped one editor frame.",
                            "editor",
                            vec![crate::service::EditorRefreshHint::Project],
                        ),
                        None,
                    )
                }
            }
            "Acacia.Editor.EditorApplication.ExitPlayMode" => {
                let exit_err = self
                    .play_backend
                    .as_mut()
                    .and_then(|backend| backend.exit().err());
                if let Some(err) = exit_err {
                    EditorHostResponse::error(
                        EditorHostErrorKind::State,
                        format!("Exit play failed: {err}"),
                    )
                } else {
                    self.play_mode_state = "Edit".to_string();
                    command_response(
                        EditorCommandResult::succeeded(
                            "Exited play mode.",
                            "editor",
                            vec![crate::service::EditorRefreshHint::Project],
                        ),
                        None,
                    )
                }
            }
            "Acacia.Editor.EditorApplication.PlayStateSnapshot" => self.play_state_snapshot(),
            "Acacia.Editor.EditorApplication.SendCommand" => self.send_command_to_backend(&request),
            "Acacia.Editor.EditorApplication.SendInput" => self.send_input_to_backend(&request),
            "Acacia.Editor.EditorApplication.SendPointer" => self.send_pointer_to_backend(&request),
            "Acacia.Editor.EditorApplication.RenderFrame" => self.render_frame_route(&request),
            #[cfg(any(
                feature = "editor-package-acacia-navigation2d",
                feature = "editor-package-acacia-navigation3d"
            ))]
            "Acacia.Editor.Authoring.Navigation.Bake" => self.bake_navmesh_route(&request),
            #[cfg(feature = "editor-package-acacia-render3d")]
            "Acacia.Editor.Authoring.Lighting.BakeProbes" => self.lighting_bake_route(&request),
            #[cfg(feature = "editor-package-acacia-render")]
            "Acacia.Editor.Authoring.ShaderGraph.Compile" => {
                self.shader_graph_compile_route(&request)
            }
            "Acacia.Editor.EditorApplication.SaveCurrentWorld"
            | "Acacia.Editor.EditorApplication.SaveAll" => {
                command_response(self.service.save_world(), None)
            }
            "Acacia.Editor.World.WorldDocument.Current" => EditorHostResponse::success(Some(
                self.current_world_document_value()
                    .unwrap_or(EditorHostValue::Null),
            )),
            "Acacia.Editor.World.WorldDocument.New" => self.world_new_route(&request),
            "Acacia.Editor.World.WorldDocument.Open" => self.world_open_route(&request),
            "Acacia.Editor.World.WorldDocument.Save" => self.world_save_route(&request),
            "Acacia.Editor.World.WorldDocument.SaveAs" => self.world_save_as_route(&request),
            "Acacia.Editor.World.WorldDocument.Close" => self.world_close_route(&request),
            "Acacia.Editor.World.WorldDocument.Path" => self.world_document_path_route(&request),
            "Acacia.Editor.World.WorldDocument.Name" => self.world_document_name_route(&request),
            "Acacia.Editor.World.WorldDocument.IsDirty" => {
                self.world_document_is_dirty_route(&request)
            }
            "Acacia.Editor.World.WorldDocument.Roots" => self.world_document_roots_route(&request),
            "Acacia.Editor.EditorApplication.RepaintAll" => command_response(
                EditorCommandResult::no_op("Repaint requested.", "editor", Vec::new()),
                None,
            ),
            "Acacia.Editor.Build.BuildScripts" => {
                command_response(self.build_scripts_route(), None)
            }
            "Acacia.Editor.Scripting.ScriptReloadState" => self.scripting_reload_state_route(),
            "Acacia.Editor.Scripting.SetScriptChangePolicy" => {
                self.set_script_change_policy_route(&request)
            }
            "Acacia.Editor.Scripting.ReloadScripts" => self.reload_scripts_route(),
            "Acacia.Editor.Scripting.LockScriptReload" => self.lock_script_reload_route(),
            "Acacia.Editor.Scripting.UnlockScriptReload" => self.unlock_script_reload_route(),
            "Acacia.Editor.Build.BuildPlayer" => self.build_player_route(&request),
            "Acacia.Editor.Build.CreateScript" => self.build_create_script_route(&request),
            "Acacia.Editor.Packages.EnginePackages.GetPackages" => self.get_engine_packages_route(),
            "Acacia.Editor.Packages.EnginePackages.SetEnabled" => {
                self.set_engine_packages_route(&request)
            }
            "Acacia.Editor.Launcher.Launcher.RecentProjects" => {
                EditorHostResponse::success(Some(EditorHostValue::List(
                    self.launcher
                        .recent_projects()
                        .into_iter()
                        .map(launcher_project_info_value)
                        .collect(),
                )))
            }
            "Acacia.Editor.Launcher.Launcher.Settings" => {
                EditorHostResponse::success(Some(launcher_settings_value()))
            }
            "Acacia.Editor.Launcher.Launcher.ValidateProjectPath" => {
                self.validate_project_path_route(&request)
            }
            "Acacia.Editor.Launcher.Launcher.OpenProject" => self.open_project_route(&request),
            "Acacia.Editor.Launcher.Launcher.CreateProject" => self.create_project_route(&request),
            "Acacia.Editor.Launcher.Launcher.RegisterExistingProject" => {
                self.register_existing_project_route(&request)
            }
            "Acacia.Editor.Launcher.Launcher.RemoveRecentProject" => {
                self.remove_recent_project_route(&request)
            }
            "Acacia.Editor.Assets.EditorAssets.Import" => self.import_asset_route(&request),
            #[cfg(feature = "editor-package-acacia-render3d")]
            "Acacia.Editor.Assets.EditorAssets.CreatePrimitiveMesh" => {
                self.assets_create_primitive_route(&request)
            }
            #[cfg(feature = "editor-package-acacia-render")]
            "Acacia.Editor.Assets.EditorAssets.CreateMaterial" => {
                self.assets_create_material_route(&request)
            }
            "Acacia.Editor.Assets.EditorAssets.CreateDataAsset" => {
                self.assets_create_data_asset_route(&request)
            }
            #[cfg(feature = "editor-package-acacia-ui")]
            "Acacia.Editor.Assets.EditorAssets.CreateUIDocument" => {
                self.assets_create_ui_document_route(&request)
            }
            #[cfg(feature = "editor-package-acacia-animation")]
            "Acacia.Editor.Assets.EditorAssets.CreateAnimationClip" => {
                self.assets_create_animation_clip_route(&request)
            }
            #[cfg(feature = "editor-package-acacia-timeline")]
            "Acacia.Editor.Assets.EditorAssets.CreateTimeline" => {
                self.assets_create_timeline_route(&request)
            }
            "Acacia.Editor.Assets.AssetImporterRegistry.GetImporters" => {
                let project_path = self.service.project_path();
                if project_path.is_empty() {
                    return EditorHostResponse::error(
                        EditorHostErrorKind::State,
                        "No project is open.",
                    );
                }
                let manifest = match ProjectManifest::load(std::path::Path::new(project_path)) {
                    Ok(manifest) => manifest,
                    Err(err) => {
                        return EditorHostResponse::error(
                            EditorHostErrorKind::Project,
                            err.to_string(),
                        )
                    }
                };
                let packages = match manifest.resolve_engine_packages() {
                    Ok(packages) => packages,
                    Err(err) => {
                        return EditorHostResponse::error(
                            EditorHostErrorKind::Project,
                            err.to_string(),
                        )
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
            "Acacia.Editor.Assets.ManagedAssetImporter.Commit" => {
                self.commit_managed_import_route(&request)
            }
            "Acacia.Editor.Assets.EditorAssets.Refresh" => self.refresh_assets_route(&request),
            "Acacia.Editor.Assets.EditorAssets.GetFolders" => self.asset_folders_route(&request),
            "Acacia.Editor.Assets.EditorAssets.GetAssets" => self.assets_in_folder_route(&request),
            "Acacia.Editor.Assets.EditorAssets.GetAsset" => self.asset_by_id_route(&request),
            "Acacia.Editor.Assets.EditorAssets.GetAssetAtPath" => {
                self.asset_at_path_route(&request)
            }
            "Acacia.Editor.Assets.EditorAssets.GetPath" => self.asset_path_route(&request),
            "Acacia.Editor.Assets.EditorAssets.Search" => self.search_assets_route(&request),
            "Acacia.Editor.Assets.EditorAssets.GetPreview" => self.asset_preview_route(&request),
            "Acacia.Editor.Assets.EditorAssets.GetDependencies" => {
                self.asset_dependencies_route(&request)
            }
            "Acacia.Editor.Assets.EditorAssets.Reimport" => self.reimport_asset_route(&request),
            "Acacia.Editor.Assets.EditorAssets.Rename" => self.rename_asset_route(&request),
            "Acacia.Editor.Assets.EditorAssets.Move" => self.move_asset_route(&request),
            "Acacia.Editor.Assets.EditorAssets.Delete" => self.delete_asset_route(&request),
            "Acacia.Editor.Assets.EditorAssets.CreateFolder" => {
                self.create_asset_folder_route(&request)
            }
            "Acacia.Editor.Assets.EditorAssets.DeleteFolder" => {
                self.delete_asset_folder_route(&request)
            }
            "Acacia.Editor.Assets.EditorAssets.GetLabels" => self.asset_labels_route(&request),
            "Acacia.Editor.Assets.EditorAssets.SetLabels" => self.set_asset_labels_route(&request),
            "Acacia.Editor.Assets.EditorAssets.SetField" => self.set_asset_field_route(&request),
            "Acacia.Editor.Assets.NodeAssets.SetNodeField" => {
                self.set_node_asset_node_field_route(&request)
            }
            "Acacia.Editor.Assets.CssAssets.SetStylesheetField" => {
                self.set_css_stylesheet_field_route(&request)
            }
            #[cfg(feature = "editor-package-acacia-ui")]
            "Acacia.Editor.UI.UIDocuments.SetElementField" => {
                self.set_ui_document_element_field_route(&request)
            }
            #[cfg(feature = "editor-package-acacia-ui")]
            "Acacia.Editor.UI.UIDocuments.SetStylesheetField" => {
                self.set_ui_document_stylesheet_field_route(&request)
            }
            #[cfg(feature = "editor-package-acacia-ui")]
            "Acacia.Editor.UI.UIDocuments.SetStyleProperty" => {
                self.set_ui_document_style_property_route(&request)
            }
            #[cfg(feature = "editor-package-acacia-ui")]
            "Acacia.Editor.UI.UIDocuments.InsertElementTemplate" => {
                self.insert_ui_document_element_template_route(&request)
            }
            #[cfg(feature = "editor-package-acacia-ui")]
            "Acacia.Editor.UI.UIDocuments.PrepareAuthoringIds" => {
                self.prepare_ui_document_authoring_ids_route(&request)
            }
            "Acacia.Editor.Assets.EditorAssets.StartAssetEditing"
            | "Acacia.Editor.Assets.EditorAssets.StopAssetEditing" => command_response(
                EditorCommandResult::no_op(
                    "Asset editing batch boundary recorded.",
                    "assets",
                    Vec::new(),
                ),
                None,
            ),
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
            "Acacia.Editor.World.Selection.Nodes" => {
                // The full multi-selection set (the active node is its primary).
                let selected = self.service.snapshot().selected_node_ids;
                EditorHostResponse::success(Some(EditorHostValue::List(
                    selected.into_iter().map(EditorHostValue::String).collect(),
                )))
            }
            "Acacia.Editor.World.Selection.Active" => {
                let selected = self.service.snapshot().selected_node_id;
                EditorHostResponse::success(Some(if selected.is_empty() {
                    EditorHostValue::Null
                } else {
                    selected.into()
                }))
            }
            "Acacia.Editor.World.Selection.Set" => self.set_selection_route(&request),
            "Acacia.Editor.World.Selection.Clear" => {
                command_response(self.service.clear_selection(), None)
            }
            "Acacia.Editor.World.WorldNodes.GetRootNodes" => {
                let snapshot = self.service.snapshot();
                let roots = snapshot
                    .nodes
                    .iter()
                    .filter(|node| node.parent_id.is_none())
                    .cloned()
                    .map(|node| world_node_value_with_children(&snapshot, node))
                    .collect::<Vec<_>>();
                EditorHostResponse::success(Some(EditorHostValue::List(roots)))
            }
            "Acacia.Editor.World.WorldNodes.GetChildren" => self.world_children_route(&request),
            "Acacia.Editor.World.WorldNodes.GetNode" => self.world_node_route(&request),
            "Acacia.Editor.World.WorldNodes.Rename" => self.rename_world_node_route(&request),
            "Acacia.Editor.World.WorldNodes.CreateNode" => self.create_world_node_route(&request),
            "Acacia.Editor.World.WorldNodes.Duplicate" => {
                self.world_node_command_route(&request, WorldNodeCommand::Duplicate)
            }
            "Acacia.Editor.World.WorldNodes.Delete" => {
                self.world_node_command_route(&request, WorldNodeCommand::Delete)
            }
            "Acacia.Editor.World.WorldNodes.Reparent" => self.reparent_node_route(&request),
            "Acacia.Editor.World.WorldNodes.Reorder" => self.reorder_node_route(&request),
            "Acacia.Editor.World.WorldNodes.SetEnabled" => self.set_node_active_route(&request),
            "Acacia.Editor.World.WorldNodes.GetTransform2D" => {
                self.node_transform_2d_route(&request)
            }
            "Acacia.Editor.World.WorldNodes.SetTransform2D" => {
                self.set_node_transform_2d_route(&request)
            }
            "Acacia.Editor.World.WorldNodes.GetTransform3D" => {
                self.node_transform_3d_route(&request)
            }
            "Acacia.Editor.World.WorldNodes.SetTransform3D" => {
                self.set_node_transform_3d_route(&request)
            }
            "Acacia.Editor.World.WorldNodes.FindByName" => {
                let name = match string_arg(&request, "name") {
                    Ok(name) => name,
                    Err(response) => return response,
                };
                let value = self
                    .service
                    .snapshot()
                    .nodes
                    .into_iter()
                    .find(|node| node.name == name)
                    .map(|node| node.id.into())
                    .unwrap_or(EditorHostValue::Null);
                EditorHostResponse::success(Some(value))
            }
            "Acacia.Editor.Inspection.Inspector.Inspect" => self.inspector_inspect_route(&request),
            "Acacia.Editor.Inspection.Inspector.GetComponentSchemas" => {
                self.inspector_component_schemas_route(&request)
            }
            "Acacia.Editor.Inspection.Inspector.GetAttachableComponents" => {
                self.inspector_attachable_components_route(&request)
            }
            "Acacia.Editor.Inspection.Inspector.AttachComponent" => {
                self.inspector_attach_component_route(&request)
            }
            "Acacia.Editor.Inspection.Inspector.RemoveComponent" => {
                self.inspector_remove_component_route(&request)
            }
            "Acacia.Editor.Inspection.Inspector.GetAttachableScripts" => {
                self.inspector_attachable_scripts_route(&request)
            }
            "Acacia.Editor.Inspection.Inspector.AttachScript" => {
                self.inspector_attach_script_route(&request)
            }
            "Acacia.Editor.Inspection.Inspector.DetachScript" => {
                self.inspector_detach_script_route(&request)
            }
            "Acacia.Editor.Inspection.Inspector.SetScriptEnabled" => {
                self.inspector_set_script_enabled_route(&request)
            }
            "Acacia.Editor.Inspection.Inspector.GetValue" => {
                self.inspector_get_value_route(&request)
            }
            "Acacia.Editor.Inspection.Inspector.SetValue" => {
                self.inspector_set_value_route(&request)
            }
            "Acacia.Editor.Inspection.Inspector.ArrayEdit" => {
                self.inspector_array_edit_route(&request)
            }
            "Acacia.Editor.Inspection.Inspector.ResetComponent" => {
                self.inspector_reset_component_route(&request)
            }
            "Acacia.Editor.Inspection.Inspector.RevertProperty" => {
                self.inspector_revert_property_route(&request)
            }
            "Acacia.Editor.Inspection.Inspector.RevertAll" => {
                self.inspector_revert_all_route(&request)
            }
            "Acacia.Editor.World.NodeAssets.Instantiate" => {
                self.node_asset_instantiate_route(&request)
            }
            "Acacia.Editor.World.NodeAssets.CreateNodeAsset" => {
                self.node_asset_create_route(&request)
            }
            "Acacia.Editor.Inspection.InspectorEditorRegistry.Register" => {
                self.register_inspector_editor_route(&request)
            }
            "Acacia.Editor.Inspection.InspectorEditorRegistry.GetRegisteredEditors" => {
                self.registered_inspector_editors_route()
            }
            "Acacia.Editor.World.WorldInspector.SetComponentField" => {
                self.set_component_field_route(&request)
            }
            "Acacia.Editor.World.WorldInspector.SetScriptField" => {
                self.set_script_field_route(&request)
            }
            "Acacia.Editor.Diagnostics.EditorConsole.GetEntries" => {
                self.console_entries_route(&request)
            }
            "Acacia.Editor.Diagnostics.EditorConsole.Clear" => {
                command_response(self.service.clear_console(), None)
            }
            "Acacia.Editor.Diagnostics.EditorConsole.SetErrorPauseEnabled" => {
                self.console_error_pause_enabled = match bool_arg(&request, "enabled") {
                    Ok(value) => value,
                    Err(response) => return response,
                };
                command_response(
                    EditorCommandResult::succeeded(
                        "Console error-pause state updated.",
                        "console",
                        vec![crate::service::EditorRefreshHint::Console],
                    ),
                    None,
                )
            }
            "Acacia.Editor.Diagnostics.EditorConsole.SetCollapseEnabled" => {
                self.console_collapse_enabled = match bool_arg(&request, "enabled") {
                    Ok(value) => value,
                    Err(response) => return response,
                };
                command_response(
                    EditorCommandResult::succeeded(
                        "Console collapse state updated.",
                        "console",
                        vec![crate::service::EditorRefreshHint::Console],
                    ),
                    None,
                )
            }
            "Acacia.Editor.Diagnostics.EditorConsole.SetClearOnPlay" => {
                self.console_clear_on_play = match bool_arg(&request, "enabled") {
                    Ok(value) => value,
                    Err(response) => return response,
                };
                command_response(
                    EditorCommandResult::succeeded(
                        "Console clear-on-play state updated.",
                        "console",
                        vec![crate::service::EditorRefreshHint::Console],
                    ),
                    None,
                )
            }
            "Acacia.Editor.Diagnostics.EditorConsole.Execute" => {
                self.execute_console_command_route(&request)
            }
            "Acacia.Editor.Diagnostics.EditorConsole.GetCommands" => {
                EditorHostResponse::success(Some(EditorHostValue::List(vec![
                    console_command_value(
                        "help",
                        "Help",
                        "List available editor console commands.",
                        "help",
                    ),
                    console_command_value(
                        "clear",
                        "Clear",
                        "Clear editor console entries.",
                        "clear",
                    ),
                ])))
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
                if let Err(err) = self.refresh_component_manifest_for_project(&PathBuf::from(&path))
                {
                    return EditorHostResponse::error(
                        EditorHostErrorKind::State,
                        format!("Open project failed to resolve component manifest: {err}"),
                    );
                }
                EditorHostResponse::success(
                    launcher_result.project.map(launcher_project_info_value),
                )
            }
            Err(err) => project_error_response("Open project failed", err),
        }
    }

    fn create_project_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let path = match string_arg(request, "path").or_else(|_| project_path_from_options(request))
        {
            Ok(path) => path,
            Err(response) => return response,
        };
        let template = match optional_string_arg(request, "template").as_deref() {
            Some("2d") | Some("2D") | Some("game2d") | Some("Game2D") => {
                crate::project::ProjectTemplate::Game2D
            }
            _ => crate::project::ProjectTemplate::Default,
        };
        let launcher_result = match self.launcher.create_project(&path, template) {
            Ok(result) => result,
            Err(err) => return launcher_error_response("Create project failed", err),
        };
        match EditorService::open_project(&path) {
            Ok((service, _)) => {
                self.service = service;
                if let Err(err) = self.refresh_component_manifest_for_project(&PathBuf::from(&path))
                {
                    return EditorHostResponse::error(
                        EditorHostErrorKind::State,
                        format!("Create project failed to resolve component manifest: {err}"),
                    );
                }
                EditorHostResponse::success(Some(launcher_project_result_value(launcher_result)))
            }
            Err(err) => project_error_response("Create project failed", err),
        }
    }

    fn get_engine_packages_route(&mut self) -> EditorHostResponse {
        let project_root = PathBuf::from(self.service.project_path());
        if project_root.as_os_str().is_empty() {
            return EditorHostResponse::error(EditorHostErrorKind::State, "No project is open.");
        }
        let manifest = match ProjectManifest::load(&project_root) {
            Ok(manifest) => manifest,
            Err(err) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Failed to load project manifest: {err}"),
                );
            }
        };
        let packages = match manifest.resolve_engine_packages() {
            Ok(packages) => packages,
            Err(err) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Failed to resolve engine packages: {err}"),
                );
            }
        };

        let requested = packages
            .requested()
            .iter()
            .cloned()
            .map(EditorHostValue::String)
            .collect::<Vec<_>>();
        let enabled = packages
            .enabled()
            .iter()
            .cloned()
            .map(EditorHostValue::String)
            .collect::<Vec<_>>();
        let package_values = catalog()
            .iter()
            .filter(|package| package.domain != EnginePackageDomain::Editor)
            .map(|package| {
                object([
                    ("id", package.id.to_string().into()),
                    ("displayName", package.display_name.to_string().into()),
                    ("description", package.description.to_string().into()),
                    (
                        "required",
                        (package.kind == EnginePackageKind::Required).into(),
                    ),
                    (
                        "requested",
                        packages
                            .requested()
                            .iter()
                            .any(|id| id == package.id)
                            .into(),
                    ),
                    ("enabled", packages.contains(package.id).into()),
                    (
                        "requires",
                        EditorHostValue::List(
                            package
                                .requires
                                .iter()
                                .map(|id| (*id).to_string().into())
                                .collect(),
                        ),
                    ),
                ])
            })
            .collect::<Vec<_>>();

        EditorHostResponse::success(Some(object([
            ("requested", EditorHostValue::List(requested)),
            ("enabled", EditorHostValue::List(enabled)),
            ("packages", EditorHostValue::List(package_values)),
        ])))
    }

    fn set_engine_packages_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let requested = match list_string_arg(request, "enabled") {
            Ok(requested) => requested,
            Err(response) => return response,
        };
        let resolved = match resolve_engine_packages(requested.iter().map(String::as_str)) {
            Ok(resolved) => resolved,
            Err(err) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    err.to_string(),
                );
            }
        };
        let project_root = PathBuf::from(self.service.project_path());
        if project_root.as_os_str().is_empty() {
            return EditorHostResponse::error(EditorHostErrorKind::State, "No project is open.");
        }
        if let Err(err) = ProjectManifest::load(&project_root) {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Failed to load project manifest: {err}"),
            );
        }
        if let Err(err) = write_engine_packages(&project_root, resolved.requested()) {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Failed to write engine packages: {err}"),
            );
        }
        if let Err(err) = self.refresh_component_manifest_for_project(&project_root) {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Failed to refresh component manifest: {err}"),
            );
        }
        EditorHostResponse::success(Some(object([
            (
                "requested",
                EditorHostValue::List(
                    resolved
                        .requested()
                        .iter()
                        .cloned()
                        .map(EditorHostValue::String)
                        .collect(),
                ),
            ),
            (
                "enabled",
                EditorHostValue::List(
                    resolved
                        .enabled()
                        .iter()
                        .cloned()
                        .map(EditorHostValue::String)
                        .collect(),
                ),
            ),
        ])))
    }

    fn validate_project_path_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        let status = self.launcher.validate_project_path(&path);
        let (name, version) = ProjectManifest::load(&PathBuf::from(&path))
            .map(|manifest| (manifest.project.name, manifest.engine.version))
            .unwrap_or_else(|_| (String::new(), String::new()));
        EditorHostResponse::success(Some(launcher_project_status_value(status, name, version)))
    }

    fn register_existing_project_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        match self.launcher.register_existing_project(&path) {
            Ok(result) => {
                EditorHostResponse::success(result.project.map(launcher_project_info_value))
            }
            Err(err) => launcher_error_response("Register project failed", err),
        }
    }

    fn remove_recent_project_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        match self.launcher.remove_recent_project(&path) {
            Ok(_) => EditorHostResponse::success(None),
            Err(err) => launcher_error_response("Remove recent project failed", err),
        }
    }

    fn describe_route_route(&self, request: &EditorHostRequest) -> EditorHostResponse {
        let route = match string_arg(request, "route") {
            Ok(route) => route,
            Err(response) => return response,
        };
        match route_descriptor_value(&route) {
            Some(descriptor) => EditorHostResponse::success(Some(descriptor)),
            None => EditorHostResponse::error(
                EditorHostErrorKind::MissingRoute,
                format!("The editor host has no route descriptor for '{route}'."),
            ),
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

    fn rename_world_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        self.service.select_node(&node_id);
        command_response(self.service.rename_selected_node(&name), None)
    }

    fn create_world_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let Some(options) = request.arguments.get("options").and_then(object_field) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires options.dimension: expected 'general', '2d', or '3d'.",
                    request.api
                ),
            );
        };
        let name = object_string_field(options, "name");
        let parent = object_string_field(options, "parent");
        let transform_fields = options.get("transform").and_then(object_field);
        let transform = if transform_fields.is_some() {
            let position = match vec3_arg(request, transform_fields, "position") {
                Ok(value) => value,
                Err(response) => return response,
            };
            let rotation = match quat_arg(request, transform_fields, "rotation") {
                Ok(value) => value,
                Err(response) => return response,
            };
            let scale = match vec3_arg(request, transform_fields, "scale") {
                Ok(value) => value,
                Err(response) => return response,
            };
            Some((position, rotation, scale))
        } else {
            None
        };
        // `dimension` is required and pins the new node's kind using the same
        // wire vocabulary as the file format ("general" | "2d" | "3d"). An
        // omitted or unrecognized value is a clean argument error.
        let dimension = match object_string_field(options, "dimension") {
            Some(key) => match NodeDimension::from_serialized_key(&key) {
                Some(dimension) => dimension,
                None => {
                    return EditorHostResponse::error(
                        EditorHostErrorKind::InvalidArguments,
                        format!(
                            "Route '{}' received an unknown dimension '{key}'; \
                             expected 'general', '2d', or '3d'.",
                            request.api
                        ),
                    );
                }
            },
            None => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    format!(
                        "Route '{}' requires options.dimension: expected 'general', '2d', or '3d'.",
                        request.api
                    ),
                );
            }
        };
        // The protocol is deterministic: an omitted (or null) `parent` always
        // creates at the top level of the open node file, never under the current
        // editor selection. Only a non-empty id nests the new node. (The in-process
        // GUI shell keeps its create-under-selection behavior by calling the
        // service directly with `NewNodeParent::SelectionOrTopLevel`.)
        let parent = match parent.as_deref() {
            Some(parent_id) if !parent_id.is_empty() => NewNodeParent::Under(parent_id),
            _ => NewNodeParent::TopLevel,
        };
        let (result, node_id) =
            self.service
                .create_node_with_options(name.as_deref(), parent, transform, dimension);
        command_response(result, node_id.map(EditorHostValue::String))
    }

    fn world_node_command_route(
        &mut self,
        request: &EditorHostRequest,
        command: WorldNodeCommand,
    ) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        self.service.select_node(&node_id);
        let result = match command {
            WorldNodeCommand::Duplicate => self.service.duplicate_selected_node(),
            WorldNodeCommand::Delete => self.service.delete_selected_node(),
        };
        let value = (matches!(command, WorldNodeCommand::Duplicate)
            && result.status != EditorCommandStatus::Failed)
            .then(|| self.service.snapshot().selected_node_id)
            .filter(|id| !id.is_empty())
            .map(EditorHostValue::String);
        command_response(result, value)
    }

    fn reparent_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let child_id = match string_arg(request, "node") {
            Ok(child_id) => child_id,
            Err(response) => return response,
        };
        let new_parent_id = optional_string_arg(request, "newParent");
        command_response(
            self.service
                .reparent_node(&child_id, new_parent_id.as_deref()),
            None,
        )
    }

    fn reorder_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let sibling_index = match i32_arg(request, "siblingIndex") {
            Ok(sibling_index) => sibling_index,
            Err(response) => return response,
        };
        command_response(self.service.reorder_node(&node_id, sibling_index), None)
    }

    fn world_children_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let snapshot = self.service.snapshot();
        if !snapshot.nodes.iter().any(|node| node.id == node_id) {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Node '{node_id}' was not found."),
            );
        }
        let children = snapshot
            .nodes
            .iter()
            .filter(|node| node.parent_id.as_deref() == Some(node_id.as_str()))
            .cloned()
            .map(|node| world_node_value_with_children(&snapshot, node))
            .collect();
        EditorHostResponse::success(Some(EditorHostValue::List(children)))
    }

    fn world_node_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let snapshot = self.service.snapshot();
        let Some(node) = snapshot
            .nodes
            .iter()
            .find(|node| node.id == node_id)
            .cloned()
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Node '{node_id}' was not found."),
            );
        };
        EditorHostResponse::success(Some(world_node_value_with_children(&snapshot, node)))
    }

    fn node_transform_2d_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let Some(node) = self
            .service
            .snapshot()
            .nodes
            .into_iter()
            .find(|node| node.id == node_id)
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Node '{node_id}' was not found."),
            );
        };
        if node.dimension != NodeDimension::D2 {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                match node.dimension {
                    NodeDimension::General => {
                        "a general node has no transform of any kind".to_string()
                    }
                    NodeDimension::D3 => "3D nodes must be read through GetTransform3D".to_string(),
                    NodeDimension::D2 => unreachable!(),
                },
            );
        }
        let transform = node.transform_2d.clone().unwrap_or_default();
        EditorHostResponse::success(Some(transform_2d_value(&transform)))
    }

    fn node_transform_3d_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let Some(node) = self
            .service
            .snapshot()
            .nodes
            .into_iter()
            .find(|node| node.id == node_id)
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Node '{node_id}' was not found."),
            );
        };
        if node.dimension != NodeDimension::D3 {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                match node.dimension {
                    NodeDimension::General => {
                        "a general node has no transform of any kind".to_string()
                    }
                    NodeDimension::D2 => "2D nodes must be read through GetTransform2D".to_string(),
                    NodeDimension::D3 => unreachable!(),
                },
            );
        }
        let Some((position, rotation, scale)) = node.transform_3d_shape() else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                "3D node did not expose a 3D transform".to_string(),
            );
        };
        EditorHostResponse::success(Some(transform_value(position, rotation, scale)))
    }

    fn set_node_transform_2d_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let Some(transform) = request.arguments.get("transform").and_then(object_field) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires object argument 'transform'.",
                    request.api
                ),
            );
        };
        let position = match vec2_arg(request, Some(transform), "position") {
            Ok(value) => value,
            Err(response) => return response,
        };
        let rotation = match f32_arg(request, Some(transform), "rotation") {
            Ok(value) => value,
            Err(response) => return response,
        };
        let scale = match vec2_arg(request, Some(transform), "scale") {
            Ok(value) => value,
            Err(response) => return response,
        };
        command_response(
            self.service
                .set_node_transform_2d(&node_id, position, rotation, scale),
            None,
        )
    }

    fn set_node_transform_3d_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let Some(transform) = request.arguments.get("transform").and_then(object_field) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!(
                    "Route '{}' requires object argument 'transform'.",
                    request.api
                ),
            );
        };
        let position = match vec3_arg(request, Some(transform), "position") {
            Ok(value) => value,
            Err(response) => return response,
        };
        let rotation = match quat_arg(request, Some(transform), "rotation") {
            Ok(value) => value,
            Err(response) => return response,
        };
        let scale = match vec3_arg(request, Some(transform), "scale") {
            Ok(value) => value,
            Err(response) => return response,
        };
        command_response(
            self.service
                .set_node_transform_3d(&node_id, position, rotation, scale),
            None,
        )
    }

    fn set_node_active_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let enabled = match bool_arg(request, "enabled") {
            Ok(enabled) => enabled,
            Err(response) => return response,
        };
        command_response(self.service.set_node_active(&node_id, enabled), None)
    }

    fn world_new_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let path = optional_string_arg(request, "path");
        let result = self.service.new_world(path);
        let value = if result.status != EditorCommandStatus::Failed && request.expects_result {
            self.current_world_document_value()
        } else {
            None
        };
        command_response(result, value)
    }

    fn world_open_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        let result = self.service.open_world(&path);
        let value = if result.status != EditorCommandStatus::Failed && request.expects_result {
            self.current_world_document_value()
        } else {
            None
        };
        command_response(result, value)
    }

    fn world_save_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        if let Err(response) = self.validate_world_document_id_arg(request) {
            return response;
        }
        command_response(self.service.save_world(), None)
    }

    fn world_save_as_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        if let Err(response) = self.validate_world_document_id_arg(request) {
            return response;
        }
        let path = match string_arg(request, "path") {
            Ok(path) => path,
            Err(response) => return response,
        };
        command_response(self.service.save_world_as(&path), None)
    }

    fn world_close_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        if let Err(response) = self.validate_world_document_id_arg(request) {
            return response;
        }
        command_response(self.service.close_world_document(), None)
    }

    fn world_document_path_route(&self, request: &EditorHostRequest) -> EditorHostResponse {
        if let Err(response) = self.validate_world_document_id_arg(request) {
            return response;
        }
        let Some(path) = self.service.world_document_path() else {
            return no_world_document_response();
        };
        EditorHostResponse::success(Some(path.to_string().into()))
    }

    fn world_document_name_route(&self, request: &EditorHostRequest) -> EditorHostResponse {
        if let Err(response) = self.validate_world_document_id_arg(request) {
            return response;
        }
        let Some(name) = self.service.world_document_name() else {
            return no_world_document_response();
        };
        EditorHostResponse::success(Some(name.to_string().into()))
    }

    fn world_document_is_dirty_route(&self, request: &EditorHostRequest) -> EditorHostResponse {
        if let Err(response) = self.validate_world_document_id_arg(request) {
            return response;
        }
        EditorHostResponse::success(Some(self.service.snapshot().is_world_dirty.into()))
    }

    fn world_document_roots_route(&self, request: &EditorHostRequest) -> EditorHostResponse {
        if let Err(response) = self.validate_world_document_id_arg(request) {
            return response;
        }
        let roots = self
            .service
            .snapshot()
            .nodes
            .into_iter()
            .filter(|node| node.parent_id.is_none())
            .map(|node| EditorHostValue::String(node.id))
            .collect();
        EditorHostResponse::success(Some(EditorHostValue::List(roots)))
    }

    fn current_world_document_value(&self) -> Option<EditorHostValue> {
        let id = self.service.world_document_id()?.to_string();
        let path = self.service.world_document_path()?.to_string();
        let name = self.service.world_document_name()?.to_string();
        Some(object([
            ("id", id.into()),
            ("path", path.into()),
            ("name", name.into()),
        ]))
    }

    fn validate_world_document_id_arg(
        &self,
        request: &EditorHostRequest,
    ) -> Result<(), EditorHostResponse> {
        let id = string_arg(request, "id")?;
        let Some(current_id) = self.service.world_document_id() else {
            return Err(no_world_document_response());
        };
        if id == current_id {
            Ok(())
        } else {
            Err(EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("World document '{id}' is not the active world document '{current_id}'."),
            ))
        }
    }

    fn set_selection_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let nodes: Vec<String> = match request.arguments.get("nodes") {
            Some(EditorHostValue::List(values)) => values
                .iter()
                .filter_map(EditorHostValue::as_str)
                .map(str::to_string)
                .filter(|id| !id.is_empty())
                .collect(),
            _ => optional_string_arg(request, "node")
                .filter(|id| !id.is_empty())
                .into_iter()
                .collect(),
        };
        match nodes.as_slice() {
            [] => EditorHostResponse::success(None),
            [one] => command_response(self.service.select_node(one), None),
            many => command_response(self.service.select_nodes(many), None),
        }
    }

    fn console_entries_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let filter = request.arguments.get("filter").and_then(object_field);
        let minimum_level = filter
            .and_then(|fields| object_string_field(fields, "minimumLevel"))
            .and_then(|value| console_level_rank(&value));
        let search = filter
            .and_then(|fields| object_string_field(fields, "search"))
            .filter(|value| !value.is_empty())
            .map(|value| value.to_lowercase());
        let category = filter
            .and_then(|fields| object_string_field(fields, "category"))
            .filter(|value| !value.is_empty());
        let include_collapsed = filter
            .and_then(|fields| object_bool_field(fields, "includeCollapsed"))
            .unwrap_or(false);
        let snapshot = self.service.snapshot();
        let mut seen = std::collections::HashSet::<(&'static str, String, String)>::new();
        let entries = console_entries_with_diagnostics(&snapshot)
            .into_iter()
            .filter(|entry| {
                minimum_level.is_none_or(|minimum| {
                    console_level_rank(entry.level.label()).unwrap_or(1) >= minimum
                })
            })
            .filter(|entry| {
                search.as_ref().is_none_or(|search| {
                    entry.message.to_lowercase().contains(search)
                        || entry.source.to_lowercase().contains(search)
                })
            })
            .filter(|entry| {
                category
                    .as_ref()
                    .is_none_or(|category| &entry.source == category)
            })
            .filter(|entry| {
                !self.console_collapse_enabled
                    || include_collapsed
                    || seen.insert((
                        entry.level.label(),
                        entry.source.clone(),
                        entry.message.clone(),
                    ))
            })
            .map(console_entry_value)
            .collect();
        EditorHostResponse::success(Some(EditorHostValue::List(entries)))
    }

    fn execute_console_command_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let command_line = match string_arg(request, "commandLine") {
            Ok(value) => value,
            Err(response) => return response,
        };
        let command = command_line.trim();
        match command {
            "" => EditorHostResponse::success(Some(console_command_result_value(
                false,
                "No console command was provided.",
            ))),
            "clear" => {
                let result = self.service.clear_console();
                if result.status == EditorCommandStatus::Failed {
                    command_response(result, None)
                } else {
                    EditorHostResponse::success(Some(console_command_result_value(
                        true,
                        "Console cleared.",
                    )))
                }
            }
            "help" => EditorHostResponse::success(Some(console_command_result_value(
                true,
                "Available commands: help, clear.",
            ))),
            _ => EditorHostResponse::success(Some(console_command_result_value(
                false,
                format!("Unknown console command '{command}'."),
            ))),
        }
    }

    fn inspector_inspect_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let targets = match node_targets_arg(request) {
            Ok(targets) => targets,
            Err(response) => return response,
        };
        let snapshot = self.service.snapshot();
        for target in &targets {
            if !snapshot.nodes.iter().any(|node| node.id == *target) {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Node '{target}' was not found."),
                );
            }
        }
        let mut context = self
            .service
            .component_manifest()
            .map(|manifest| inspector_context_value(&snapshot, manifest, &targets))
            .unwrap_or_else(|| {
                object([
                    (
                        "nodes",
                        EditorHostValue::List(
                            targets
                                .iter()
                                .cloned()
                                .map(EditorHostValue::String)
                                .collect(),
                        ),
                    ),
                    ("components", EditorHostValue::List(Vec::new())),
                ])
            });
        // Attached C# scripts live in a separate table from native components;
        // surface them so an agent can read back what AttachScript wrote.
        if let EditorHostValue::Object(ref mut fields) = context {
            fields.insert(
                "scripts".to_string(),
                node_scripts_value(&snapshot, &targets),
            );
            // Surface any registered custom inspector editors (OnInspectorGUI) so
            // the UI can render one in place of the generated fields for a
            // matching component. Each editor carries its target
            // `componentType.stableId`; the per-component schema this route
            // returns carries the same id, so the UI matches them up. Previously
            // the registry was only readable via GetRegisteredEditors and never
            // reached the inspector path.
            fields.insert(
                "customEditors".to_string(),
                EditorHostValue::List(self.inspector_editor_registry.values().cloned().collect()),
            );
        }
        EditorHostResponse::success(Some(context))
    }

    fn inspector_component_schemas_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let snapshot = self.service.snapshot();
        let Some(node) = snapshot.nodes.iter().find(|node| node.id == entity) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Node '{entity}' was not found."),
            );
        };
        let schemas = self
            .service
            .component_manifest()
            .map(|manifest| {
                attached_component_descriptors(node, manifest)
                    .into_iter()
                    .map(component_schema_value)
                    .collect()
            })
            .unwrap_or_default();
        EditorHostResponse::success(Some(EditorHostValue::List(schemas)))
    }

    fn inspector_attachable_components_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let snapshot = self.service.snapshot();
        let Some(node) = snapshot.nodes.iter().find(|node| node.id == entity) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Node '{entity}' was not found."),
            );
        };
        let schemas = self
            .service
            .component_manifest()
            .map(|manifest| {
                manifest
                    .components
                    .iter()
                    .filter(|descriptor| {
                        descriptor.classification.authoring
                            && !descriptor.classification.hidden
                            && !node.components.contains_key(&descriptor.name)
                    })
                    .map(component_schema_value)
                    .collect()
            })
            .unwrap_or_default();
        EditorHostResponse::success(Some(EditorHostValue::List(schemas)))
    }

    fn inspector_attach_component_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let component = match self.inspector_component_name_arg(request) {
            Ok(component) => component,
            Err(response) => return response,
        };
        command_response(
            self.service.attach_component_to_node(&entity, &component),
            None,
        )
    }

    fn inspector_remove_component_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let component = match self.inspector_component_name_arg(request) {
            Ok(component) => component,
            Err(response) => return response,
        };
        command_response(
            self.service.remove_component_from_node(&entity, &component),
            None,
        )
    }

    fn inspector_attachable_scripts_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let snapshot = self.service.snapshot();
        if !snapshot.nodes.iter().any(|node| node.id == entity) {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Node '{entity}' was not found."),
            );
        }
        let scripts = self
            .service
            .attachable_scripts(&entity)
            .into_iter()
            .map(EditorHostValue::String)
            .collect();
        EditorHostResponse::success(Some(EditorHostValue::List(scripts)))
    }

    fn inspector_attach_script_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let script = match script_name_arg(request) {
            Ok(script) => script,
            Err(response) => return response,
        };
        command_response(self.service.attach_script_to_node(&entity, &script), None)
    }

    fn inspector_detach_script_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let script = match script_name_arg(request) {
            Ok(script) => script,
            Err(response) => return response,
        };
        command_response(self.service.detach_script_from_node(&entity, &script), None)
    }

    fn inspector_set_script_enabled_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let script = match script_name_arg(request) {
            Ok(script) => script,
            Err(response) => return response,
        };
        let enabled = match bool_arg(request, "enabled") {
            Ok(enabled) => enabled,
            Err(response) => return response,
        };
        command_response(
            self.service
                .set_script_enabled_on_node(&entity, &script, enabled),
            None,
        )
    }

    fn build_player_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let headless = matches!(
            request.arguments.get("headless"),
            Some(EditorHostValue::Bool(true))
        );
        let options = crate::project::PlayerBuildOptions {
            profile: optional_string_arg(request, "profile").unwrap_or_else(|| "dev".to_string()),
            target: optional_string_arg(request, "target"),
            headless,
        };
        let (result, output) = self.service.build_player(options);
        command_response(result, output.map(EditorHostValue::String))
    }

    fn build_create_script_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        command_response(self.service.create_script_asset(&name), None)
    }

    fn inspector_get_value_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let component = match component_type_arg(request) {
            Ok(component) => component,
            Err(response) => return response,
        };
        let path = match property_path_arg(request) {
            Ok(path) => path,
            Err(response) => return response,
        };
        let snapshot = self.service.snapshot();
        let Some(manifest) = self.service.component_manifest() else {
            return missing_component_manifest_response();
        };
        let Some(descriptor) = component_descriptor(manifest, &component) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Component '{component}' is not in the descriptor manifest."),
            );
        };
        let Some(field) = descriptor.fields.iter().find(|field| field.name == path) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Component '{}' has no field '{path}'.", descriptor.name),
            );
        };
        let Some(node) = snapshot.nodes.iter().find(|node| node.id == entity) else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!("Node '{entity}' was not found."),
            );
        };
        let Some(table) = node
            .components
            .get(&descriptor.name)
            .and_then(toml::Value::as_table)
        else {
            return EditorHostResponse::error(
                EditorHostErrorKind::State,
                format!(
                    "Component '{}' is not attached to node '{entity}'.",
                    descriptor.name
                ),
            );
        };
        EditorHostResponse::success(Some(property_value_for_field(
            &field.ty,
            table.get(&field.name),
            field.default_value.as_ref(),
        )))
    }

    fn inspector_array_edit_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let component = match component_type_arg(request) {
            Ok(component) => component,
            Err(response) => return response,
        };
        let path = match property_path_arg(request) {
            Ok(path) => path,
            Err(response) => return response,
        };
        let op_name = match string_arg(request, "op") {
            Ok(op) => op,
            Err(response) => return response,
        };
        let invalid = |message: &str| {
            EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message.to_string())
        };
        let op = match op_name.as_str() {
            "insert" => crate::state::ComponentArrayOp::Insert,
            "remove" => match request_number(request, "index").map(|n| n as usize) {
                Some(index) => crate::state::ComponentArrayOp::Remove(index),
                None => return invalid("ArrayEdit 'remove' requires a numeric 'index'."),
            },
            "move" => match (
                request_number(request, "from").map(|n| n as usize),
                request_number(request, "to").map(|n| n as usize),
            ) {
                (Some(from), Some(to)) => crate::state::ComponentArrayOp::Move { from, to },
                _ => return invalid("ArrayEdit 'move' requires numeric 'from' and 'to'."),
            },
            other => {
                return invalid(&format!(
                    "ArrayEdit 'op' must be insert/remove/move, got '{other}'."
                ))
            }
        };
        // Edits target the request's `node` directly; no selection side effect.
        command_response(
            self.service
                .mutate_node_component_array(&entity, &component, &path, op),
            None,
        )
    }

    fn inspector_set_value_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let component = match component_type_arg(request) {
            Ok(component) => component,
            Err(response) => return response,
        };
        let path = match property_path_arg(request) {
            Ok(path) => path,
            Err(response) => return response,
        };
        let edit_value = match request
            .arguments
            .get("value")
            .map(property_value_to_edit_string)
            .transpose()
        {
            Ok(Some(value)) => value,
            Ok(None) => {
                return EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    format!(
                        "Route '{}' requires property value argument 'value'.",
                        request.api
                    ),
                );
            }
            Err(message) => {
                return EditorHostResponse::error(EditorHostErrorKind::InvalidArguments, message);
            }
        };
        let descriptor_name = {
            let snapshot = self.service.snapshot();
            let Some(manifest) = self.service.component_manifest() else {
                return missing_component_manifest_response();
            };
            let Some(descriptor) = component_descriptor(manifest, &component) else {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Component '{component}' is not in the descriptor manifest."),
                );
            };
            // `path` may be nested (`waypoints[2].speed`); validate the root field
            // here and let the service resolve and check the remaining segments.
            let root = path.split(['.', '[']).next().unwrap_or(path.as_str());
            if !descriptor.fields.iter().any(|field| field.name == root) {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Component '{}' has no field '{root}'.", descriptor.name),
                );
            }
            let Some(node) = snapshot.nodes.iter().find(|node| node.id == entity) else {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Node '{entity}' was not found."),
                );
            };
            if !node.components.contains_key(&descriptor.name) {
                return EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!(
                        "Component '{}' is not attached to node '{entity}'.",
                        descriptor.name
                    ),
                );
            }
            descriptor.name.clone()
        };
        self.service.select_node(&entity);
        command_response(
            self.service
                .set_selected_node_component_field(&descriptor_name, &path, &edit_value),
            None,
        )
    }

    fn inspector_reset_component_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let component = match self.inspector_component_name_arg(request) {
            Ok(component) => component,
            Err(response) => return response,
        };
        command_response(
            self.service.reset_component_on_node(&entity, &component),
            None,
        )
    }

    fn inspector_revert_property_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        let component = match self.inspector_component_name_arg(request) {
            Ok(component) => component,
            Err(response) => return response,
        };
        let path = match property_path_arg(request) {
            Ok(path) => path,
            Err(response) => return response,
        };
        command_response(
            self.service
                .revert_instance_property(&entity, &component, &path),
            None,
        )
    }

    fn inspector_revert_all_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
            Ok(entity) => entity,
            Err(response) => return response,
        };
        command_response(self.service.revert_all_instance_overrides(&entity), None)
    }

    fn node_asset_instantiate_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_asset_path = match string_arg(request, "nodeAssetPath") {
            Ok(path) => path,
            Err(response) => return response,
        };
        let parent = optional_string_arg(request, "parent");
        match self
            .service
            .instantiate_node_asset(&node_asset_path, parent)
        {
            Ok(id) => EditorHostResponse::success(Some(EditorHostValue::String(id))),
            Err(result) => command_response(result, None),
        }
    }

    fn node_asset_create_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let node_id = match string_arg(request, "node") {
            Ok(node_id) => node_id,
            Err(response) => return response,
        };
        let name = match string_arg(request, "name") {
            Ok(name) => name,
            Err(response) => return response,
        };
        let (result, path) = self.service.create_node_asset(&node_id, &name);
        command_response(result, path.map(EditorHostValue::String))
    }

    fn inspector_component_name_arg(
        &self,
        request: &EditorHostRequest,
    ) -> Result<String, EditorHostResponse> {
        let component = component_type_arg(request)?;
        let Some(manifest) = self.service.component_manifest() else {
            return Err(missing_component_manifest_response());
        };
        component_descriptor(manifest, &component)
            .map(|descriptor| descriptor.name.clone())
            .ok_or_else(|| {
                EditorHostResponse::error(
                    EditorHostErrorKind::State,
                    format!("Component '{component}' is not in the descriptor manifest."),
                )
            })
    }

    fn register_inspector_editor_route(
        &mut self,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        let descriptor = match inspector_editor_descriptor_arg(request) {
            Ok(descriptor) => descriptor,
            Err(response) => return response,
        };
        let EditorHostValue::Object(fields) = &descriptor else {
            return EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "Inspector editor descriptor was not an object.",
            );
        };
        let id =
            object_string_field(fields, "id").unwrap_or_else(|| "inspector-editor".to_string());
        self.inspector_editor_registry.insert(id, descriptor);
        command_response(
            EditorCommandResult::succeeded(
                "Inspector editor registered.",
                "inspector",
                vec![crate::service::EditorRefreshHint::Inspector],
            ),
            None,
        )
    }

    fn registered_inspector_editors_route(&self) -> EditorHostResponse {
        EditorHostResponse::success(Some(EditorHostValue::List(
            self.inspector_editor_registry.values().cloned().collect(),
        )))
    }

    fn set_component_field_route(&mut self, request: &EditorHostRequest) -> EditorHostResponse {
        let entity = match string_arg(request, "node") {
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
        let entity = match string_arg(request, "node") {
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

#[derive(Clone, Copy)]
enum WorldNodeCommand {
    Duplicate,
    Delete,
}

fn node_targets_arg(request: &EditorHostRequest) -> Result<Vec<String>, EditorHostResponse> {
    if let Some(node) = optional_string_arg(request, "node") {
        return Ok(vec![node]);
    }

    let Some(value) = request.arguments.get("nodes") else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires string argument 'node' or list argument 'nodes'.",
                request.api
            ),
        ));
    };
    let EditorHostValue::List(values) = value else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires 'nodes' to be a list.", request.api),
        ));
    };

    values
        .iter()
        .map(|value| {
            value.as_str().map(str::to_string).ok_or_else(|| {
                EditorHostResponse::error(
                    EditorHostErrorKind::InvalidArguments,
                    format!(
                        "Route '{}' requires every 'nodes' item to be a string.",
                        request.api
                    ),
                )
            })
        })
        .collect()
}

fn component_type_arg(request: &EditorHostRequest) -> Result<String, EditorHostResponse> {
    let Some(value) = request.arguments.get("componentType") else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires component type argument 'componentType'.",
                request.api
            ),
        ));
    };

    component_type_value(value)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!("Route '{}' received an empty component type.", request.api),
            )
        })
}

fn component_type_value(value: &EditorHostValue) -> Option<String> {
    match value {
        EditorHostValue::String(value) => Some(value.clone()),
        EditorHostValue::Object(fields) => object_string_field(fields, "stableId")
            .filter(|value| !value.is_empty())
            .or_else(|| object_string_field(fields, "displayName")),
        _ => None,
    }
}

fn property_path_arg(request: &EditorHostRequest) -> Result<String, EditorHostResponse> {
    let Some(value) = request.arguments.get("path") else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires property path argument 'path'.",
                request.api
            ),
        ));
    };
    property_path_value(value)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                format!("Route '{}' received an empty property path.", request.api),
            )
        })
}

fn property_path_value(value: &EditorHostValue) -> Option<String> {
    match value {
        EditorHostValue::String(value) => Some(value.clone()),
        EditorHostValue::Object(fields) => object_string_field(fields, "value"),
        _ => None,
    }
}

fn inspector_editor_descriptor_arg(
    request: &EditorHostRequest,
) -> Result<EditorHostValue, EditorHostResponse> {
    let Some(EditorHostValue::Object(fields)) = request.arguments.get("descriptor") else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!(
                "Route '{}' requires object argument 'descriptor'.",
                request.api
            ),
        ));
    };
    let id = object_string_field(fields, "id").filter(|id| !id.is_empty());
    let Some(id) = id else {
        return Err(EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            "Inspector editor descriptor id cannot be empty.",
        ));
    };
    let component_type = fields
        .get("componentType")
        .and_then(component_type_value)
        .ok_or_else(|| {
            EditorHostResponse::error(
                EditorHostErrorKind::InvalidArguments,
                "Inspector editor descriptor requires componentType.",
            )
        })?;
    let display_name = object_string_field(fields, "displayName").unwrap_or_else(|| id.clone());
    let priority = fields
        .get("priority")
        .and_then(EditorHostValue::as_i64)
        .unwrap_or_default();
    Ok(object([
        ("id", id.into()),
        (
            "componentType",
            object([
                ("stableId", component_type.clone().into()),
                ("displayName", component_type.into()),
            ]),
        ),
        ("displayName", display_name.into()),
        ("priority", EditorHostValue::I64(priority)),
    ]))
}

fn component_descriptor<'a>(
    manifest: &'a DescriptorManifest,
    component: &str,
) -> Option<&'a ComponentDescriptor> {
    manifest.components.iter().find(|descriptor| {
        descriptor.name == component
            || descriptor.key.as_str() == component
            || descriptor.id.to_string() == component
            || (!descriptor.display_name.is_empty() && descriptor.display_name == component)
    })
}

fn missing_component_manifest_response() -> EditorHostResponse {
    EditorHostResponse::error(
        EditorHostErrorKind::State,
        "No component descriptor manifest is loaded.",
    )
}

fn attached_component_descriptors<'a>(
    node: &Node,
    manifest: &'a DescriptorManifest,
) -> Vec<&'a ComponentDescriptor> {
    node.components
        .keys()
        .filter_map(|component| component_descriptor(manifest, component))
        .collect()
}

fn inspector_context_value(
    snapshot: &EditorPanelSnapshot,
    manifest: &DescriptorManifest,
    targets: &[String],
) -> EditorHostValue {
    let target_values = EditorHostValue::List(
        targets
            .iter()
            .cloned()
            .map(EditorHostValue::String)
            .collect(),
    );
    let Some(first_target) = targets.first() else {
        return object([
            ("nodes", target_values),
            ("components", EditorHostValue::List(Vec::new())),
        ]);
    };
    let Some(first_node) = snapshot.nodes.iter().find(|node| node.id == *first_target) else {
        return object([
            ("nodes", target_values),
            ("components", EditorHostValue::List(Vec::new())),
        ]);
    };

    let component_states = attached_component_descriptors(first_node, manifest)
        .into_iter()
        .map(|descriptor| inspector_component_state_value(snapshot, manifest, targets, descriptor))
        .collect();
    object([
        ("nodes", target_values),
        ("components", EditorHostValue::List(component_states)),
    ])
}

fn inspector_component_state_value(
    snapshot: &EditorPanelSnapshot,
    _manifest: &DescriptorManifest,
    targets: &[String],
    descriptor: &ComponentDescriptor,
) -> EditorHostValue {
    let properties = descriptor
        .fields
        .iter()
        .filter(|field| field.visibility.editor_visible)
        .map(|field| {
            let values = targets
                .iter()
                .filter_map(|target| {
                    snapshot
                        .nodes
                        .iter()
                        .find(|node| node.id == *target)
                        .and_then(|node| node.components.get(&descriptor.name))
                        .and_then(toml::Value::as_table)
                        .map(|table| {
                            property_value_for_field(
                                &field.ty,
                                table.get(&field.name),
                                field.default_value.as_ref(),
                            )
                        })
                })
                .collect::<Vec<_>>();
            let first = values.first().cloned().unwrap_or_else(|| {
                property_value_for_field(&field.ty, None, field.default_value.as_ref())
            });
            let has_multiple_values = values.iter().any(|value| value != &first);
            // A property is overridden if any target's effective value differs
            // from its node_asset baseline (only set for node_asset-instance members).
            let is_overridden = targets.iter().any(|target| {
                let Some(baseline_components) = snapshot.instance_baselines.get(target) else {
                    return false;
                };
                let Some(node) = snapshot.nodes.iter().find(|node| node.id == *target) else {
                    return false;
                };
                let Some(table) = node
                    .components
                    .get(&descriptor.name)
                    .and_then(toml::Value::as_table)
                else {
                    return false;
                };
                let value = property_value_for_field(
                    &field.ty,
                    table.get(&field.name),
                    field.default_value.as_ref(),
                );
                let baseline = property_value_for_field(
                    &field.ty,
                    baseline_components
                        .get(&descriptor.name)
                        .and_then(toml::Value::as_table)
                        .and_then(|baseline| baseline.get(&field.name)),
                    field.default_value.as_ref(),
                );
                value != baseline
            });
            object([
                ("schema", property_schema_value(field)),
                ("value", first),
                ("hasMultipleValues", has_multiple_values.into()),
                ("isOverridden", is_overridden.into()),
            ])
        })
        .collect();
    object([
        ("schema", component_schema_value(descriptor)),
        ("properties", EditorHostValue::List(properties)),
    ])
}

fn component_schema_value(descriptor: &ComponentDescriptor) -> EditorHostValue {
    object([
        ("componentType", component_type_ref_value(descriptor)),
        (
            "displayName",
            component_display_name(descriptor).to_string().into(),
        ),
        ("source", "Generated".into()),
        ("allowMultiple", false.into()),
        (
            "properties",
            EditorHostValue::List(
                descriptor
                    .fields
                    .iter()
                    .filter(|field| field.visibility.editor_visible)
                    .map(property_schema_value)
                    .collect(),
            ),
        ),
    ])
}

fn component_type_ref_value(descriptor: &ComponentDescriptor) -> EditorHostValue {
    object([
        ("stableId", descriptor.key.as_str().to_string().into()),
        (
            "displayName",
            component_display_name(descriptor).to_string().into(),
        ),
    ])
}

fn component_display_name(descriptor: &ComponentDescriptor) -> &str {
    if descriptor.display_name.is_empty() {
        descriptor.name.as_str()
    } else {
        descriptor.display_name.as_str()
    }
}

fn property_schema_value(field: &FieldDescriptor) -> EditorHostValue {
    object([
        ("path", field.name.clone().into()),
        ("displayName", field_display_name(field).to_string().into()),
        ("kind", inspector_field_kind(&field.ty).into()),
        ("typeName", inspector_type_name(&field.ty).into()),
        ("source", "Generated".into()),
        ("isReadOnly", (!field_is_inline_editable(&field.ty)).into()),
        ("isNullable", false.into()),
        ("group", EditorHostValue::Null),
        ("tooltip", EditorHostValue::Null),
        ("min", EditorHostValue::Null),
        ("max", EditorHostValue::Null),
        ("options", property_options_value(&field.ty)),
    ])
}

fn field_display_name(field: &FieldDescriptor) -> &str {
    if field.display_name.is_empty() {
        field.name.as_str()
    } else {
        field.display_name.as_str()
    }
}

fn inspector_field_kind(ty: &FieldType) -> &'static str {
    match ty {
        FieldType::Bool => "Bool",
        FieldType::I32 | FieldType::I64 | FieldType::U32 | FieldType::U64 => "Int",
        FieldType::F32 | FieldType::F64 => "Float",
        FieldType::String => "String",
        FieldType::Vec2 => "Vector2",
        FieldType::Vec3 => "Vector3",
        FieldType::Vec4 => "Vector4",
        FieldType::Quat => "Quaternion",
        FieldType::Color => "Color",
        FieldType::Enum { .. } => "Enum",
        FieldType::AssetRef { .. } => "Asset",
        FieldType::EntityRef => "Node",
        FieldType::Table { .. } => "Object",
        FieldType::Array { .. } => "Array",
        FieldType::Bytes | FieldType::Custom { .. } => "Object",
    }
}

fn inspector_type_name(ty: &FieldType) -> String {
    match ty {
        FieldType::Bool => "bool".to_string(),
        FieldType::I32 => "i32".to_string(),
        FieldType::I64 => "i64".to_string(),
        FieldType::U32 => "u32".to_string(),
        FieldType::U64 => "u64".to_string(),
        FieldType::F32 => "f32".to_string(),
        FieldType::F64 => "f64".to_string(),
        FieldType::String => "string".to_string(),
        FieldType::Vec2 => "Vector2".to_string(),
        FieldType::Vec3 => "Vector3".to_string(),
        FieldType::Vec4 => "Vector4".to_string(),
        FieldType::Quat => "Quaternion".to_string(),
        FieldType::Color => "Color".to_string(),
        FieldType::Enum { .. } => "enum".to_string(),
        FieldType::AssetRef { asset_type } => asset_type
            .as_ref()
            .map(|asset_type| asset_type.key.as_str().to_string())
            .unwrap_or_else(|| "Asset".to_string()),
        FieldType::EntityRef => "NodeRef".to_string(),
        FieldType::Table { .. } => "Table".to_string(),
        FieldType::Array { element } => format!("Array<{}>", inspector_type_name(element)),
        FieldType::Bytes => "bytes".to_string(),
        FieldType::Custom { descriptor } => descriptor.key.as_str().to_string(),
    }
}

fn property_options_value(ty: &FieldType) -> EditorHostValue {
    match ty {
        FieldType::Enum { variants } => EditorHostValue::List(
            variants
                .iter()
                .map(|variant| {
                    object([
                        ("value", variant.clone().into()),
                        ("displayName", variant.clone().into()),
                    ])
                })
                .collect(),
        ),
        _ => EditorHostValue::List(Vec::new()),
    }
}

fn field_is_inline_editable(ty: &FieldType) -> bool {
    matches!(
        ty,
        FieldType::Bool
            | FieldType::I32
            | FieldType::I64
            | FieldType::U32
            | FieldType::U64
            | FieldType::F32
            | FieldType::F64
            | FieldType::String
            | FieldType::Vec2
            | FieldType::Vec3
            | FieldType::Vec4
            | FieldType::Quat
            | FieldType::Color
            | FieldType::Enum { .. }
            | FieldType::AssetRef { .. }
            | FieldType::EntityRef
    )
}

fn property_value_for_field(
    ty: &FieldType,
    stored: Option<&toml::Value>,
    default: Option<&DescriptorValue>,
) -> EditorHostValue {
    stored
        .map(|value| property_value_from_toml(ty, value))
        .or_else(|| default.map(|value| property_value_from_json(ty, &value.0)))
        .unwrap_or_else(|| property_default_value(ty))
}

fn property_value_from_toml(ty: &FieldType, value: &toml::Value) -> EditorHostValue {
    match ty {
        FieldType::Bool => {
            property_scalar_value("Bool", "boolValue", value.as_bool().unwrap_or(false).into())
        }
        FieldType::I32 | FieldType::I64 | FieldType::U32 | FieldType::U64 => property_scalar_value(
            "Int64",
            "int64Value",
            EditorHostValue::I64(value.as_integer().unwrap_or(0)),
        ),
        FieldType::F32 | FieldType::F64 => property_scalar_value(
            "Double",
            "doubleValue",
            EditorHostValue::F64(toml_number(value).unwrap_or(0.0)),
        ),
        FieldType::String => property_text_value("String", value.as_str().unwrap_or_default()),
        FieldType::Vec2 => {
            property_vector_value("Vector2", "vector2Value", toml_number_list(value, 2))
        }
        FieldType::Vec3 => {
            property_vector_value("Vector3", "vector3Value", toml_number_list(value, 3))
        }
        FieldType::Vec4 => {
            property_vector_value("Vector4", "vector4Value", toml_number_list(value, 4))
        }
        FieldType::Quat => property_vector_value(
            "Quaternion",
            "quaternionValue",
            Some(toml_number_list(value, 4).unwrap_or_else(|| vec![0.0, 0.0, 0.0, 1.0])),
        ),
        FieldType::Color => property_vector_value(
            "Color",
            "colorValue",
            Some(toml_number_list(value, 4).unwrap_or_else(|| vec![0.0, 0.0, 0.0, 1.0])),
        ),
        FieldType::Enum { .. } => property_text_value("Enum", value.as_str().unwrap_or_default()),
        FieldType::AssetRef { asset_type } => {
            let mut fields = property_value_fields("Asset");
            fields.insert(
                "assetValue".to_string(),
                value.as_str().unwrap_or_default().to_string().into(),
            );
            fields.insert(
                "typeName".to_string(),
                asset_type
                    .as_ref()
                    .map(|asset_type| asset_type.key.as_str().to_string().into())
                    .unwrap_or(EditorHostValue::Null),
            );
            EditorHostValue::Object(fields)
        }
        FieldType::EntityRef => property_scalar_value(
            "Node",
            "nodeValue",
            value.as_str().unwrap_or_default().to_string().into(),
        ),
        FieldType::Table { .. }
        | FieldType::Array { .. }
        | FieldType::Bytes
        | FieldType::Custom { .. } => property_null_value(),
    }
}

fn property_value_from_json(ty: &FieldType, value: &serde_json::Value) -> EditorHostValue {
    match ty {
        FieldType::Bool => {
            property_scalar_value("Bool", "boolValue", value.as_bool().unwrap_or(false).into())
        }
        FieldType::I32 | FieldType::I64 | FieldType::U32 | FieldType::U64 => property_scalar_value(
            "Int64",
            "int64Value",
            EditorHostValue::I64(value.as_i64().unwrap_or_else(|| {
                value
                    .as_u64()
                    .and_then(|value| i64::try_from(value).ok())
                    .unwrap_or(0)
            })),
        ),
        FieldType::F32 | FieldType::F64 => property_scalar_value(
            "Double",
            "doubleValue",
            EditorHostValue::F64(value.as_f64().unwrap_or(0.0)),
        ),
        FieldType::String => property_text_value("String", value.as_str().unwrap_or_default()),
        FieldType::Vec2 => {
            property_vector_value("Vector2", "vector2Value", json_number_list(value, 2))
        }
        FieldType::Vec3 => {
            property_vector_value("Vector3", "vector3Value", json_number_list(value, 3))
        }
        FieldType::Vec4 => {
            property_vector_value("Vector4", "vector4Value", json_number_list(value, 4))
        }
        FieldType::Quat => property_vector_value(
            "Quaternion",
            "quaternionValue",
            Some(json_number_list(value, 4).unwrap_or_else(|| vec![0.0, 0.0, 0.0, 1.0])),
        ),
        FieldType::Color => property_vector_value(
            "Color",
            "colorValue",
            Some(json_number_list(value, 4).unwrap_or_else(|| vec![0.0, 0.0, 0.0, 1.0])),
        ),
        FieldType::Enum { .. } => property_text_value("Enum", value.as_str().unwrap_or_default()),
        FieldType::AssetRef { asset_type } => {
            let mut fields = property_value_fields("Asset");
            fields.insert(
                "assetValue".to_string(),
                value.as_str().unwrap_or_default().to_string().into(),
            );
            fields.insert(
                "typeName".to_string(),
                asset_type
                    .as_ref()
                    .map(|asset_type| asset_type.key.as_str().to_string().into())
                    .unwrap_or(EditorHostValue::Null),
            );
            EditorHostValue::Object(fields)
        }
        FieldType::EntityRef => property_scalar_value(
            "Node",
            "nodeValue",
            value.as_str().unwrap_or_default().to_string().into(),
        ),
        FieldType::Table { .. }
        | FieldType::Array { .. }
        | FieldType::Bytes
        | FieldType::Custom { .. } => property_null_value(),
    }
}

fn property_default_value(ty: &FieldType) -> EditorHostValue {
    match ty {
        FieldType::Bool => property_scalar_value("Bool", "boolValue", false.into()),
        FieldType::I32 | FieldType::I64 | FieldType::U32 | FieldType::U64 => {
            property_scalar_value("Int64", "int64Value", EditorHostValue::I64(0))
        }
        FieldType::F32 | FieldType::F64 => {
            property_scalar_value("Double", "doubleValue", EditorHostValue::F64(0.0))
        }
        FieldType::String => property_text_value("String", ""),
        FieldType::Vec2 => property_vector_value("Vector2", "vector2Value", Some(vec![0.0, 0.0])),
        FieldType::Vec3 => {
            property_vector_value("Vector3", "vector3Value", Some(vec![0.0, 0.0, 0.0]))
        }
        FieldType::Vec4 => {
            property_vector_value("Vector4", "vector4Value", Some(vec![0.0, 0.0, 0.0, 0.0]))
        }
        FieldType::Quat => property_vector_value(
            "Quaternion",
            "quaternionValue",
            Some(vec![0.0, 0.0, 0.0, 1.0]),
        ),
        FieldType::Color => {
            property_vector_value("Color", "colorValue", Some(vec![0.0, 0.0, 0.0, 1.0]))
        }
        FieldType::Enum { variants } => property_text_value(
            "Enum",
            variants.first().map(String::as_str).unwrap_or_default(),
        ),
        FieldType::AssetRef { asset_type } => {
            let mut fields = property_value_fields("Asset");
            fields.insert("assetValue".to_string(), String::new().into());
            fields.insert(
                "typeName".to_string(),
                asset_type
                    .as_ref()
                    .map(|asset_type| asset_type.key.as_str().to_string().into())
                    .unwrap_or(EditorHostValue::Null),
            );
            EditorHostValue::Object(fields)
        }
        FieldType::EntityRef => property_scalar_value("Node", "nodeValue", String::new().into()),
        FieldType::Table { .. }
        | FieldType::Array { .. }
        | FieldType::Bytes
        | FieldType::Custom { .. } => property_null_value(),
    }
}

fn property_value_fields(kind: &'static str) -> BTreeMap<String, EditorHostValue> {
    BTreeMap::from([("kind".to_string(), kind.into())])
}

fn property_null_value() -> EditorHostValue {
    EditorHostValue::Object(property_value_fields("Null"))
}

fn property_scalar_value(
    kind: &'static str,
    field: &'static str,
    value: EditorHostValue,
) -> EditorHostValue {
    let mut fields = property_value_fields(kind);
    fields.insert(field.to_string(), value);
    EditorHostValue::Object(fields)
}

fn property_text_value(kind: &'static str, value: &str) -> EditorHostValue {
    let mut fields = property_value_fields(kind);
    fields.insert("textValue".to_string(), value.to_string().into());
    EditorHostValue::Object(fields)
}

fn property_vector_value(
    kind: &'static str,
    field: &'static str,
    values: Option<Vec<f64>>,
) -> EditorHostValue {
    let mut fields = property_value_fields(kind);
    fields.insert(field.to_string(), f64_values(values.unwrap_or_default()));
    EditorHostValue::Object(fields)
}

fn toml_number(value: &toml::Value) -> Option<f64> {
    match value {
        toml::Value::Integer(value) => Some(*value as f64),
        toml::Value::Float(value) => Some(*value),
        _ => None,
    }
}

fn toml_number_list(value: &toml::Value, expected_len: usize) -> Option<Vec<f64>> {
    let toml::Value::Array(values) = value else {
        return None;
    };
    let numbers = values.iter().map(toml_number).collect::<Option<Vec<_>>>()?;
    (numbers.len() == expected_len).then_some(numbers)
}

fn json_number_list(value: &serde_json::Value, expected_len: usize) -> Option<Vec<f64>> {
    let serde_json::Value::Array(values) = value else {
        return None;
    };
    let numbers = values
        .iter()
        .map(serde_json::Value::as_f64)
        .collect::<Option<Vec<_>>>()?;
    (numbers.len() == expected_len).then_some(numbers)
}

fn property_value_to_edit_string(value: &EditorHostValue) -> Result<String, String> {
    match value {
        EditorHostValue::String(value) => Ok(value.clone()),
        EditorHostValue::Bool(value) => Ok(value.to_string()),
        EditorHostValue::I64(value) => Ok(value.to_string()),
        EditorHostValue::U64(value) => Ok(value.to_string()),
        EditorHostValue::F64(value) => Ok(value.to_string()),
        EditorHostValue::Object(fields) => {
            let kind = object_string_field(fields, "kind")
                .ok_or_else(|| "Property value object requires field 'kind'.".to_string())?;
            match kind.as_str() {
                "Null" => Ok(String::new()),
                "Bool" => object_bool_field(fields, "boolValue")
                    .map(|value| value.to_string())
                    .ok_or_else(|| "Bool property value requires 'boolValue'.".to_string()),
                "Int64" => object_i64_field(fields, "int64Value")
                    .map(|value| value.to_string())
                    .ok_or_else(|| "Int64 property value requires 'int64Value'.".to_string()),
                "Double" => object_f64_field(fields, "doubleValue")
                    .map(|value| value.to_string())
                    .ok_or_else(|| "Double property value requires 'doubleValue'.".to_string()),
                "String" | "Enum" => object_string_field(fields, "textValue")
                    .ok_or_else(|| format!("{kind} property value requires 'textValue'.")),
                "Vector2" => vector_edit_string(fields, "vector2Value", 2),
                "Vector3" => vector_edit_string(fields, "vector3Value", 3),
                "Vector4" => vector_edit_string(fields, "vector4Value", 4),
                "Quaternion" => vector_edit_string(fields, "quaternionValue", 4),
                "Color" => vector_edit_string(fields, "colorValue", 4),
                "Node" => object_string_field(fields, "nodeValue")
                    .ok_or_else(|| "Node property value requires 'nodeValue'.".to_string()),
                "Asset" => object_string_field(fields, "assetValue")
                    .ok_or_else(|| "Asset property value requires 'assetValue'.".to_string()),
                _ => Err(format!("Unsupported property value kind '{kind}'.")),
            }
        }
        _ => Err("Unsupported property value argument.".to_string()),
    }
}

fn vector_edit_string(
    fields: &BTreeMap<String, EditorHostValue>,
    name: &str,
    expected_len: usize,
) -> Result<String, String> {
    let Some(EditorHostValue::List(values)) = fields.get(name) else {
        return Err(format!("Vector property value requires '{name}'."));
    };
    if values.len() != expected_len {
        return Err(format!(
            "Vector property value '{name}' requires {expected_len} numbers."
        ));
    }
    values
        .iter()
        .map(|value| {
            value
                .as_f64()
                .map(|value| value.to_string())
                .ok_or_else(|| format!("Vector property value '{name}' contains a non-number."))
        })
        .collect::<Result<Vec<_>, _>>()
        .map(|values| values.join(" "))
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

fn script_name_arg(request: &EditorHostRequest) -> Result<String, EditorHostResponse> {
    optional_string_arg(request, "script").ok_or_else(|| {
        EditorHostResponse::error(
            EditorHostErrorKind::InvalidArguments,
            format!("Route '{}' requires string argument 'script'.", request.api),
        )
    })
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

/// The C# scripts attached to all of `targets` (intersection by script key),
/// each as `{ scriptType, fields }`. Scripts serialize separately from native
/// components, so the inspector context exposes them under their own key.
fn node_scripts_value(snapshot: &EditorPanelSnapshot, targets: &[String]) -> EditorHostValue {
    let target_nodes: Vec<&Node> = targets
        .iter()
        .filter_map(|id| snapshot.nodes.iter().find(|node| node.id == *id))
        .collect();
    let Some((first, rest)) = target_nodes.split_first() else {
        return EditorHostValue::List(Vec::new());
    };
    let scripts = first
        .scripts
        .iter()
        .filter(|(name, _)| {
            rest.iter()
                .all(|node| node.scripts.contains_key(name.as_str()))
        })
        .map(|(name, fields)| script_state_value(snapshot, name, fields))
        .collect();
    EditorHostValue::List(scripts)
}

/// One attached script's inspector payload for the Inspect route. Carries the raw
/// serialized table (`fields`) as before, plus the descriptor-driven model so a
/// headless agent reads back exactly what the UI renders: `manifestKnown` plus a
/// `properties` list of `{schema, value}` for each editor-visible manifest field
/// (value from the table, falling back to the descriptor default), mirroring the
/// component-property shape. A script with no manifest entry reports
/// `manifestKnown: false` and an empty `properties` list (the UI shows a notice).
fn script_state_value(
    snapshot: &EditorPanelSnapshot,
    script_name: &str,
    fields: &toml::Value,
) -> EditorHostValue {
    let behavior = snapshot
        .script_behaviors
        .iter()
        .find(|behavior| behavior.simple_name == script_name || behavior.full_name == script_name);
    let table = fields.as_table();
    let properties = behavior
        .map(|behavior| {
            behavior
                .fields
                .iter()
                .filter(|field| field.visibility.editor_visible)
                .map(|field| {
                    let value = property_value_for_field(
                        &field.ty,
                        table.and_then(|table| table.get(&field.name)),
                        field.default_value.as_ref(),
                    );
                    object([("schema", property_schema_value(field)), ("value", value)])
                })
                .collect()
        })
        .unwrap_or_default();
    object([
        (
            "scriptType",
            EditorHostValue::String(script_name.to_string()),
        ),
        ("manifestKnown", EditorHostValue::Bool(behavior.is_some())),
        ("fields", toml_to_host_value(fields)),
        ("properties", EditorHostValue::List(properties)),
    ])
}

/// Convert a TOML value (a node's serialized script/component fields) into the
/// host value model for transport over the dispatch protocol.
fn toml_to_host_value(value: &toml::Value) -> EditorHostValue {
    match value {
        toml::Value::String(value) => EditorHostValue::String(value.clone()),
        toml::Value::Integer(value) => EditorHostValue::I64(*value),
        toml::Value::Float(value) => EditorHostValue::F64(*value),
        toml::Value::Boolean(value) => EditorHostValue::Bool(*value),
        toml::Value::Datetime(value) => EditorHostValue::String(value.to_string()),
        toml::Value::Array(items) => {
            EditorHostValue::List(items.iter().map(toml_to_host_value).collect())
        }
        toml::Value::Table(table) => EditorHostValue::Object(
            table
                .iter()
                .map(|(key, value)| (key.clone(), toml_to_host_value(value)))
                .collect(),
        ),
    }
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

fn transform_value(position: [f32; 3], rotation: [f32; 4], scale: [f32; 3]) -> EditorHostValue {
    object([
        ("position", f32_list(position)),
        ("rotation", f32_list(rotation)),
        ("scale", f32_list(scale)),
    ])
}

fn transform_2d_value(transform: &Transform2DData) -> EditorHostValue {
    object([
        ("position", f32_list(transform.position)),
        (
            "rotation",
            EditorHostValue::F64(f64::from(transform.rotation)),
        ),
        ("scale", f32_list(transform.scale)),
    ])
}

fn f32_list<const N: usize>(values: [f32; N]) -> EditorHostValue {
    EditorHostValue::List(
        values
            .into_iter()
            .map(|value| EditorHostValue::F64(f64::from(value)))
            .collect(),
    )
}

fn f64_values(values: Vec<f64>) -> EditorHostValue {
    EditorHostValue::List(values.into_iter().map(EditorHostValue::F64).collect())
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

fn route_descriptor_value(route: &str) -> Option<EditorHostValue> {
    let descriptor = match route {
        "Acacia.Editor.Headless.Snapshot" => route_descriptor(
            route,
            "query",
            "Return one compact editor state snapshot for agent synchronization.",
            Vec::new(),
            "object HeadlessSnapshot",
            vec!["Use this after mutating commands to re-sync project, world, asset, selection, console, dirty, and undo state."],
        ),
        "Acacia.Editor.Headless.DescribeRoute" => route_descriptor(
            route,
            "query",
            "Describe one headless editor route, including argument schema and return shape.",
            vec![route_arg("route", "string", true, "Route API id to describe.")],
            "object RouteDescriptor",
            Vec::new(),
        ),
        "Acacia.Editor.Headless.DescribeRoutes" => route_descriptor(
            route,
            "query",
            "Return descriptors for every Rust-backed headless editor route.",
            Vec::new(),
            "list<RouteDescriptor>",
            Vec::new(),
        ),
        "Acacia.Editor.EditorApplication.Session" => route_descriptor(
            route,
            "query",
            "Return the current editor session/project summary.",
            Vec::new(),
            "object { projectPath, projectName, engineVersion, isDirty, playModeState }",
            Vec::new(),
        ),
        "Acacia.Editor.EditorApplication.PlayModeState" => route_descriptor(
            route,
            "query",
            "Return the current play mode state.",
            Vec::new(),
            "string: Edit | Playing | Paused",
            Vec::new(),
        ),
        "Acacia.Editor.EditorApplication.EnterPlayMode" => route_descriptor(
            route,
            "command",
            "Enter play mode for the editor session.",
            Vec::new(),
            "command result",
            vec!["With a runtime backend installed this loads the current world document into a live headless world and runs entry lifecycle; otherwise it only records the play-mode state transition."],
        ),
        "Acacia.Editor.EditorApplication.PausePlayMode" => route_descriptor(
            route,
            "command",
            "Pause play mode.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.EditorApplication.StepFrame" => route_descriptor(
            route,
            "command",
            "Advance play mode by one or more deterministic frames.",
            vec![route_arg(
                "frames",
                "u64",
                false,
                "Number of fixed-step frames to advance (default 1). Only used when a runtime backend is installed.",
            )],
            "command result",
            vec!["With a runtime backend installed this ticks the live world; otherwise it only records a state transition."],
        ),
        "Acacia.Editor.EditorApplication.ExitPlayMode" => route_descriptor(
            route,
            "command",
            "Exit play mode and return to edit state.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.EditorApplication.PlayStateSnapshot" => route_descriptor(
            route,
            "query",
            "Serialize the live play-mode world back to a node-file tree so an agent can read component values the simulation produced. Requires a runtime backend and an active play session.",
            Vec::new(),
            "object: serialized NodeFile { node_file, node: [..] }",
            vec!["Errors when no runtime backend is installed or no play session is active."],
        ),
        "Acacia.Editor.EditorApplication.SendCommand" => route_descriptor(
            route,
            "command",
            "Inject a string command into a live play session by writing a running script's public string field. The headless 'input' channel for command-driven games (e.g. feeding a chess move): the script reads the value on the next StepFrame. Requires a runtime backend and an active scripted play session.",
            vec![
                route_arg(
                    "script",
                    "string",
                    true,
                    "Script class name as it appears in the node scripts table (e.g. \"ChessGame\").",
                ),
                route_arg(
                    "field",
                    "string",
                    false,
                    "Public string field on the script to write (default \"Command\").",
                ),
                route_arg(
                    "value",
                    "string",
                    true,
                    "The command value delivered to the script (e.g. a UCI move \"e2e4\").",
                ),
            ],
            "command result",
            vec!["Errors when no backend/active session, or the script/field is unknown."],
        ),
        "Acacia.Editor.EditorApplication.SendInput" => route_descriptor(
            route,
            "command",
            "Drive the live play session's keyboard for the next frame — the headless 'input' channel for real-time, input-driven games. The backend feeds raw device state so a running script reads it through the normal Keyboard API (Keyboard.Current.IsPressed) on the next StepFrame; the agent is the player. State persists until the next call: hold a key by repeating it each step, release it by omitting it. Requires a runtime backend and an active scripted play session.",
            vec![route_arg(
                "keys",
                "list<string>",
                false,
                "Control names held this frame, e.g. [\"ArrowLeft\", \"Space\"] (matching the engine's Key enum). Empty or omitted releases all keys.",
            )],
            "command result",
            vec!["Errors when no backend or no active session accepts input."],
        ),
        "Acacia.Editor.EditorApplication.SendPointer" => route_descriptor(
            route,
            "command",
            "Drive the live play session's mouse for the next frame — the pointer counterpart to SendInput. Sets the cursor position and the held buttons so a running script reads them through the mouse control paths (Mouse/Position, Mouse/LeftButton) on the next StepFrame. State persists until the next call. Requires a runtime backend and an active scripted play session.",
            vec![
                route_arg("x", "number", true, "Cursor x position (viewport pixels)."),
                route_arg("y", "number", true, "Cursor y position (viewport pixels)."),
                route_arg(
                    "buttons",
                    "list<string>",
                    false,
                    "Buttons held this frame under Mouse/, e.g. [\"LeftButton\"]. Empty or omitted releases all buttons.",
                ),
            ],
            "command result",
            vec!["Errors when no backend or no active session accepts input."],
        ),
        "Acacia.Editor.EditorApplication.RenderFrame" => route_descriptor(
            route,
            "command",
            "Render the current world document to an image file offscreen (a headless screenshot) so an agent can see what it is building without a window. Requires a runtime backend with a GPU adapter; the active camera drives the view and clear color.",
            vec![
                route_arg(
                    "path",
                    "string",
                    true,
                    "Output image file to write (PNG, by extension).",
                ),
                route_arg(
                    "width",
                    "u64",
                    false,
                    "Image width in pixels (default 640).",
                ),
                route_arg(
                    "height",
                    "u64",
                    false,
                    "Image height in pixels (default 360).",
                ),
            ],
            "object: { path, width, height, nonBlank, meanLuma }",
            vec!["Errors when no runtime backend is installed or no GPU adapter is available."],
        ),
        #[cfg(any(
            feature = "editor-package-acacia-navigation2d",
            feature = "editor-package-acacia-navigation3d"
        ))]
        "Acacia.Editor.Authoring.Navigation.Bake" => route_descriptor(
            route,
            "query",
            "Bake a navmesh from triangle geometry and return the resulting mesh's polygon/vertex counts and bounds. A CPU bake that needs no active play session; requires a runtime backend with navigation support.",
            vec![
                route_arg(
                    "vertices",
                    "list<f64>",
                    true,
                    "Flat vertex positions as x, y, z triples (length divisible by 3).",
                ),
                route_arg(
                    "indices",
                    "list<u64>",
                    true,
                    "Triangle indices into vertices (3 per triangle).",
                ),
                route_arg("cellSize", "f64", false, "Horizontal voxel size (default 0.3)."),
                route_arg("cellHeight", "f64", false, "Vertical voxel size (default 0.2)."),
                route_arg("agentRadius", "f64", false, "Agent radius (default 0.5)."),
                route_arg("agentHeight", "f64", false, "Agent height (default 2.0)."),
                route_arg("agentStepHeight", "f64", false, "Max step height (default 0.4)."),
                route_arg(
                    "agentMaxSlopeDegrees",
                    "f64",
                    false,
                    "Max walkable slope in degrees (default 45).",
                ),
                route_arg(
                    "twoSided",
                    "bool",
                    false,
                    "Treat both face windings as walkable (default false; set when input winding is inconsistent).",
                ),
            ],
            "object: { polygonCount, vertexCount, boundsMin, boundsMax }",
            vec!["Errors on malformed geometry (lengths not multiples of 3, out-of-range index) or when no navigation-capable runtime backend is installed."],
        ),
        #[cfg(feature = "editor-package-acacia-render3d")]
        "Acacia.Editor.Authoring.Lighting.BakeProbes" => route_descriptor(
            route,
            "query",
            "Bake diffuse light-probe irradiance from analytic lights: for each probe position, sum an ambient term, every directional light, and every point light (inverse-square with a smooth range cutoff). A CPU bake that needs no play session, render device or window.",
            vec![
                route_arg(
                    "probes",
                    "list<[f64;3]>",
                    true,
                    "Probe positions to bake, each a [x, y, z] world-space point.",
                ),
                route_arg(
                    "ambient",
                    "[f64;3]",
                    false,
                    "Constant ambient irradiance [r, g, b] added to every probe (default [0,0,0]).",
                ),
                route_arg(
                    "directionalLights",
                    "list<object>",
                    false,
                    "Directional lights, each { color: [r,g,b], intensity }.",
                ),
                route_arg(
                    "pointLights",
                    "list<object>",
                    false,
                    "Point lights, each { position: [x,y,z], color: [r,g,b], intensity, range }.",
                ),
            ],
            "list of { position: [x,y,z], irradiance: [r,g,b] }",
            vec!["Errors when 'probes' is missing or an entry is not a 3-number list."],
        ),
        #[cfg(feature = "editor-package-acacia-render")]
        "Acacia.Editor.Authoring.ShaderGraph.Compile" => route_descriptor(
            route,
            "query",
            "Compile a shader node graph to a WGSL fragment shader. Each node evaluates to a vec4; the graph is the data model behind a visual shader editor and this is its codegen. Returns the generated WGSL source.",
            vec![
                route_arg(
                    "nodes",
                    "list<object>",
                    true,
                    "Graph nodes, each { id: u32, kind, ... }. kinds: 'color' {value:[r,g,b,a]}, 'scalar' {value}, 'uv', 'add'/'multiply' {a,b}, 'mix' {a,b,t} (a/b/t are node ids).",
                ),
                route_arg("output", "u32", true, "Id of the node whose value the shader returns."),
            ],
            "string: the generated WGSL fragment shader",
            vec!["Errors on an unknown node kind, a missing referenced node, a cycle, or no output node."],
        ),
        "Acacia.Editor.EditorApplication.SaveCurrentWorld"
        | "Acacia.Editor.EditorApplication.SaveAll" => route_descriptor(
            route,
            "command",
            "Save the current world document.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldDocument.Current" => route_descriptor(
            route,
            "query",
            "Return the active world document, or null when no world document is loaded.",
            Vec::new(),
            "object WorldDocument { id, path, name } | null",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldDocument.New" => route_descriptor(
            route,
            "command+value",
            "Create a new empty world document as the active document. Held in memory until saved.",
            vec![route_arg(
                "path",
                "string",
                false,
                "Project-relative path for the new world document.",
            )],
            "object WorldDocument { id, path, name }",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldDocument.Open" => route_descriptor(
            route,
            "command+value",
            "Open a project-relative world document as the active document.",
            vec![route_arg(
                "path",
                "string",
                true,
                "Project-relative path to the .acacia world file to load.",
            )],
            "object WorldDocument { id, path, name }",
            vec!["Errors if no project is open, or the path escapes the project or does not exist."],
        ),
        "Acacia.Editor.World.WorldDocument.Save" => route_descriptor(
            route,
            "command",
            "Save the addressed active world document.",
            vec![route_arg(
                "id",
                "string",
                true,
                "World document id. Must match the active document path.",
            )],
            "command result",
            vec!["Errors when no world document is loaded or the id is not the active document."],
        ),
        "Acacia.Editor.World.WorldDocument.SaveAs" => route_descriptor(
            route,
            "command",
            "Repoint the addressed active world document at a new project-relative path and save it there.",
            vec![
                route_arg(
                    "id",
                    "string",
                    true,
                    "World document id. Must match the active document path.",
                ),
                route_arg(
                    "path",
                    "string",
                    true,
                    "Project-relative destination path for the world document.",
                ),
            ],
            "command result",
            vec!["Errors when no world document is loaded, the id is not active, or the path escapes the project."],
        ),
        "Acacia.Editor.World.WorldDocument.Close" => route_descriptor(
            route,
            "command",
            "Close the addressed active world document and clear the loaded world.",
            vec![route_arg(
                "id",
                "string",
                true,
                "World document id. Must match the active document path.",
            )],
            "command result",
            vec!["Errors when no world document is loaded or the id is not the active document."],
        ),
        "Acacia.Editor.World.WorldDocument.Path" => route_descriptor(
            route,
            "query",
            "Return the project-relative path for the addressed active world document.",
            vec![route_arg(
                "id",
                "string",
                true,
                "World document id. Must match the active document path.",
            )],
            "string",
            vec!["Errors when no world document is loaded or the id is not the active document."],
        ),
        "Acacia.Editor.World.WorldDocument.Name" => route_descriptor(
            route,
            "query",
            "Return the display name for the addressed active world document.",
            vec![route_arg(
                "id",
                "string",
                true,
                "World document id. Must match the active document path.",
            )],
            "string",
            vec!["Errors when no world document is loaded or the id is not the active document."],
        ),
        "Acacia.Editor.World.WorldDocument.IsDirty" => route_descriptor(
            route,
            "query",
            "Return whether the addressed active world document has unsaved authored-node changes.",
            vec![route_arg(
                "id",
                "string",
                true,
                "World document id. Must match the active document path.",
            )],
            "bool",
            vec!["Errors when no world document is loaded or the id is not the active document."],
        ),
        "Acacia.Editor.World.WorldDocument.Roots" => route_descriptor(
            route,
            "query",
            "Return root node ids for the addressed active world document.",
            vec![route_arg(
                "id",
                "string",
                true,
                "World document id. Must match the active document path.",
            )],
            "list<string>",
            vec!["Errors when no world document is loaded or the id is not the active document."],
        ),
        "Acacia.Editor.EditorApplication.RepaintAll" => route_descriptor(
            route,
            "command",
            "Record a repaint request.",
            Vec::new(),
            "no-op command result",
            Vec::new(),
        ),
        "Acacia.Editor.Build.BuildScripts" => route_descriptor(
            route,
            "command",
            "Compile the project's C# scripts with `dotnet build`.",
            Vec::new(),
            "command result",
            vec!["On failure the command message carries the dotnet stdout/stderr so an agent can act on compile diagnostics. Requires the dotnet toolchain."],
        ),
        "Acacia.Editor.Scripting.ScriptReloadState" => route_descriptor(
            route,
            "query",
            "Return the editor script reload lifecycle state, active play-mode script-change policy, and reload lock status.",
            Vec::new(),
            "object: { state, policy, locked }",
            Vec::new(),
        ),
        "Acacia.Editor.Scripting.SetScriptChangePolicy" => route_descriptor(
            route,
            "command+value",
            "Set how Build Scripts completion behaves while play mode has managed scripts loaded.",
            vec![route_arg(
                "policy",
                "string",
                true,
                "ReloadAndContinue, ReloadAfterPlay, or StopPlayAndReload.",
            )],
            "object: { policy, state }",
            Vec::new(),
        ),
        "Acacia.Editor.Scripting.ReloadScripts" => route_descriptor(
            route,
            "command+value",
            "Reload managed scripts inside the active play session using the current built assembly.",
            Vec::new(),
            "object: { mode, message }",
            vec!["Errors when no managed play session is active, reload is locked, or reload/reattach fails."],
        ),
        "Acacia.Editor.Scripting.LockScriptReload" => route_descriptor(
            route,
            "command+value",
            "Lock script reload during an unsafe editor interaction. Build Scripts completion leaves reload pending while locked.",
            Vec::new(),
            "object: { locked }",
            Vec::new(),
        ),
        "Acacia.Editor.Scripting.UnlockScriptReload" => route_descriptor(
            route,
            "command+value",
            "Release one script reload lock acquired by LockScriptReload.",
            Vec::new(),
            "object: { locked }",
            Vec::new(),
        ),
        "Acacia.Editor.Build.BuildPlayer" => route_descriptor(
            route,
            "command",
            "Build a runnable player (game) for the open project by running the `acacia build` pipeline (import assets, pack nodes, generate catalog, compile C# + runtime, link, bundle). Returns the build output directory.",
            vec![
                route_arg(
                    "profile",
                    "string",
                    false,
                    "Build profile: 'dev' (default) or 'release'.",
                ),
                route_arg(
                    "target",
                    "string",
                    false,
                    "Target platform (e.g. linux, windows, web); defaults to the host platform.",
                ),
                route_arg(
                    "headless",
                    "bool",
                    false,
                    "Build a headless / server target (default false).",
                ),
            ],
            "command result; value is the build output summary (the output directory)",
            vec!["Long-running: invokes the cargo + dotnet toolchains as a subprocess. On failure the message carries the build output so an agent can diagnose. Requires the cargo and dotnet toolchains."],
        ),
        "Acacia.Editor.Build.CreateScript" => route_descriptor(
            route,
            "command",
            "Create a new C# script asset (AcaciaScript subclass) from the project template.",
            vec![route_arg(
                "name",
                "string",
                true,
                "Script class name (a valid C# identifier; the `.cs` file is created under assets/scripts).",
            )],
            "command result",
            vec!["The created script must be compiled with BuildScripts before it can be attached."],
        ),
        "Acacia.Editor.Packages.EnginePackages.GetPackages" => route_descriptor(
            route,
            "query",
            "Return the engine package catalog and the open project's requested/resolved package state.",
            Vec::new(),
            "object { requested: list<string>, enabled: list<string>, packages: list<EnginePackage> }",
            vec!["`engine` is required and appears only in the resolved enabled list, never in requested."],
        ),
        "Acacia.Editor.Packages.EnginePackages.SetEnabled" => route_descriptor(
            route,
            "command+value",
            "Replace the open project's requested optional engine packages.",
            vec![route_arg(
                "enabled",
                "list<string>",
                true,
                "Requested optional package IDs. Do not include the required `engine` package.",
            )],
            "object { requested: list<string>, enabled: list<string> }",
            vec!["Validates IDs and dependency closure through the shared engine package catalog before writing acacia.toml."],
        ),
        "Acacia.Editor.Launcher.Launcher.RecentProjects" => route_descriptor(
            route,
            "query",
            "List recent projects known to the launcher service.",
            Vec::new(),
            "list<LauncherProjectInfo>",
            Vec::new(),
        ),
        "Acacia.Editor.Launcher.Launcher.Settings" => route_descriptor(
            route,
            "query",
            "Return launcher defaults such as project directory and theme.",
            Vec::new(),
            "object LauncherSettings",
            Vec::new(),
        ),
        "Acacia.Editor.Launcher.Launcher.ValidateProjectPath" => route_descriptor(
            route,
            "query",
            "Validate whether a filesystem path points at an Acacia project.",
            vec![route_arg("path", "string", true, "Project directory path.")],
            "object LauncherProjectStatus",
            Vec::new(),
        ),
        "Acacia.Editor.Launcher.Launcher.OpenProject" => route_descriptor(
            route,
            "command",
            "Open a project in this headless editor host.",
            vec![route_arg("path", "string", true, "Project directory path.")],
            "object LauncherProjectInfo | null",
            vec!["The CLI --project option runs this route before the requested editor action."],
        ),
        "Acacia.Editor.Launcher.Launcher.CreateProject" => route_descriptor(
            route,
            "command+value",
            "Create a project and open it in this headless editor host.",
            vec![
                route_arg(
                    "path",
                    "string",
                    false,
                    "Full project directory path. Alternative to options.",
                ),
                route_arg(
                    "options",
                    "object { name: string, location: string }",
                    false,
                    "Project name and parent directory. Alternative to path.",
                ),
            ],
            "object LauncherProjectResult",
            vec!["Either path or options is required."],
        ),
        "Acacia.Editor.Launcher.Launcher.RegisterExistingProject" => route_descriptor(
            route,
            "command+value",
            "Add an existing project to the launcher recents list.",
            vec![route_arg("path", "string", true, "Project directory path.")],
            "object LauncherProjectInfo | null",
            Vec::new(),
        ),
        "Acacia.Editor.Launcher.Launcher.RemoveRecentProject" => route_descriptor(
            route,
            "command",
            "Remove a project path from launcher recents.",
            vec![route_arg("path", "string", true, "Project directory path.")],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.Import" => route_descriptor(
            route,
            "command+value",
            "Import one project asset and refresh editor asset state.",
            vec![
                route_arg(
                    "path",
                    "string",
                    true,
                    "Project-relative asset path, with or without assets/ prefix.",
                ),
                route_arg("force", "bool", false, "Force import even if cache is fresh."),
                route_arg(
                    "importerId",
                    "string",
                    false,
                    "Specific importer id from AssetImporterRegistry.GetImporters.",
                ),
            ],
            "string AssetId | null",
            vec!["Returns the imported asset id when import succeeds and the asset can be resolved by path."],
        ),
        #[cfg(feature = "editor-package-acacia-render3d")]
        "Acacia.Editor.Assets.EditorAssets.CreatePrimitiveMesh" => route_descriptor(
            route,
            "command+value",
            "Generate a primitive mesh asset (no modeling tool needed) and import it as a loadable Mesh.",
            vec![
                route_arg(
                    "shape",
                    "string (cube | sphere | plane | capsule)",
                    true,
                    "Primitive shape to generate.",
                ),
                route_arg(
                    "name",
                    "string",
                    true,
                    "Asset file stem; the mesh is written to assets/meshes/<name>.mesh.",
                ),
            ],
            "string AssetId",
            vec!["Set MeshFilter3D.Mesh on a node to the returned id to render the primitive."],
        ),
        #[cfg(feature = "editor-package-acacia-render")]
        "Acacia.Editor.Assets.EditorAssets.CreateMaterial" => route_descriptor(
            route,
            "command+value",
            "Create an unlit material asset and import it as a loadable Material.",
            vec![
                route_arg(
                    "name",
                    "string",
                    true,
                    "Asset file stem; written to assets/materials/<name>.acaciadata.",
                ),
                route_arg(
                    "baseColor",
                    "list<number>[4] (RGBA)",
                    false,
                    "Base color; defaults to white [1,1,1,1].",
                ),
            ],
            "string AssetId",
            vec!["Set MeshRenderer3D.Material on a node to the returned id."],
        ),
        "Acacia.Editor.Assets.EditorAssets.CreateDataAsset" => route_descriptor(
            route,
            "command+value",
            "Create a data asset for a harvested AcaciaData type and import it. The file is a flat TOML document with the type header and one zero-valued line per schema field. Returns the new asset id.",
            vec![
                route_arg(
                    "typeName",
                    "string",
                    true,
                    "Harvested data type's short or fully qualified name; must exist in the built data manifest.",
                ),
                route_arg(
                    "name",
                    "string",
                    true,
                    "Asset file stem; written to assets/data/<name>.acaciadata.",
                ),
            ],
            "string AssetId",
            vec!["Errors if no schema is built, the type is unknown, or assets/data/<name>.acaciadata exists."],
        ),
        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.Assets.EditorAssets.CreateUIDocument" => route_descriptor(
            route,
            "command+value",
            "Create a UI document asset at assets/ui/<name>.html from a default template, and register it. Returns the project-relative path.",
            vec![route_arg(
                "name",
                "string",
                true,
                "Asset file stem; written to assets/ui/<name>.html.",
            )],
            "string path",
            vec!["Errors if the name is invalid or assets/ui/<name>.html already exists."],
        ),
        #[cfg(feature = "editor-package-acacia-animation")]
        "Acacia.Editor.Assets.EditorAssets.CreateAnimationClip" => route_descriptor(
            route,
            "command+value",
            "Create an empty animation-clip asset for the Timeline window at assets/animations/<name>.acaciadata and register it. The clip starts with no skeleton and no tracks. Returns the project-relative path.",
            vec![
                route_arg(
                    "name",
                    "string",
                    true,
                    "Asset file stem; written to assets/animations/<name>.acaciadata.",
                ),
                route_arg("duration", "f64", false, "Clip duration in seconds (default 1.0)."),
                route_arg("sampleRate", "f64", false, "Sample rate in Hz (default 30.0)."),
            ],
            "string path",
            vec!["Errors if the name is invalid or assets/animations/<name>.acaciadata already exists."],
        ),
        #[cfg(feature = "editor-package-acacia-timeline")]
        "Acacia.Editor.Assets.EditorAssets.CreateTimeline" => route_descriptor(
            route,
            "command+value",
            "Create an empty timeline asset for the timeline editor at assets/timelines/<name>.acaciadata.",
            vec![
                route_arg(
                    "name",
                    "string",
                    true,
                    "Asset file stem; written to assets/timelines/<name>.acaciadata.",
                ),
                route_arg(
                    "duration",
                    "f64",
                    false,
                    "Timeline duration in seconds (default 5.0).",
                ),
            ],
            "string path",
            vec![
                "The created file is a typed data asset (type = \"Timeline\") with empty bindings, tracks, markers, and groups.",
                "The Timeline inspector exposes duration editing and read-only counts.",
            ],
        ),
        "Acacia.Editor.Assets.AssetImporterRegistry.GetImporters" => route_descriptor(
            route,
            "query",
            "List built-in asset importers and supported extensions.",
            Vec::new(),
            "list<AssetImporterDescriptor>",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.ManagedAssetImporter.Commit" => route_descriptor(
            route,
            "command+value",
            "Register outputs produced by a managed importer.",
            vec![route_arg(
                "outputs",
                "list<object { asset: string AssetId, path: string, typeName: string }>",
                true,
                "Imported asset outputs to atomically register.",
            )],
            "string AssetId of first output",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.Refresh" => route_descriptor(
            route,
            "command+value",
            "Refresh asset registry state from disk with explicit scan/import behavior.",
            vec![route_arg(
                "options",
                "object { mode: ScanOnly | ImportStale }",
                true,
                "ScanOnly updates registry and lifecycle state. ImportStale also reimports stale assets.",
            )],
            "object { assetCount: i64, staleCount: i64, importedCount: i64 }",
            vec!["The route rejects missing options and unknown modes."],
        ),
        "Acacia.Editor.Assets.EditorAssets.GetFolders" => route_descriptor(
            route,
            "query",
            "List immediate child folders below an asset folder.",
            vec![route_arg(
                "path",
                "string",
                true,
                "Asset folder path. Empty string means asset root.",
            )],
            "list<AssetFolderInfo>",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.GetAssets" => route_descriptor(
            route,
            "query",
            "List assets directly inside one asset folder.",
            vec![route_arg(
                "folder",
                "string",
                true,
                "Asset folder path. Empty string means asset root.",
            )],
            "list<AssetInfo>",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.GetAsset" => route_descriptor(
            route,
            "query",
            "Get one asset by id.",
            vec![route_arg("id", "string AssetId", true, "Asset id.")],
            "object AssetInfo",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.GetAssetAtPath" => route_descriptor(
            route,
            "query",
            "Get one asset by project-relative path.",
            vec![route_arg("path", "string", true, "Asset path.")],
            "object AssetInfo | null",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.GetPath" => route_descriptor(
            route,
            "query",
            "Resolve an asset id to its project-relative path.",
            vec![route_arg("id", "string AssetId", true, "Asset id.")],
            "string",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.Search" => route_descriptor(
            route,
            "query",
            "Search imported asset registry entries.",
            vec![route_arg(
                "query",
                "object { text?: string, folder?: string, typeName?: string, labels?: list<string> }",
                false,
                "Structured search query.",
            )],
            "object { totalCount: u64, assets: list<AssetInfo> }",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.GetPreview" => route_descriptor(
            route,
            "query",
            "Return preview metadata for one asset.",
            vec![route_arg("id", "string AssetId", true, "Asset id.")],
            "object AssetPreview",
            vec!["Image assets return source dimensions and a null texture until the managed texture bridge exists; non-image assets return zero dimensions and null texture."],
        ),
        "Acacia.Editor.Assets.EditorAssets.GetDependencies" => route_descriptor(
            route,
            "query",
            "Return direct dependencies and reverse dependents for one asset.",
            vec![route_arg("id", "string AssetId", true, "Asset id.")],
            "object AssetDependencyInfo",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.Reimport" => route_descriptor(
            route,
            "command+value",
            "Reimport one registered asset by id.",
            vec![route_arg("id", "string AssetId", true, "Asset id.")],
            "string AssetId",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.Rename" => route_descriptor(
            route,
            "command",
            "Rename one registered asset file.",
            vec![
                route_arg("id", "string AssetId", true, "Asset id."),
                route_arg("newName", "string", true, "New filename."),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.Move" => route_descriptor(
            route,
            "command",
            "Move one registered asset to another asset folder.",
            vec![
                route_arg("id", "string AssetId", true, "Asset id."),
                route_arg("targetFolder", "string", true, "Destination asset folder."),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.Delete" => route_descriptor(
            route,
            "command",
            "Delete one registered asset.",
            vec![route_arg("id", "string AssetId", true, "Asset id.")],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.CreateFolder" => route_descriptor(
            route,
            "command",
            "Create an asset folder.",
            vec![
                route_arg("parent", "string", true, "Parent asset folder."),
                route_arg("name", "string", true, "New folder name."),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.DeleteFolder" => route_descriptor(
            route,
            "command",
            "Delete an empty asset folder.",
            vec![route_arg("path", "string", true, "Asset folder path.")],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.GetLabels" => route_descriptor(
            route,
            "query",
            "Get labels assigned to one asset.",
            vec![route_arg("id", "string AssetId", true, "Asset id.")],
            "list<string>",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.SetLabels" => route_descriptor(
            route,
            "command",
            "Replace labels assigned to one asset.",
            vec![
                route_arg("id", "string AssetId", true, "Asset id."),
                route_arg("labels", "list<string>", true, "Labels to assign."),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Assets.EditorAssets.SetField" => route_descriptor(
            route,
            "command",
            "Edit one editable parameter of an asset (currently material sources).",
            vec![
                route_arg("id", "string AssetId", true, "Asset id."),
                route_arg(
                    "field",
                    "string",
                    true,
                    "Field key (the inspector 'Material' row's field_key, equal to the TOML key).",
                ),
                route_arg("value", "string", true, "Serialized field value."),
            ],
            "command result",
            vec!["Errors when the asset is not an editable material, the field is unknown, or the value is invalid. Journaled for undo/redo and reimports the asset."],
        ),
        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.UI.UIDocuments.SetElementField" => route_descriptor(
            route,
            "command",
            "Edit one field of a UIDocument element identified by its required data-acacia-id.",
            vec![
                route_arg("asset", "string AssetId", true, "UIDocument asset id."),
                route_arg(
                    "element",
                    "string",
                    true,
                    "Stable element id from the data-acacia-id attribute.",
                ),
                route_arg(
                    "field",
                    "string",
                    true,
                    "Element field: text, class, style, or attr:<name>.",
                ),
                route_arg("value", "string", true, "Serialized field value."),
            ],
            "command result",
            vec!["Errors when the asset is not a UIDocument source, the document lacks stable element ids, the element is missing, the field is unsupported, or the markup cannot be parsed. Journaled for undo/redo and reimports the asset."],
        ),
        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.UI.UIDocuments.SetStylesheetField" => route_descriptor(
            route,
            "command",
            "Edit one selector or declaration value in a project-local CSS file linked from a UIDocument.",
            vec![
                route_arg("asset", "string AssetId", true, "UIDocument asset id."),
                route_arg(
                    "href",
                    "string",
                    true,
                    "Stylesheet href exactly as authored in the UIDocument link tag.",
                ),
                route_arg(
                    "field",
                    "string",
                    true,
                    "Stylesheet field: selector:<rule> or decl:<rule>:<declaration>.",
                ),
                route_arg("value", "string", true, "Serialized selector or declaration value."),
            ],
            "command result",
            vec!["Errors when the asset is not a UIDocument source, the href is not a project-local .css file, the stylesheet is missing, the field is unsupported, or the CSS source cannot be edited. Journaled for undo/redo and reimports the owning UIDocument asset."],
        ),
        "Acacia.Editor.Assets.CssAssets.SetStylesheetField" => route_descriptor(
            route,
            "command",
            "Edit one selector or declaration value in a standalone CSS asset.",
            vec![
                route_arg("asset", "string AssetId", true, "CSS asset id."),
                route_arg(
                    "field",
                    "string",
                    true,
                    "Stylesheet field: selector:<rule> or decl:<rule>:<declaration>.",
                ),
                route_arg("value", "string", true, "Serialized selector or declaration value."),
            ],
            "command result",
            vec!["Errors when the asset is not a standalone .css asset, the field is unsupported, or the CSS source cannot be edited. Journaled for undo/redo and reimports the CSS asset."],
        ),
        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.UI.UIDocuments.SetStyleProperty" => route_descriptor(
            route,
            "command",
            "Set one CSS property for a UIDocument element identified by its required data-acacia-id.",
            vec![
                route_arg("asset", "string AssetId", true, "UIDocument asset id."),
                route_arg(
                    "element",
                    "string",
                    true,
                    "Stable element id from the data-acacia-id attribute.",
                ),
                route_arg(
                    "property",
                    "string",
                    true,
                    "CSS property name, for example width or background-color.",
                ),
                route_arg("value", "string", true, "Serialized CSS value."),
            ],
            "command result",
            vec!["Resolves the element's active declaration and edits that source: inline style, embedded <style>, or linked project-local .css. If the property is missing, creates an explicit #id rule in the last editable stylesheet source. Errors when the element is missing, the property/value is invalid, or the element lacks an id needed for a new explicit rule. Journaled for undo/redo and reimports the owning UIDocument asset."],
        ),
        "Acacia.Editor.Assets.NodeAssets.SetNodeField" => route_descriptor(
            route,
            "command",
            "Edit one local node field inside a Node asset source file.",
            vec![
                route_arg("asset", "string AssetId", true, "Node asset id."),
                route_arg("node", "string NodeId", true, "Local node id inside the asset."),
                route_arg(
                    "field",
                    "string",
                    true,
                    "Node field: name, active, or order.",
                ),
                route_arg("value", "string", true, "Serialized field value."),
            ],
            "command result",
            vec!["Errors when the asset is not a Node asset source, the node is missing, the field is unsupported, or the value is invalid. Journaled for undo/redo and reimports the asset."],
        ),
        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.UI.UIDocuments.InsertElementTemplate" => route_descriptor(
            route,
            "command+value",
            "Insert one authored HTML/CSS UI element template into a UIDocument. The inserted element receives an explicit data-acacia-id and the matching CSS class/style block.",
            vec![
                route_arg("asset", "string AssetId", true, "UIDocument asset id."),
                route_arg(
                    "parent",
                    "string",
                    false,
                    "Parent data-acacia-id. Empty or omitted inserts under <body>.",
                ),
                route_arg(
                    "template",
                    "string",
                    true,
                    "Template key: panel, label, button, image, or video.",
                ),
            ],
            "string inserted data-acacia-id",
            vec!["Errors when the asset is not a UIDocument source, the document lacks stable element ids, the parent element is missing, the template key is unknown, or the markup cannot be parsed. Journaled for undo/redo and reimports the asset."],
        ),
        #[cfg(feature = "editor-package-acacia-ui")]
        "Acacia.Editor.UI.UIDocuments.PrepareAuthoringIds" => route_descriptor(
            route,
            "command",
            "Explicitly rewrite an imported UIDocument source to add stable data-acacia-id attributes for strict hierarchy authoring.",
            vec![route_arg("asset", "string AssetId", true, "UIDocument asset id.")],
            "command result",
            vec!["Errors when the asset is not a UIDocument source, existing data-acacia-id values are duplicated, or the markup cannot be parsed. Journaled for undo/redo and reimports the asset."],
        ),
        "Acacia.Editor.Assets.EditorAssets.StartAssetEditing"
        | "Acacia.Editor.Assets.EditorAssets.StopAssetEditing" => route_descriptor(
            route,
            "command",
            "Record an asset-editing batch boundary.",
            Vec::new(),
            "no-op command result",
            Vec::new(),
        ),
        "Acacia.Editor.Undo.EditorUndo.CanUndo" => route_descriptor(
            route,
            "query",
            "Return whether undo is available.",
            Vec::new(),
            "bool",
            Vec::new(),
        ),
        "Acacia.Editor.Undo.EditorUndo.CanRedo" => route_descriptor(
            route,
            "query",
            "Return whether redo is available.",
            Vec::new(),
            "bool",
            Vec::new(),
        ),
        "Acacia.Editor.Undo.EditorUndo.NextUndoLabel" => route_descriptor(
            route,
            "query",
            "Return the next undo command label.",
            Vec::new(),
            "string | null",
            Vec::new(),
        ),
        "Acacia.Editor.Undo.EditorUndo.NextRedoLabel" => route_descriptor(
            route,
            "query",
            "Return the next redo command label.",
            Vec::new(),
            "string | null",
            Vec::new(),
        ),
        "Acacia.Editor.Undo.EditorUndo.Undo" => route_descriptor(
            route,
            "command",
            "Run one undo operation.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Undo.EditorUndo.Redo" => route_descriptor(
            route,
            "command",
            "Run one redo operation.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.World.Selection.Nodes" => route_descriptor(
            route,
            "query",
            "Return selected world nodes.",
            Vec::new(),
            "list<string NodeId>",
            Vec::new(),
        ),
        "Acacia.Editor.World.Selection.Active" => route_descriptor(
            route,
            "query",
            "Return the active selected world node.",
            Vec::new(),
            "string NodeId | null",
            Vec::new(),
        ),
        "Acacia.Editor.World.Selection.Set" => route_descriptor(
            route,
            "command",
            "Set world-node selection.",
            vec![
                route_arg("node", "string NodeId", false, "Node to select."),
                route_arg(
                    "nodes",
                    "list<string NodeId>",
                    false,
                    "Node list; first item becomes active.",
                ),
            ],
            "command result",
            vec!["Either node or nodes is required. Empty input is treated as success/no-op."],
        ),
        "Acacia.Editor.World.Selection.Clear" => route_descriptor(
            route,
            "command",
            "Clear world-node selection.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldNodes.GetRootNodes" => route_descriptor(
            route,
            "query",
            "List root world nodes.",
            Vec::new(),
            "list<WorldNodeInfo>",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldNodes.GetChildren" => route_descriptor(
            route,
            "query",
            "List direct children for a world node.",
            vec![route_arg("node", "string NodeId", true, "Parent node id.")],
            "list<WorldNodeInfo>",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldNodes.GetNode" => route_descriptor(
            route,
            "query",
            "Get one world node by id.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "object WorldNodeInfo",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldNodes.Rename" => route_descriptor(
            route,
            "command",
            "Rename a world node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg("name", "string", true, "New node name."),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldNodes.CreateNode" => route_descriptor(
            route,
            "command+value",
            "Create a world node.",
            vec![route_arg(
                "options",
                "object { name?: string, parent?: string NodeId, transform?: EditorTransform, \
                 dimension: \"general\" | \"2d\" | \"3d\" }",
                true,
                "Structured create options. Omit 'parent' (or pass null) to create at the top \
                 level of the open node file; pass a node id to create under it (placement is \
                 deterministic and never depends on the current selection). 'dimension' is \
                 required and pins the new node's kind. \
                 A general node has no transform, so combining dimension='general' with a \
                 transform is an error.",
            )],
            "string NodeId | null",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldNodes.Duplicate" => route_descriptor(
            route,
            "command+value",
            "Duplicate a world node.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "string NodeId | null",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldNodes.Delete" => route_descriptor(
            route,
            "command",
            "Delete a world node.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldNodes.Reparent" => route_descriptor(
            route,
            "command",
            "Move a world node under a new parent or to root.",
            vec![
                route_arg("node", "string NodeId", true, "Child node id."),
                route_arg("newParent", "string NodeId | omitted", false, "New parent node id. Omit to move to root."),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldNodes.Reorder" => route_descriptor(
            route,
            "command",
            "Set a world node sibling index.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg("siblingIndex", "i32", true, "New sibling index."),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldNodes.SetEnabled" => route_descriptor(
            route,
            "command",
            "Set world node enabled state.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg("enabled", "bool", true, "New enabled state."),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldNodes.GetTransform2D" => route_descriptor(
            route,
            "query",
            "Get a 2D world node transform.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "object EditorTransform2D { position: vec2, rotation: f32, scale: vec2 }",
            vec![
                "Strictly 2D. A 3D node must use GetTransform3D. A general node has no transform \
                 of any kind and is a State error.",
            ],
        ),
        "Acacia.Editor.World.WorldNodes.SetTransform2D" => route_descriptor(
            route,
            "command",
            "Set a 2D world node transform.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "transform",
                    "object { position: vec2, rotation: f32, scale: vec2 }",
                    true,
                    "Structured transform. All fields are required.",
                ),
            ],
            "command result",
            vec![
                "Strictly 2D. A 3D node must use SetTransform3D. A general node has no transform \
                 of any kind and is a State error that writes nothing.",
            ],
        ),
        "Acacia.Editor.World.WorldNodes.GetTransform3D" => route_descriptor(
            route,
            "query",
            "Get a 3D world node transform.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "object EditorTransform { position: vec3, rotation: quat, scale: vec3 }",
            vec![
                "Strictly 3D. A 2D node must use GetTransform2D. A general node has no transform \
                 of any kind and is a State error.",
            ],
        ),
        "Acacia.Editor.World.WorldNodes.SetTransform3D" => route_descriptor(
            route,
            "command",
            "Set a 3D world node transform.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "transform",
                    "object { position: vec3, rotation: quat, scale: vec3 }",
                    true,
                    "Structured transform. All fields are required.",
                ),
            ],
            "command result",
            vec![
                "Strictly 3D. A 2D node must use SetTransform2D. A general node has no transform \
                 of any kind and is a State error that writes nothing.",
            ],
        ),
        "Acacia.Editor.World.WorldNodes.FindByName" => route_descriptor(
            route,
            "query",
            "Find the first world node with a name.",
            vec![route_arg("name", "string", true, "Node name.")],
            "string NodeId | null",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.Inspect" => route_descriptor(
            route,
            "query",
            "Return inspector context for one or more world nodes.",
            vec![
                route_arg("node", "string NodeId", false, "Single target node."),
                route_arg("nodes", "list<string NodeId>", false, "Multiple target nodes."),
            ],
            // The `scripts` entry carries each attached script's descriptor-driven
            // field model (`manifestKnown` plus a `properties` list of
            // {schema, value}) alongside the raw `fields` table, so an agent reads
            // back the same typed fields the inspector renders.
            "object InspectorContext",
            vec!["Either node or nodes is required."],
        ),
        "Acacia.Editor.Inspection.Inspector.GetComponentSchemas" => route_descriptor(
            route,
            "query",
            "List schemas for components attached to one node.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "list<ComponentSchema>",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.GetAttachableComponents" => route_descriptor(
            route,
            "query",
            "List authoring components that may be attached to one node.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "list<ComponentSchema>",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.AttachComponent" => route_descriptor(
            route,
            "command",
            "Attach a component to one node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "componentType",
                    "string | object { stableId?: string, displayName?: string }",
                    true,
                    "Component descriptor key/name/id/display name.",
                ),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.RemoveComponent" => route_descriptor(
            route,
            "command",
            "Remove a component from one node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "componentType",
                    "string | object { stableId?: string, displayName?: string }",
                    true,
                    "Component descriptor key/name/id/display name.",
                ),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.GetAttachableScripts" => route_descriptor(
            route,
            "query",
            "List compiled C# script types that may be attached to one node.",
            vec![route_arg("node", "string NodeId", true, "Node id.")],
            "list<string>",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.AttachScript" => route_descriptor(
            route,
            "command",
            "Attach a compiled C# script (AcaciaScript subclass) to one node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "script",
                    "string",
                    true,
                    "Compiled script full name or unambiguous short name; resolved against behavior_manifest.json.",
                ),
            ],
            "command result",
            vec!["The runtime instantiates and ticks the script on play; the script must be compiled (BuildScripts) to run."],
        ),
        "Acacia.Editor.Inspection.Inspector.DetachScript" => route_descriptor(
            route,
            "command",
            "Detach a C# script from one node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "script",
                    "string",
                    true,
                    "Attached script key or a fully-qualified name whose short form matches.",
                ),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.SetScriptEnabled" => route_descriptor(
            route,
            "command",
            "Enable or disable an attached C# script on one node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "script",
                    "string",
                    true,
                    "Attached script key or a fully-qualified name whose short form matches.",
                ),
                route_arg(
                    "enabled",
                    "bool",
                    true,
                    "Whether the script should instantiate during play.",
                ),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.GetValue" => route_descriptor(
            route,
            "query",
            "Read a typed inspector property value.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "componentType",
                    "string | object { stableId?: string, displayName?: string }",
                    true,
                    "Component descriptor key/name/id/display name.",
                ),
                route_arg(
                    "path",
                    "string | object { value: string }",
                    true,
                    "Property path.",
                ),
            ],
            "object PropertyValue",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.SetValue" => route_descriptor(
            route,
            "command",
            "Write a typed inspector property value.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "componentType",
                    "string | object { stableId?: string, displayName?: string }",
                    true,
                    "Component descriptor key/name/id/display name.",
                ),
                route_arg(
                    "path",
                    "string | object { value: string }",
                    true,
                    "Property path.",
                ),
                route_arg(
                    "value",
                    "string | bool | number | object PropertyValue",
                    true,
                    "New property value.",
                ),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.ArrayEdit" => route_descriptor(
            route,
            "command",
            "Insert, remove, or reorder an element of an array field on a node's component. The path addresses the array (e.g. `waypoints` or `groups[0].items`); inserts append a default-valued element typed from the array's element type.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "componentType",
                    "string | object",
                    true,
                    "Component descriptor key/name/id/display name.",
                ),
                route_arg("path", "string", true, "Path to the array field."),
                route_arg("op", "string", true, "One of 'insert', 'remove', 'move'."),
                route_arg("index", "u64", false, "Element index for 'remove'."),
                route_arg("from", "u64", false, "Source index for 'move'."),
                route_arg("to", "u64", false, "Destination index for 'move'."),
            ],
            "command result",
            vec!["Errors when the path does not point to an array, an index is out of bounds, or the node is a node instance."],
        ),
        "Acacia.Editor.Inspection.Inspector.ResetComponent" => route_descriptor(
            route,
            "command",
            "Reset one component to descriptor defaults.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg(
                    "componentType",
                    "string | object { stableId?: string, displayName?: string }",
                    true,
                    "Component descriptor key/name/id/display name.",
                ),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.RevertProperty" => route_descriptor(
            route,
            "command",
            "Revert one overridden node instance property to the node-asset baseline.",
            vec![
                route_arg("node", "string NodeId", true, "Node id (instance root or descendant)."),
                route_arg(
                    "componentType",
                    "string | object { stableId?: string, displayName?: string }",
                    true,
                    "Component descriptor key/name/id/display name.",
                ),
                route_arg("path", "string", true, "Field name."),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.Inspector.RevertAll" => route_descriptor(
            route,
            "command",
            "Revert all overrides on the node instance owning the node.",
            vec![route_arg(
                "node",
                "string NodeId",
                true,
                "Node id (instance root or descendant).",
            )],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.World.NodeAssets.Instantiate" => route_descriptor(
            route,
            "command",
            "Instantiate a node asset as a new world node.",
            vec![
                route_arg("nodeAssetPath", "string", true, "Node asset source path."),
                route_arg(
                    "parent",
                    "string NodeId",
                    false,
                    "Omit (or pass null) to create at the top level of the open node file; pass a \
                     node id to create under it. Placement is deterministic and never depends on \
                     the current selection.",
                ),
            ],
            "string NodeId",
            Vec::new(),
        ),
        "Acacia.Editor.World.NodeAssets.CreateNodeAsset" => route_descriptor(
            route,
            "command",
            "Save the subtree rooted at a node as a reusable node asset under assets/node-assets/.",
            vec![
                route_arg("node", "string NodeId", true, "The node whose subtree becomes the node asset root."),
                route_arg("name", "string", true, "Node asset name (a single path segment, no extension)."),
            ],
            "command result; value is the new node asset's project-relative path",
            vec!["Errors if the node is unknown, the name is invalid, or assets/node-assets/<name>.acacia already exists."],
        ),
        "Acacia.Editor.Inspection.InspectorEditorRegistry.Register" => route_descriptor(
            route,
            "command",
            "Register an inspector editor descriptor.",
            vec![route_arg(
                "descriptor",
                "object { id: string, componentType: string|object, displayName?: string, priority?: i64 }",
                true,
                "Inspector editor descriptor.",
            )],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Inspection.InspectorEditorRegistry.GetRegisteredEditors" => {
            route_descriptor(
                route,
                "query",
                "List registered inspector editor descriptors.",
                Vec::new(),
                "list<InspectorEditorDescriptor>",
                Vec::new(),
            )
        }
        "Acacia.Editor.World.WorldInspector.SetComponentField" => route_descriptor(
            route,
            "command",
            "Set a raw component field string on a world node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg("componentType", "string", true, "Component type."),
                route_arg("field", "string", true, "Field name."),
                route_arg("value", "string", true, "Serialized field value."),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.World.WorldInspector.SetScriptField" => route_descriptor(
            route,
            "command",
            "Set a raw script field string on a world node.",
            vec![
                route_arg("node", "string NodeId", true, "Node id."),
                route_arg("scriptName", "string", true, "Script name."),
                route_arg("field", "string", true, "Field name."),
                route_arg("value", "string", true, "Serialized field value."),
            ],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Diagnostics.EditorConsole.GetEntries" => route_descriptor(
            route,
            "query",
            "Read editor console entries.",
            vec![route_arg(
                "filter",
                "object { minimumLevel?: string, search?: string, category?: string, includeCollapsed?: bool }",
                false,
                "Console entry filter.",
            )],
            "list<ConsoleLogEntry>",
            Vec::new(),
        ),
        "Acacia.Editor.Diagnostics.EditorConsole.Clear" => route_descriptor(
            route,
            "command",
            "Clear editor console entries.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Diagnostics.EditorConsole.SetErrorPauseEnabled" => route_descriptor(
            route,
            "command",
            "Set whether PlayMode pauses when the runtime logs an error.",
            vec![route_arg("enabled", "bool", true, "Error-pause enabled state.")],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Diagnostics.EditorConsole.SetCollapseEnabled" => route_descriptor(
            route,
            "command",
            "Set whether console duplicate collapse is enabled.",
            vec![route_arg("enabled", "bool", true, "Collapse enabled state.")],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Diagnostics.EditorConsole.SetClearOnPlay" => route_descriptor(
            route,
            "command",
            "Set whether the console clears when entering play mode.",
            vec![route_arg("enabled", "bool", true, "Clear-on-play state.")],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Diagnostics.EditorConsole.Execute" => route_descriptor(
            route,
            "command+value",
            "Execute an editor console command line.",
            vec![route_arg(
                "commandLine",
                "string",
                true,
                "Console command line.",
            )],
            "object ConsoleCommandResult",
            Vec::new(),
        ),
        "Acacia.Editor.Diagnostics.EditorConsole.GetCommands" => route_descriptor(
            route,
            "query",
            "List available editor console commands.",
            Vec::new(),
            "list<ConsoleCommand>",
            Vec::new(),
        ),
        "Acacia.Editor.Service.Jobs.EnqueueImportAsset" => route_descriptor(
            route,
            "command+value",
            "Create an import-asset job without running it.",
            vec![
                route_arg("path", "string", true, "Project-relative asset path."),
                route_arg("label", "string", false, "Optional job label."),
            ],
            "u64 EditorJobId",
            vec!["Call Acacia.Editor.Service.Jobs.Run with the returned id, or RunNext to run the oldest queued job."],
        ),
        "Acacia.Editor.Service.Jobs.RunNext" => route_descriptor(
            route,
            "command",
            "Run the next queued editor service job.",
            Vec::new(),
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Service.Jobs.Run" => route_descriptor(
            route,
            "command",
            "Run a specific editor service job.",
            vec![route_arg("id", "u64", true, "Editor job id.")],
            "command result",
            Vec::new(),
        ),
        "Acacia.Editor.Service.Jobs.List" => route_descriptor(
            route,
            "query",
            "List queued/completed editor service jobs.",
            Vec::new(),
            "list<EditorJobSnapshot>",
            Vec::new(),
        ),
        _ => return None,
    };
    Some(descriptor)
}

fn route_descriptor(
    route: &str,
    kind: &'static str,
    description: &'static str,
    arguments: Vec<EditorHostValue>,
    returns: &'static str,
    notes: Vec<&'static str>,
) -> EditorHostValue {
    let expects_result = kind != "command";
    object([
        ("api", route.to_string().into()),
        ("routeId", route.to_string().into()),
        ("protocolVersion", EDITOR_PROTOCOL_VERSION.into()),
        ("schemaVersion", EDITOR_ROUTE_SCHEMA_VERSION.into()),
        ("kind", kind.into()),
        ("description", description.into()),
        (
            "lifecycle",
            object([
                ("stability", "stable".into()),
                ("since", "0.1.0".into()),
                ("deprecated", false.into()),
                ("replacedBy", EditorHostValue::Null),
            ]),
        ),
        (
            "request",
            object([
                ("api", route.to_string().into()),
                ("expectsResult", expects_result.into()),
                ("arguments", EditorHostValue::List(arguments)),
            ]),
        ),
        (
            "response",
            object([
                ("value", returns.into()),
                (
                    "error",
                    "null on success; otherwise object { kind: string, message: string }".into(),
                ),
                ("message", "string command/status message".into()),
                ("refreshHints", "list<string>".into()),
            ]),
        ),
        (
            "notes",
            EditorHostValue::List(
                notes
                    .into_iter()
                    .map(|note| note.to_string().into())
                    .collect(),
            ),
        ),
    ])
}

fn validate_route_descriptor_contract(descriptors: &[EditorHostValue]) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    let mut route_ids = BTreeMap::<String, usize>::new();

    for (index, descriptor) in descriptors.iter().enumerate() {
        let Some(fields) = host_object_fields(descriptor) else {
            errors.push(format!("descriptor {index} is not an object"));
            continue;
        };

        let api = match host_string_field(fields, "api") {
            Some(api) if !api.is_empty() => api,
            _ => {
                errors.push(format!("descriptor {index} is missing api"));
                ""
            }
        };
        let route_id = match host_string_field(fields, "routeId") {
            Some(route_id) if !route_id.is_empty() => {
                *route_ids.entry(route_id.to_string()).or_insert(0) += 1;
                route_id
            }
            _ => {
                errors.push(format!("descriptor {index} is missing routeId"));
                ""
            }
        };
        if !api.is_empty() && !route_id.is_empty() && route_id != api {
            errors.push(format!(
                "descriptor {index} routeId {route_id:?} does not match api {api:?}"
            ));
        }

        match host_string_field(fields, "protocolVersion") {
            Some(EDITOR_PROTOCOL_VERSION) => {}
            Some(version) => errors.push(format!(
                "descriptor {index} protocolVersion {version:?} is unsupported"
            )),
            None => errors.push(format!("descriptor {index} is missing protocolVersion")),
        }
        match host_u64_field(fields, "schemaVersion") {
            Some(EDITOR_ROUTE_SCHEMA_VERSION) => {}
            Some(version) => errors.push(format!(
                "descriptor {index} schemaVersion {version} is unsupported"
            )),
            None => errors.push(format!("descriptor {index} is missing schemaVersion")),
        }

        let Some(lifecycle) = fields.get("lifecycle").and_then(host_object_fields) else {
            errors.push(format!("descriptor {index} is missing lifecycle"));
            continue;
        };
        match host_string_field(lifecycle, "stability") {
            Some("stable" | "experimental" | "deprecated") => {}
            Some(stability) => errors.push(format!(
                "descriptor {index} lifecycle stability {stability:?} is unsupported"
            )),
            None => errors.push(format!("descriptor {index} lifecycle is missing stability")),
        }
        if host_string_field(lifecycle, "since").is_none() {
            errors.push(format!("descriptor {index} lifecycle is missing since"));
        }
        if host_bool_field(lifecycle, "deprecated").is_none() {
            errors.push(format!(
                "descriptor {index} lifecycle is missing deprecated"
            ));
        }
        if !lifecycle.contains_key("replacedBy") {
            errors.push(format!(
                "descriptor {index} lifecycle is missing replacedBy"
            ));
        }
    }

    for (route_id, count) in route_ids {
        if count > 1 {
            errors.push(format!(
                "duplicate routeId {route_id:?} appears {count} times"
            ));
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn host_object_fields(value: &EditorHostValue) -> Option<&BTreeMap<String, EditorHostValue>> {
    match value {
        EditorHostValue::Object(fields) => Some(fields),
        _ => None,
    }
}

fn host_string_field<'a>(
    fields: &'a BTreeMap<String, EditorHostValue>,
    name: &str,
) -> Option<&'a str> {
    fields.get(name).and_then(EditorHostValue::as_str)
}

fn host_u64_field(fields: &BTreeMap<String, EditorHostValue>, name: &str) -> Option<u64> {
    fields.get(name).and_then(EditorHostValue::as_u64)
}

fn host_bool_field(fields: &BTreeMap<String, EditorHostValue>, name: &str) -> Option<bool> {
    fields.get(name).and_then(EditorHostValue::as_bool)
}

fn route_arg(
    name: &'static str,
    ty: &'static str,
    required: bool,
    description: &'static str,
) -> EditorHostValue {
    object([
        ("name", name.into()),
        ("type", ty.into()),
        ("required", required.into()),
        ("description", description.into()),
    ])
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
mod tests {
    use super::*;
    use crate::state::EditorState;
    use acacia_api_desc::{
        ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension,
        DescriptorKey, DescriptorManifest, DescriptorValue, FieldDescriptor, FieldType,
    };
    use acacia_node::NodeFile;
    use std::path::Path;

    #[derive(Debug)]
    struct LogPlayBackend {
        step_logs: Vec<PlayLog>,
        active: bool,
    }

    impl LogPlayBackend {
        fn new(step_logs: Vec<PlayLog>) -> Self {
            Self {
                step_logs,
                active: false,
            }
        }
    }

    impl PlayModeBackend for LogPlayBackend {
        fn set_viewport_size(
            &mut self,
            _width: u32,
            _height: u32,
        ) -> Result<(), crate::play::PlayError> {
            Ok(())
        }

        fn enter(
            &mut self,
            _world: &NodeFile,
            _project_root: &Path,
        ) -> Result<PlayStepResult, crate::play::PlayError> {
            self.active = true;
            Ok(PlayStepResult::default())
        }

        fn step(&mut self, _frames: u32) -> Result<PlayStepResult, crate::play::PlayError> {
            Ok(PlayStepResult {
                frame: 1,
                logs: self.step_logs.clone(),
            })
        }

        fn exit(&mut self) -> Result<(), crate::play::PlayError> {
            self.active = false;
            Ok(())
        }

        fn snapshot(&self) -> Result<NodeFile, crate::play::PlayError> {
            Err(crate::play::PlayError::NotActive)
        }

        fn is_active(&self) -> bool {
            self.active
        }

        fn scripts_loaded(&self) -> bool {
            false
        }
    }

    fn test_node_file(nodes: Vec<acacia_node::NodeData>) -> acacia_node::NodeFile {
        acacia_node::NodeFile {
            header: acacia_node::NodeHeader {
                id: uuid::Uuid::from_u128(0xfeed),
                name: "TestWorld".to_string(),
                format_version: 1,
                settings: acacia_node::NodeSettings::default(),
            },
            nodes,
        }
    }

    fn test_node_2d(id: uuid::Uuid, name: &str, position: [f32; 2]) -> acacia_node::NodeData {
        acacia_node::NodeData {
            id,
            name: name.to_string(),
            order: 0,
            parent: None,
            dimension: Some("2d".to_string()),
            transform_3d: None,
            transform_2d: Some(acacia_node::Transform2DData {
                position,
                rotation: 0.0,
                scale: [1.0, 1.0],
            }),
            components: toml::Table::new(),
            scripts: toml::Table::new(),
            instance: None,
            overrides: None,
        }
    }

    fn test_node_3d(id: uuid::Uuid, name: &str, position: [f32; 3]) -> acacia_node::NodeData {
        acacia_node::NodeData {
            id,
            name: name.to_string(),
            order: 0,
            parent: None,
            dimension: Some("3d".to_string()),
            transform_3d: Some(acacia_node::Transform3DData {
                position,
                rotation: [0.0, 0.0, 0.0, 1.0],
                scale: [1.0, 1.0, 1.0],
            }),
            transform_2d: None,
            components: toml::Table::new(),
            scripts: toml::Table::new(),
            instance: None,
            overrides: None,
        }
    }

    #[test]
    fn overlay_live_transforms_matches_by_id_for_2d_even_with_duplicate_names() {
        let id = uuid::Uuid::from_u128(0x101);
        let other = uuid::Uuid::from_u128(0x202);
        let mut authored = test_node_file(vec![
            test_node_2d(id, "Player", [0.0, 0.0]),
            test_node_2d(other, "Player", [9.0, 9.0]),
        ]);
        let live = test_node_file(vec![
            test_node_2d(other, "Player", [8.0, 8.0]),
            test_node_2d(id, "Player", [4.0, 5.0]),
        ]);

        overlay_live_transforms(&mut authored, &live);

        assert_eq!(
            authored.nodes[0].transform_2d.as_ref().unwrap().position,
            [4.0, 5.0]
        );
        assert_eq!(
            authored.nodes[1].transform_2d.as_ref().unwrap().position,
            [8.0, 8.0]
        );
    }

    #[test]
    fn overlay_live_transforms_matches_by_id_for_3d() {
        let id = uuid::Uuid::from_u128(0x303);
        let mut authored = test_node_file(vec![test_node_3d(id, "Camera", [0.0, 0.0, 0.0])]);
        let live = test_node_file(vec![test_node_3d(id, "Camera", [1.0, 2.0, 3.0])]);

        overlay_live_transforms(&mut authored, &live);

        assert_eq!(
            authored.nodes[0].transform_3d.as_ref().unwrap().position,
            [1.0, 2.0, 3.0]
        );
    }

    fn audio_listener_host() -> (EditorHost, String) {
        let mut descriptor = ComponentDescriptor::new(
            DescriptorKey::new("acacia.audio.AudioListener").unwrap(),
            "AudioListener",
            "Audio Listener",
            ComponentCategory::Audio,
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        );
        descriptor
            .fields
            .push(FieldDescriptor::new("volume", "Volume", FieldType::F32));
        let mut manifest = DescriptorManifest::new();
        manifest.components.push(descriptor);
        let mut emitter = ComponentDescriptor::new(
            DescriptorKey::new("acacia.audio.AudioEmitter").unwrap(),
            "AudioEmitter",
            "Audio Emitter",
            ComponentCategory::Audio,
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        );
        let mut gain = FieldDescriptor::new("gain", "Gain", FieldType::F32);
        gain.default_value = Some(DescriptorValue::new(0.75));
        emitter.fields.push(gain);
        manifest.components.push(emitter);

        let node_id = uuid::Uuid::new_v4().to_string();
        let mut node = Node::new(node_id.clone(), "Audio Core");
        let mut listener = toml::Table::new();
        listener.insert("volume".to_string(), toml::Value::Float(1.0));
        node.components
            .insert("AudioListener".to_string(), toml::Value::Table(listener));

        let mut state = EditorState::default();
        state.set_component_manifest(manifest);
        state.set_nodes(vec![node]);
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

    fn list_field<'a>(value: &'a EditorHostValue, name: &str) -> &'a [EditorHostValue] {
        let EditorHostValue::Object(fields) = value else {
            panic!("expected object value");
        };
        let EditorHostValue::List(values) = fields.get(name).expect("expected list field") else {
            panic!("expected list field");
        };
        values
    }

    fn object_field_value<'a>(value: &'a EditorHostValue, name: &str) -> &'a EditorHostValue {
        let EditorHostValue::Object(fields) = value else {
            panic!("expected object value");
        };
        fields.get(name).expect("expected object field")
    }

    fn object_has_field(value: &EditorHostValue, name: &str) -> bool {
        let EditorHostValue::Object(fields) = value else {
            panic!("expected object value");
        };
        fields.contains_key(name)
    }

    fn f64_list<const N: usize>(values: [f64; N]) -> EditorHostValue {
        EditorHostValue::List(values.into_iter().map(EditorHostValue::F64).collect())
    }

    fn bool_field(value: &EditorHostValue, name: &str) -> bool {
        let EditorHostValue::Object(fields) = value else {
            panic!("expected object value");
        };
        fields
            .get(name)
            .and_then(EditorHostValue::as_bool)
            .expect("expected bool field")
    }

    fn i64_field(value: &EditorHostValue, name: &str) -> i64 {
        let EditorHostValue::Object(fields) = value else {
            panic!("expected object value");
        };
        fields
            .get(name)
            .and_then(EditorHostValue::as_i64)
            .expect("expected integer field")
    }

    fn f64_field(value: &EditorHostValue, name: &str) -> f64 {
        let EditorHostValue::Object(fields) = value else {
            panic!("expected object value");
        };
        fields
            .get(name)
            .and_then(EditorHostValue::as_f64)
            .expect("expected number field")
    }

    fn u64_field(value: &EditorHostValue, name: &str) -> u64 {
        let EditorHostValue::Object(fields) = value else {
            panic!("expected object value");
        };
        fields
            .get(name)
            .and_then(EditorHostValue::as_u64)
            .expect("expected unsigned number field")
    }

    #[test]
    fn host_describes_one_route_for_agent_discovery() {
        let mut host = EditorHost::new();

        let response = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Headless.DescribeRoute")
                .with_argument("route", "Acacia.Editor.Assets.EditorAssets.Import".into()),
        );

        assert!(response.is_success());
        let value = response.value.unwrap();
        assert_eq!(
            string_field(&value, "api"),
            "Acacia.Editor.Assets.EditorAssets.Import"
        );
        assert_eq!(
            string_field(&value, "routeId"),
            "Acacia.Editor.Assets.EditorAssets.Import"
        );
        assert_eq!(
            string_field(&value, "protocolVersion"),
            EDITOR_PROTOCOL_VERSION
        );
        assert_eq!(
            u64_field(&value, "schemaVersion"),
            EDITOR_ROUTE_SCHEMA_VERSION
        );
        assert_eq!(string_field(&value, "kind"), "command+value");
        let lifecycle = object_field_value(&value, "lifecycle");
        assert_eq!(string_field(lifecycle, "stability"), "stable");
        assert_eq!(string_field(lifecycle, "since"), "0.1.0");
        assert!(!bool_field(lifecycle, "deprecated"));
        let request = object_field_value(&value, "request");
        assert!(bool_field(request, "expectsResult"));
        let args = list_field(request, "arguments");
        let path = args
            .iter()
            .find(|arg| string_field(arg, "name") == "path")
            .expect("path arg should be described");
        assert!(bool_field(path, "required"));
        assert_eq!(string_field(path, "type"), "string");
        assert!(args
            .iter()
            .any(|arg| string_field(arg, "name") == "force" && !bool_field(arg, "required")));
    }

    #[test]
    fn inspect_surfaces_registered_custom_editors() {
        let node_id = uuid::Uuid::new_v4().to_string();
        let node = Node::new(node_id.clone(), "Player");
        let mut state = EditorState::default();
        state.set_nodes(vec![node]);
        let mut host = EditorHost::with_service(EditorService::from_state(state));

        // Register a custom inspector editor (OnInspectorGUI) for a component.
        let descriptor = object([
            ("id", "mesh-editor".to_string().into()),
            (
                "componentType",
                "acacia.render3d.MeshRenderer3D".to_string().into(),
            ),
            ("displayName", "Mesh Renderer Editor".to_string().into()),
        ]);
        host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Inspection.InspectorEditorRegistry.Register")
                .with_argument("descriptor", descriptor),
        );

        // Inspecting a node now carries the registered editor so the UI can
        // render it instead of the generated fields.
        let response = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.Inspect")
                .with_argument("node", node_id.into()),
        );
        let Some(EditorHostValue::Object(fields)) = response.value else {
            panic!("expected an inspect object");
        };
        let Some(EditorHostValue::List(editors)) = fields.get("customEditors") else {
            panic!("Inspect context should carry a customEditors list");
        };
        assert_eq!(
            editors.len(),
            1,
            "the registered custom editor must surface in Inspect"
        );
    }

    #[test]
    fn host_describes_every_supported_route() {
        let mut host = EditorHost::new();

        let response = host.dispatch(EditorHostRequest::value(
            "Acacia.Editor.Headless.DescribeRoutes",
        ));

        assert!(response.is_success());
        let EditorHostValue::List(descriptors) = response.value.unwrap() else {
            panic!("expected descriptor list");
        };
        assert_eq!(descriptors.len(), EditorHost::supported_routes().len());
        assert!(descriptors.iter().any(|descriptor| {
            string_field(descriptor, "api") == "Acacia.Editor.Headless.DescribeRoute"
        }));
        assert!(descriptors.iter().all(|descriptor| {
            !list_field(object_field_value(descriptor, "request"), "arguments")
                .iter()
                .any(|arg| string_field(arg, "name").is_empty())
        }));
        assert!(descriptors.iter().all(|descriptor| {
            !list_field(object_field_value(descriptor, "request"), "arguments")
                .iter()
                .any(|arg| object_has_field(arg, "aliases"))
        }));
        assert!(descriptors.iter().all(|descriptor| {
            string_field(descriptor, "routeId") == string_field(descriptor, "api")
                && string_field(descriptor, "protocolVersion") == EDITOR_PROTOCOL_VERSION
                && u64_field(descriptor, "schemaVersion") == EDITOR_ROUTE_SCHEMA_VERSION
        }));
        assert!(descriptors.iter().all(|descriptor| {
            let lifecycle = object_field_value(descriptor, "lifecycle");
            string_field(lifecycle, "stability") == "stable"
                && string_field(lifecycle, "since") == "0.1.0"
                && !bool_field(lifecycle, "deprecated")
                && object_has_field(lifecycle, "replacedBy")
        }));
        validate_route_descriptor_contract(&descriptors)
            .unwrap_or_else(|errors| panic!("route descriptors violate contract: {errors:?}"));
    }

    #[test]
    fn route_descriptor_contract_rejects_missing_required_fields() {
        let mut descriptor = route_descriptor(
            "Acacia.Editor.Test.Missing",
            "query",
            "Test route.",
            Vec::new(),
            "unit",
            Vec::new(),
        );
        let EditorHostValue::Object(fields) = &mut descriptor else {
            panic!("descriptor should be an object");
        };
        fields.remove("routeId");
        fields.remove("protocolVersion");

        let errors = validate_route_descriptor_contract(&[descriptor]).unwrap_err();
        assert!(errors.iter().any(|error| error.contains("missing routeId")));
        assert!(errors
            .iter()
            .any(|error| error.contains("missing protocolVersion")));
    }

    #[test]
    fn route_descriptor_contract_rejects_stale_versions_and_route_ids() {
        let mut descriptor = route_descriptor(
            "Acacia.Editor.Test.Stale",
            "query",
            "Test route.",
            Vec::new(),
            "unit",
            Vec::new(),
        );
        let EditorHostValue::Object(fields) = &mut descriptor else {
            panic!("descriptor should be an object");
        };
        fields.insert("routeId".to_string(), "Acacia.Editor.Test.Old".into());
        fields.insert("protocolVersion".to_string(), "1900-01-01".into());
        fields.insert("schemaVersion".to_string(), 999_u64.into());

        let errors = validate_route_descriptor_contract(&[descriptor]).unwrap_err();
        assert!(errors.iter().any(|error| error.contains("does not match")));
        assert!(errors.iter().any(|error| error.contains("protocolVersion")));
        assert!(errors.iter().any(|error| error.contains("schemaVersion")));
    }

    #[test]
    fn route_descriptor_contract_rejects_duplicate_route_ids() {
        let first = route_descriptor(
            "Acacia.Editor.Test.Dupe",
            "query",
            "Test route.",
            Vec::new(),
            "unit",
            Vec::new(),
        );
        let second = route_descriptor(
            "Acacia.Editor.Test.Dupe",
            "query",
            "Test route.",
            Vec::new(),
            "unit",
            Vec::new(),
        );

        let errors = validate_route_descriptor_contract(&[first, second]).unwrap_err();
        assert!(errors
            .iter()
            .any(|error| error.contains("duplicate routeId")));
    }

    #[test]
    fn route_descriptor_contract_accepts_additive_fields() {
        let mut descriptor = route_descriptor(
            "Acacia.Editor.Test.Additive",
            "query",
            "Test route.",
            Vec::new(),
            "unit",
            Vec::new(),
        );
        let EditorHostValue::Object(fields) = &mut descriptor else {
            panic!("descriptor should be an object");
        };
        fields.insert("futureField".to_string(), "safe to ignore".into());

        validate_route_descriptor_contract(&[descriptor]).unwrap();
    }

    #[test]
    fn host_route_contract_reports_missing_route_descriptions() {
        let mut host = EditorHost::new();

        let response = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Headless.DescribeRoute")
                .with_argument("route", "Acacia.Editor.Does.Not.Exist".into()),
        );

        assert!(!response.is_success());
        let error = response.error.expect("missing route returns an error");
        assert_eq!(error.kind, EditorHostErrorKind::MissingRoute);
        assert!(error.message.contains("Acacia.Editor.Does.Not.Exist"));
    }

    #[test]
    fn host_route_descriptions_do_not_advertise_old_alias_arguments() {
        let mut host = EditorHost::new();

        let search = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Headless.DescribeRoute")
                .with_argument("route", "Acacia.Editor.Assets.EditorAssets.Search".into()),
        );
        let search_args = list_field(
            object_field_value(search.value.as_ref().unwrap(), "request"),
            "arguments",
        );
        assert_eq!(search_args.len(), 1);
        assert_eq!(string_field(&search_args[0], "name"), "query");

        let create = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Headless.DescribeRoute")
                .with_argument("route", "Acacia.Editor.World.WorldNodes.CreateNode".into()),
        );
        let create_args = list_field(
            object_field_value(create.value.as_ref().unwrap(), "request"),
            "arguments",
        );
        assert_eq!(create_args.len(), 1);
        assert_eq!(string_field(&create_args[0], "name"), "options");

        let transform = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Headless.DescribeRoute").with_argument(
                "route",
                "Acacia.Editor.World.WorldNodes.SetTransform2D".into(),
            ),
        );
        let transform_args = list_field(
            object_field_value(transform.value.as_ref().unwrap(), "request"),
            "arguments",
        );
        let names = transform_args
            .iter()
            .map(|arg| string_field(arg, "name"))
            .collect::<Vec<_>>();
        assert_eq!(names, vec!["node", "transform"]);
        assert!(bool_field(&transform_args[1], "required"));
    }

    #[test]
    fn host_routes_reject_or_ignore_old_top_level_alias_shapes() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let asset_dir = project_dir.join("assets/custom");
        std::fs::create_dir_all(&asset_dir).unwrap();
        std::fs::write(asset_dir.join("hero.txt"), "hero").unwrap();
        std::fs::write(asset_dir.join("villain.txt"), "villain").unwrap();
        service.register_asset("assets/custom/hero.txt");
        service.register_asset("assets/custom/villain.txt");
        let root_id = service.snapshot().nodes[0].id.clone();
        let mut host = EditorHost::with_service(service);

        let structured_search = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.Search")
                .with_argument("query", object([("text", "hero".to_string().into())])),
        );
        let structured_assets = list_field(structured_search.value.as_ref().unwrap(), "assets");
        assert!(structured_assets
            .iter()
            .all(|asset| string_field(asset, "path").contains("hero")));

        let top_level_search = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.Search")
                .with_argument("text", "hero".into()),
        );
        let top_level_assets = list_field(top_level_search.value.as_ref().unwrap(), "assets");
        assert!(top_level_assets
            .iter()
            .any(|asset| string_field(asset, "path") == "assets/custom/villain.txt"));

        let created = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode")
                .with_argument("name", "TopLevelAliasShouldNotApply".into())
                .with_argument("parent", root_id.clone().into()),
        );
        assert_eq!(
            created.error.unwrap().kind,
            EditorHostErrorKind::InvalidArguments
        );

        let top_level_transform = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.World.WorldNodes.SetTransform")
                .with_argument("node", root_id.into())
                .with_argument("position", f64_list([1.0, 2.0, 3.0]))
                .with_argument("rotation", f64_list([0.0, 0.0, 0.0, 1.0]))
                .with_argument("scale", f64_list([1.0, 1.0, 1.0])),
        );
        assert_eq!(
            top_level_transform.error.unwrap().kind,
            EditorHostErrorKind::MissingRoute
        );
    }

    #[test]
    fn host_routes_session_from_service_snapshot() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let mut host = EditorHost::with_service(service);

        let response = host.dispatch(EditorHostRequest::value(
            "Acacia.Editor.EditorApplication.Session",
        ));

        assert!(response.is_success());
        let value = response.value.unwrap();
        assert_eq!(string_field(&value, "projectName"), "sample-project");
    }

    #[test]
    fn headless_snapshot_reports_inspector_target_state() {
        let mut state = EditorState::default();
        state.set_nodes(vec![Node::new("node-a", "A"), Node::new("node-b", "B")]);
        state.select_node("node-a");
        state.set_inspector_locked(true);
        state.set_inspector_debug(true);
        state.select_node("node-b");
        let mut host = EditorHost::with_service(EditorService::from_state(state));

        let response = host.dispatch(EditorHostRequest::value("Acacia.Editor.Headless.Snapshot"));

        assert!(response.is_success());
        let value = response.value.unwrap();
        assert_eq!(string_field(&value, "selectedNodeId"), "node-b");
        assert_eq!(string_field(&value, "inspectorTargetId"), "node-a");
        assert_eq!(string_field(&value, "inspectorTargetType"), "node");
        assert_eq!(i64_field(&value, "inspectorSelectionCount"), 1);
        assert!(bool_field(&value, "inspectorLocked"));
        assert!(bool_field(&value, "inspectorDebug"));
    }

    #[test]
    fn headless_snapshot_reports_validation_diagnostics() {
        let mut state = EditorState::default();
        state.set_component_manifest(DescriptorManifest::new());
        let mut node = Node::new("player", "Player");
        node.components.insert(
            "SpriteRenderer2D".to_string(),
            toml::Value::Table(toml::Table::new()),
        );
        state.set_nodes(vec![node]);
        let mut host = EditorHost::with_service(EditorService::from_state(state));

        let response = host.dispatch(EditorHostRequest::value("Acacia.Editor.Headless.Snapshot"));

        assert!(response.is_success());
        let value = response.value.unwrap();
        assert_eq!(list_field(&value, "diagnostics").len(), 1);
        assert_eq!(list_field(&value, "nodeDiagnostics").len(), 1);
        assert_eq!(list_field(&value, "consoleEntries").len(), 1);
        let diagnostic = &list_field(&value, "nodeDiagnostics")[0];
        assert_eq!(
            string_field(diagnostic, "code"),
            "MissingComponentDescriptor"
        );
        assert_eq!(string_field(diagnostic, "nodeId"), "player");
        assert_eq!(string_field(diagnostic, "source"), "validation");
    }

    #[test]
    fn console_route_filters_validation_diagnostics() {
        let mut state = EditorState::default();
        state.set_component_manifest(DescriptorManifest::new());
        state.report_info("Editor ready", "editor");
        let mut node = Node::new("player", "Player");
        node.components.insert(
            "SpriteRenderer2D".to_string(),
            toml::Value::Table(toml::Table::new()),
        );
        state.set_nodes(vec![node]);
        let mut host = EditorHost::with_service(EditorService::from_state(state));

        let entries = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Diagnostics.EditorConsole.GetEntries")
                .with_argument(
                    "filter",
                    object([
                        ("minimumLevel", "Warn".into()),
                        ("category", "validation".into()),
                        ("search", "SpriteRenderer2D".into()),
                    ]),
                ),
        );

        assert!(entries.is_success());
        let Some(EditorHostValue::List(entries)) = entries.value else {
            panic!("expected console entry list");
        };
        assert_eq!(entries.len(), 1);
        assert_eq!(string_field(&entries[0], "level"), "Warn");
        assert_eq!(string_field(&entries[0], "source"), "validation");
        assert!(string_field(&entries[0], "message").contains("SpriteRenderer2D"));
    }

    #[test]
    fn console_route_collapses_duplicate_entries_when_enabled() {
        let mut state = EditorState::default();
        state.report_warn("Repeated warning", "runtime");
        state.report_warn("Repeated warning", "runtime");
        state.report_warn("Other warning", "runtime");
        let mut host = EditorHost::with_service(EditorService::from_state(state));

        let all = host.dispatch(EditorHostRequest::value(
            "Acacia.Editor.Diagnostics.EditorConsole.GetEntries",
        ));
        let Some(EditorHostValue::List(all)) = all.value else {
            panic!("expected console entry list");
        };
        assert_eq!(all.len(), 3);

        let collapse = host.dispatch(
            EditorHostRequest::command(
                "Acacia.Editor.Diagnostics.EditorConsole.SetCollapseEnabled",
            )
            .with_argument("enabled", true.into()),
        );
        assert!(collapse.is_success());

        let collapsed = host.dispatch(EditorHostRequest::value(
            "Acacia.Editor.Diagnostics.EditorConsole.GetEntries",
        ));
        let Some(EditorHostValue::List(collapsed)) = collapsed.value else {
            panic!("expected collapsed console entry list");
        };
        assert_eq!(collapsed.len(), 2);

        let expanded = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Diagnostics.EditorConsole.GetEntries")
                .with_argument("filter", object([("includeCollapsed", true.into())])),
        );
        let Some(EditorHostValue::List(expanded)) = expanded.value else {
            panic!("expected expanded console entry list");
        };
        assert_eq!(expanded.len(), 3);
    }

    #[test]
    fn error_pause_pauses_play_mode_only_for_runtime_errors() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("play-warning-does-not-pause");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let mut host = EditorHost::with_service(service);
        host.set_play_backend(Box::new(LogPlayBackend::new(vec![PlayLog::new(
            PlayLogLevel::Warn,
            "warning",
            "play",
        )])));

        let enable = host.dispatch(
            EditorHostRequest::command(
                "Acacia.Editor.Diagnostics.EditorConsole.SetErrorPauseEnabled",
            )
            .with_argument("enabled", true.into()),
        );
        assert!(enable.is_success());
        assert!(host
            .dispatch(EditorHostRequest::command(
                "Acacia.Editor.EditorApplication.EnterPlayMode",
            ))
            .is_success());
        assert!(host
            .dispatch(EditorHostRequest::command(
                "Acacia.Editor.EditorApplication.StepFrame",
            ))
            .is_success());
        let state = host.dispatch(EditorHostRequest::value(
            "Acacia.Editor.EditorApplication.PlayModeState",
        ));
        assert_eq!(
            state
                .value
                .and_then(|value| value.as_str().map(str::to_string)),
            Some("Playing".to_string())
        );

        let project_dir = temp.path().join("play-error-pauses");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let mut host = EditorHost::with_service(service);
        host.set_play_backend(Box::new(LogPlayBackend::new(vec![PlayLog::error(
            "runtime failed",
        )])));
        let enable = host.dispatch(
            EditorHostRequest::command(
                "Acacia.Editor.Diagnostics.EditorConsole.SetErrorPauseEnabled",
            )
            .with_argument("enabled", true.into()),
        );
        assert!(enable.is_success());
        assert!(host
            .dispatch(EditorHostRequest::command(
                "Acacia.Editor.EditorApplication.EnterPlayMode",
            ))
            .is_success());
        assert!(host
            .dispatch(EditorHostRequest::command(
                "Acacia.Editor.EditorApplication.StepFrame",
            ))
            .is_success());
        let state = host.dispatch(EditorHostRequest::value(
            "Acacia.Editor.EditorApplication.PlayModeState",
        ));
        assert_eq!(
            state
                .value
                .and_then(|value| value.as_str().map(str::to_string)),
            Some("Paused".to_string())
        );
    }

    #[test]
    fn host_routes_world_document_surface() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let mut host = EditorHost::with_service(service);

        let current = host.dispatch(EditorHostRequest::value(
            "Acacia.Editor.World.WorldDocument.Current",
        ));

        assert!(current.is_success());
        let document = current.value.unwrap();
        let document_id = string_field(&document, "id").to_string();
        assert_eq!(string_field(&document, "path"), document_id);
        assert_eq!(string_field(&document, "name"), "main");

        let path = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldDocument.Path")
                .with_argument("id", document_id.clone().into()),
        );
        assert_eq!(path.value.unwrap().as_str(), Some(document_id.as_str()));

        let name = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldDocument.Name")
                .with_argument("id", document_id.clone().into()),
        );
        assert_eq!(name.value.unwrap().as_str(), Some("main"));

        let dirty = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldDocument.IsDirty")
                .with_argument("id", document_id.clone().into()),
        );
        assert_eq!(dirty.value.unwrap().as_bool(), Some(false));

        let roots = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldDocument.Roots")
                .with_argument("id", document_id.clone().into()),
        );
        let EditorHostValue::List(root_ids) = roots.value.unwrap() else {
            panic!("expected root node id list");
        };
        assert!(!root_ids.is_empty());

        let opened = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldDocument.Open")
                .with_argument("path", document_id.clone().into()),
        );
        assert!(opened.is_success());
        let opened_document = opened.value.unwrap();
        assert_eq!(string_field(&opened_document, "id"), document_id);

        let new_document_path = "assets/worlds/new.acacia";
        let created = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldDocument.New")
                .with_argument("path", new_document_path.into()),
        );
        assert!(created.is_success());
        let created_document = created.value.unwrap();
        assert_eq!(string_field(&created_document, "id"), new_document_path);
        assert_eq!(string_field(&created_document, "name"), "new");

        let stale_save = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.World.WorldDocument.Save")
                .with_argument("id", document_id.into()),
        );
        let error = stale_save.error.unwrap();
        assert_eq!(error.kind, EditorHostErrorKind::State);
        assert!(error.message.contains("is not the active world document"));

        let closed = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.World.WorldDocument.Close")
                .with_argument("id", new_document_path.into()),
        );
        assert!(closed.is_success());

        let current_after_close = host.dispatch(EditorHostRequest::value(
            "Acacia.Editor.World.WorldDocument.Current",
        ));
        assert_eq!(current_after_close.value, Some(EditorHostValue::Null));

        let roots_after_close = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldDocument.Roots")
                .with_argument("id", new_document_path.into()),
        );
        assert_eq!(
            roots_after_close.error.unwrap().kind,
            EditorHostErrorKind::State
        );
    }

    #[test]
    fn host_routes_import_asset_job_into_service() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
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
    fn host_refresh_route_scan_only_then_import_stale() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let asset_path = project_dir.join("assets/custom/refresh.txt");
        std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
        std::fs::write(&asset_path, "v1").unwrap();
        assert_eq!(
            service.import_asset("assets/custom/refresh.txt").status,
            EditorCommandStatus::Succeeded
        );
        let mut host = EditorHost::with_service(service);

        std::fs::write(&asset_path, "v2").unwrap();
        let scan = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.Refresh")
                .with_argument("options", object([("mode", "ScanOnly".to_string().into())])),
        );

        assert!(scan.is_success());
        let scan_value = scan.value.as_ref().expect("refresh returns counts");
        assert_eq!(i64_field(scan_value, "staleCount"), 1);
        assert_eq!(i64_field(scan_value, "importedCount"), 0);
        assert!(host
            .service()
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/refresh.txt"
                && asset.lifecycle_state.label() == "Import Stale"));

        let import = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.Refresh").with_argument(
                "options",
                object([("mode", "ImportStale".to_string().into())]),
            ),
        );

        assert!(import.is_success());
        let import_value = import.value.as_ref().expect("refresh returns counts");
        assert_eq!(i64_field(import_value, "staleCount"), 1);
        assert_eq!(i64_field(import_value, "importedCount"), 1);
        assert!(host
            .service()
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/refresh.txt"
                && asset.lifecycle_state.label() == "Imported"));
    }

    #[test]
    fn host_refresh_route_rejects_missing_or_unknown_mode() {
        let mut host = EditorHost::new();

        let missing = host.dispatch(EditorHostRequest::value(
            "Acacia.Editor.Assets.EditorAssets.Refresh",
        ));
        assert_eq!(
            missing.error.expect("missing options fails").kind,
            EditorHostErrorKind::InvalidArguments
        );

        let unknown = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.Refresh").with_argument(
                "options",
                object([("mode", "AutoImport".to_string().into())]),
            ),
        );
        let error = unknown.error.expect("unknown mode fails");
        assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
        assert!(error.message.contains("unknown asset refresh mode"));
    }

    #[test]
    fn host_routes_ui_document_element_field_edit() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let mut host = EditorHost::with_service(service);

        let created = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.CreateUIDocument")
                .with_argument("name", "hud".into()),
        );
        assert!(created.is_success());
        let document_path = created.value.unwrap().as_str().unwrap().to_string();
        let asset_id = host
            .service()
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == document_path)
            .unwrap()
            .id
            .clone();

        let edited = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetElementField")
                .with_argument("asset", asset_id.clone().into())
                .with_argument("element", "title".into())
                .with_argument("field", "text".into())
                .with_argument("value", "Health".into()),
        );
        assert!(edited.is_success());
        let markup = std::fs::read_to_string(project_dir.join(&document_path)).unwrap();
        assert!(markup.contains(">Health</label>"));

        let readonly_id = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetElementField")
                .with_argument("asset", asset_id.into())
                .with_argument("element", "title".into())
                .with_argument("field", "attr:data-acacia-id".into())
                .with_argument("value", "other".into()),
        );
        assert_eq!(
            readonly_id.error.unwrap().kind,
            EditorHostErrorKind::Validation
        );
    }

    #[test]
    fn host_routes_ui_document_stylesheet_field_edit() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let mut host = EditorHost::with_service(service);

        let created = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.CreateUIDocument")
                .with_argument("name", "hud".into()),
        );
        assert!(created.is_success());
        let document_path = created.value.unwrap().as_str().unwrap().to_string();
        let document_file = project_dir.join(&document_path);
        let stylesheet_file = document_file.parent().unwrap().join("theme.css");
        std::fs::write(&stylesheet_file, ".root {\n  color: white;\n}\n").unwrap();
        let markup = std::fs::read_to_string(&document_file).unwrap().replace(
            "<head>",
            "<head>\n<link rel=\"stylesheet\" href=\"theme.css\" />",
        );
        std::fs::write(&document_file, markup).unwrap();
        host.service_mut().refresh_assets();
        let asset_id = host
            .service()
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == document_path)
            .unwrap()
            .id
            .clone();

        let edited = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetStylesheetField")
                .with_argument("asset", asset_id.into())
                .with_argument("href", "theme.css".into())
                .with_argument("field", "decl:0:0".into())
                .with_argument("value", "#fff".into()),
        );

        assert!(edited.is_success());
        assert_eq!(
            std::fs::read_to_string(&stylesheet_file).unwrap(),
            ".root {\n  color: #fff;\n}\n"
        );
    }

    #[test]
    fn host_routes_css_asset_stylesheet_field_edit() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let mut host = EditorHost::with_service(service);
        let stylesheet_file = project_dir.join("assets/ui/theme.css");
        std::fs::create_dir_all(stylesheet_file.parent().unwrap()).unwrap();
        std::fs::write(&stylesheet_file, ".root {\n  color: white;\n}\n").unwrap();
        host.service_mut().refresh_assets();
        let asset_id = host
            .service()
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/ui/theme.css")
            .expect("CSS asset should be imported")
            .id
            .clone();

        let edited = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Assets.CssAssets.SetStylesheetField")
                .with_argument("asset", asset_id.into())
                .with_argument("field", "decl:0:0".into())
                .with_argument("value", "#fff".into()),
        );

        assert!(edited.is_success());
        assert_eq!(
            std::fs::read_to_string(&stylesheet_file).unwrap(),
            ".root {\n  color: #fff;\n}\n"
        );
    }

    #[test]
    fn host_routes_ui_document_style_property_edit() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let mut host = EditorHost::with_service(service);

        let created = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.CreateUIDocument")
                .with_argument("name", "hud".into()),
        );
        assert!(created.is_success());
        let document_path = created.value.unwrap().as_str().unwrap().to_string();
        let asset_id = host
            .service()
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == document_path)
            .unwrap()
            .id
            .clone();

        let edited = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetStyleProperty")
                .with_argument("asset", asset_id.into())
                .with_argument("element", "panel-root".into())
                .with_argument("property", "padding".into())
                .with_argument("value", "20px".into()),
        );

        assert!(edited.is_success());
        let markup = std::fs::read_to_string(project_dir.join(&document_path)).unwrap();
        assert!(markup.contains("#panel-root { padding: 20px; }"));
    }

    #[test]
    fn host_routes_ui_document_template_insert_and_undo() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let mut host = EditorHost::with_service(service);

        let created = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.CreateUIDocument")
                .with_argument("name", "hud".into()),
        );
        assert!(created.is_success());
        let document_path = created.value.unwrap().as_str().unwrap().to_string();
        let asset_id = host
            .service()
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == document_path)
            .unwrap()
            .id
            .clone();

        let inserted = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.UI.UIDocuments.InsertElementTemplate")
                .with_argument("asset", asset_id.clone().into())
                .with_argument("parent", "panel-root".into())
                .with_argument("template", "button".into()),
        );
        assert!(inserted.is_success());
        assert_eq!(inserted.value.unwrap().as_str(), Some("button-2"));
        let markup = std::fs::read_to_string(project_dir.join(&document_path)).unwrap();
        assert!(markup.contains("data-acacia-id=\"button-2\""));
        assert!(markup.contains("class=\"acacia-ui-button\""));
        assert!(markup.contains(".acacia-ui-button"));

        let inserted_image = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.UI.UIDocuments.InsertElementTemplate")
                .with_argument("asset", asset_id.clone().into())
                .with_argument("parent", "panel-root".into())
                .with_argument("template", "image".into()),
        );
        assert!(inserted_image.is_success());
        assert_eq!(inserted_image.value.unwrap().as_str(), Some("image"));
        let markup = std::fs::read_to_string(project_dir.join(&document_path)).unwrap();
        assert!(markup.contains("data-acacia-id=\"image\""));
        assert!(markup.contains("class=\"acacia-ui-image\""));
        assert!(markup.contains(".acacia-ui-image"));

        let undone = host.dispatch(EditorHostRequest::command(
            "Acacia.Editor.Undo.EditorUndo.Undo",
        ));
        assert!(undone.is_success());
        let undone = host.dispatch(EditorHostRequest::command(
            "Acacia.Editor.Undo.EditorUndo.Undo",
        ));
        assert!(undone.is_success());
        let undone_markup = std::fs::read_to_string(project_dir.join(&document_path)).unwrap();
        assert!(!undone_markup.contains("data-acacia-id=\"button-2\""));
        assert!(!undone_markup.contains("data-acacia-id=\"image\""));
    }

    #[test]
    fn host_routes_ui_document_prepare_authoring_ids_and_undo() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let document_path = project_dir.join("assets/ui/imported.html");
        std::fs::create_dir_all(document_path.parent().unwrap()).unwrap();
        std::fs::write(
            &document_path,
            "<!doctype html>\n<html><head><style>#play { background-image: url(\"play.png\"); }</style></head><body><div id=\"play\"><span>Play</span></div></body></html>\n",
        )
        .unwrap();
        service.register_asset("assets/ui/imported.html");
        let asset_id = service
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/ui/imported.html")
            .unwrap()
            .id
            .clone();
        let mut host = EditorHost::with_service(service);

        let prepared = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.PrepareAuthoringIds")
                .with_argument("asset", asset_id.into()),
        );
        assert!(prepared.is_success());
        let markup = std::fs::read_to_string(&document_path).unwrap();
        assert!(markup.contains("id=\"play\" data-acacia-id=\"play\""));
        assert!(markup.contains("<span data-acacia-id=\"span\">Play</span>"));
        assert!(markup.contains("url(\"play.png\")"));

        let undone = host.dispatch(EditorHostRequest::command(
            "Acacia.Editor.Undo.EditorUndo.Undo",
        ));
        assert!(undone.is_success());
        let undone_markup = std::fs::read_to_string(&document_path).unwrap();
        assert!(!undone_markup.contains("data-acacia-id"));
    }

    #[test]
    fn host_routes_asset_rename_delete_and_undo() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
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
    fn host_routes_asset_preview_reports_image_dimensions() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let texture_dir = project_dir.join("assets/textures");
        std::fs::create_dir_all(&texture_dir).unwrap();
        let mut image = image::RgbaImage::new(17, 9);
        for pixel in image.pixels_mut() {
            *pixel = image::Rgba([255, 255, 255, 255]);
        }
        image.save(texture_dir.join("hero.png")).unwrap();
        service.register_asset("assets/textures/hero.png");
        let asset_id = service
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/textures/hero.png")
            .unwrap()
            .id
            .clone();
        let mut host = EditorHost::with_service(service);

        let response = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.GetPreview")
                .with_argument("id", asset_id.clone().into()),
        );

        assert!(response.is_success());
        let value = response.value.unwrap();
        assert_eq!(string_field(&value, "asset"), asset_id);
        assert_eq!(u64_field(&value, "width"), 17);
        assert_eq!(u64_field(&value, "height"), 9);
        assert_eq!(
            object_field_value(&value, "texture"),
            &EditorHostValue::Null
        );
    }

    #[test]
    fn host_routes_asset_preview_fails_for_missing_image_source() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        service.register_asset("assets/textures/missing.png");
        let asset_id = service
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == "assets/textures/missing.png")
            .unwrap()
            .id
            .clone();
        let mut host = EditorHost::with_service(service);

        let response = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.GetPreview")
                .with_argument("id", asset_id.into()),
        );

        let error = response.error.expect("missing source should be explicit");
        assert_eq!(error.kind, EditorHostErrorKind::Asset);
        assert!(error.message.contains("could not be read"));
    }

    #[test]
    fn host_routes_world_node_rename_by_node_id() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let root_id = service.snapshot().nodes[0].id.clone();
        let mut host = EditorHost::with_service(service);

        let response = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.World.WorldNodes.Rename")
                .with_argument("node", root_id.clone().into())
                .with_argument("name", "Player".into()),
        );

        assert!(response.is_success());
        assert!(host
            .service()
            .snapshot()
            .nodes
            .iter()
            .any(|node| node.id == root_id && node.name == "Player"));
    }

    #[test]
    fn host_routes_world_node_reparent_by_node_id() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let root_id = service.snapshot().nodes[0].id.clone();
        service.create_node();
        let first_child = service.snapshot().selected_node_id.clone();
        service.select_node(&root_id);
        service.create_node();
        let second_child = service.snapshot().selected_node_id.clone();
        let mut host = EditorHost::with_service(service);

        let response = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.World.WorldNodes.Reparent")
                .with_argument("node", second_child.clone().into())
                .with_argument("newParent", first_child.clone().into()),
        );

        assert!(response.is_success());
        assert!(host.service().snapshot().nodes.iter().any(|node| {
            node.id == second_child && node.parent_id.as_deref() == Some(first_child.as_str())
        }));
    }

    #[test]
    fn host_reparent_requires_node_argument() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let mut host = EditorHost::with_service(service);

        let response = host.dispatch(EditorHostRequest::command(
            "Acacia.Editor.World.WorldNodes.Reparent",
        ));

        assert_eq!(
            response.error.unwrap().kind,
            EditorHostErrorKind::InvalidArguments
        );
    }

    /// A `dimension = "general"` create option produces a top-level general node
    /// (no parent, so no inheritance) that the snapshot reflects and that
    /// serializes with no transform table of any kind.
    #[test]
    fn host_create_node_dimension_general_at_top_level() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        // Clear any default selection so the no-parent create lands at top level
        // instead of inheriting the 3D root's kind.
        service.select_nodes(&[]);
        let mut host = EditorHost::with_service(service);

        let response = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
                "options",
                object([
                    ("name", "Manager".to_string().into()),
                    ("dimension", "general".to_string().into()),
                ]),
            ),
        );

        assert!(
            response.is_success(),
            "general create succeeds: {response:?}"
        );
        let node_id = response.value.unwrap().as_str().unwrap().to_string();

        // GetNode reflects the new node id at top level.
        let fetched = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldNodes.GetNode")
                .with_argument("node", node_id.clone().into()),
        );
        assert!(fetched.is_success());
        let fetched_value = fetched.value.unwrap();
        assert_eq!(string_field(&fetched_value, "node"), node_id);
        assert!(matches!(
            object_field_value(&fetched_value, "parent"),
            EditorHostValue::Null
        ));

        let node = host
            .service()
            .snapshot()
            .nodes
            .into_iter()
            .find(|node| node.id == node_id)
            .expect("created node is in the snapshot");
        assert_eq!(node.dimension(), NodeDimension::General);
        assert!(node.parent_id.is_none());
        // The saved node carries no transform table of any kind.
        let saved = node.to_node_data().expect("general node serializes");
        assert!(saved.transform_3d.is_none());
        assert!(saved.transform_2d.is_none());
        assert_eq!(saved.dimension.as_deref(), Some("general"));
    }

    /// A `dimension = "2d"` create option produces a top-level 2D node carrying a
    /// `transform_2d` table.
    #[test]
    fn host_create_node_dimension_2d_at_top_level() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        service.select_nodes(&[]);
        let mut host = EditorHost::with_service(service);

        let response = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
                "options",
                object([
                    ("name", "Sprite Root".to_string().into()),
                    ("dimension", "2d".to_string().into()),
                ]),
            ),
        );

        assert!(response.is_success(), "2D create succeeds: {response:?}");
        let node_id = response.value.unwrap().as_str().unwrap().to_string();

        let node = host
            .service()
            .snapshot()
            .nodes
            .into_iter()
            .find(|node| node.id == node_id)
            .expect("created node is in the snapshot");
        assert_eq!(node.dimension(), NodeDimension::D2);
        let saved = node.to_node_data().expect("2D node serializes");
        assert!(saved.transform_2d.is_some());
        assert!(saved.transform_3d.is_none());
        assert_eq!(saved.dimension.as_deref(), Some("2d"));
    }

    /// Create a top-level node of an explicit kind and return its id. Clears the
    /// default selection first so the create lands at top level rather than
    /// inheriting the 3D root's kind.
    fn create_top_level_node(host: &mut EditorHost, dimension: &str) -> String {
        host.service_mut().select_nodes(&[]);
        let response = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
                "options",
                object([("dimension", dimension.to_string().into())]),
            ),
        );
        assert!(
            response.is_success(),
            "create {dimension} node: {response:?}"
        );
        response.value.unwrap().as_str().unwrap().to_string()
    }

    /// A nested `transform` object argument for the SetTransform2D route.
    fn transform_2d_argument(
        position: [f64; 2],
        rotation: f64,
        scale: [f64; 2],
    ) -> EditorHostValue {
        object([
            ("position", f64_list(position)),
            ("rotation", EditorHostValue::F64(rotation)),
            ("scale", f64_list(scale)),
        ])
    }

    /// A nested `transform` object argument for the SetTransform3D route.
    fn transform_3d_argument(
        position: [f64; 3],
        rotation: [f64; 4],
        scale: [f64; 3],
    ) -> EditorHostValue {
        object([
            ("position", f64_list(position)),
            ("rotation", f64_list(rotation)),
            ("scale", f64_list(scale)),
        ])
    }

    fn f64_vec(value: &EditorHostValue, name: &str) -> Vec<f64> {
        list_field(value, name)
            .iter()
            .map(|item| item.as_f64().expect("numeric component"))
            .collect()
    }

    /// GetTransform2D on a 2D node returns the native planar shape: vec2
    /// position, scalar rotation, and vec2 scale.
    #[test]
    fn host_get_transform_2d_node_returns_planar_values() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let mut host = EditorHost::with_service(service);
        let node_id = create_top_level_node(&mut host, "2d");

        let set = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.World.WorldNodes.SetTransform2D")
                .with_argument("node", node_id.clone().into())
                .with_argument(
                    "transform",
                    transform_2d_argument([3.0, 4.0], 1.25, [2.0, 5.0]),
                ),
        );
        assert!(set.is_success(), "set 2D transform: {set:?}");

        let got = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldNodes.GetTransform2D")
                .with_argument("node", node_id.into()),
        );
        let value = got.value.expect("2D node has a transform");
        assert_eq!(f64_vec(&value, "position"), vec![3.0, 4.0]);
        assert_eq!(f64_vec(&value, "scale"), vec![2.0, 5.0]);
        assert_eq!(f64_field(&value, "rotation"), 1.25);
    }

    /// GetTransform2D on a general node is a clean State error with the campaign's
    /// no-transform phrasing -- a general node has no transform of any kind.
    #[test]
    fn host_get_transform_2d_general_node_errors() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let mut host = EditorHost::with_service(service);
        let node_id = create_top_level_node(&mut host, "general");

        let got = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldNodes.GetTransform2D")
                .with_argument("node", node_id.into()),
        );
        let error = got.error.expect("general node has no transform");
        assert_eq!(error.kind, EditorHostErrorKind::State);
        assert!(
            error
                .message
                .contains("a general node has no transform of any kind"),
            "phrasing: {}",
            error.message
        );
    }

    /// SetTransform2D on a 2D node writes `transform_2d` directly, serializes
    /// without a 3D table, and is undoable through the shared World command path.
    #[test]
    fn host_set_transform_2d_node_writes_transform_2d_directly_and_is_undoable() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let mut host = EditorHost::with_service(service);
        let node_id = create_top_level_node(&mut host, "2d");

        let set = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.World.WorldNodes.SetTransform2D")
                .with_argument("node", node_id.clone().into())
                .with_argument(
                    "transform",
                    transform_2d_argument([7.0, 8.0], 0.75, [3.0, 6.0]),
                ),
        );
        assert!(set.is_success(), "set 2D transform: {set:?}");

        let node = host
            .service()
            .snapshot()
            .nodes
            .into_iter()
            .find(|node| node.id == node_id)
            .expect("node present");
        let transform_2d = node.transform_2d.clone().expect("2D node has transform_2d");
        assert_eq!(transform_2d.position, [7.0, 8.0]);
        assert_eq!(transform_2d.scale, [3.0, 6.0]);
        assert!((transform_2d.rotation - 0.75).abs() < 1.0e-5);

        let saved = node.to_node_data().expect("2D node serializes");
        assert!(saved.transform_2d.is_some());
        assert!(saved.transform_3d.is_none());

        // The edit is undoable through the shared EditorCommand::World path.
        let undo = host.dispatch(EditorHostRequest::command(
            "Acacia.Editor.Undo.EditorUndo.Undo",
        ));
        assert!(undo.is_success(), "undo 2D transform: {undo:?}");
        let reverted = host
            .service()
            .snapshot()
            .nodes
            .into_iter()
            .find(|node| node.id == node_id)
            .expect("node present after undo");
        let reverted_2d = reverted.transform_2d.clone().unwrap_or_default();
        assert_eq!(reverted_2d.position, [0.0, 0.0]);
    }

    /// SetTransform2D on a general node is a clean State error and writes nothing --
    /// no transform table is materialized on a marked-general node.
    #[test]
    fn host_set_transform_2d_general_node_errors_and_writes_nothing() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let mut host = EditorHost::with_service(service);
        let node_id = create_top_level_node(&mut host, "general");

        let set = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.World.WorldNodes.SetTransform2D")
                .with_argument("node", node_id.clone().into())
                .with_argument(
                    "transform",
                    transform_2d_argument([1.0, 2.0], 0.0, [1.0, 1.0]),
                ),
        );
        let error = set.error.expect("general node rejects a transform");
        assert_eq!(error.kind, EditorHostErrorKind::State);
        assert!(
            error
                .message
                .contains("a general node has no transform of any kind"),
            "phrasing: {}",
            error.message
        );

        // Nothing was written: the node still carries neither transform table.
        let node = host
            .service()
            .snapshot()
            .nodes
            .into_iter()
            .find(|node| node.id == node_id)
            .expect("node present");
        assert!(node.transform_2d.is_none());
        let saved = node.to_node_data().expect("general node serializes");
        assert!(saved.transform_2d.is_none());
        assert!(saved.transform_3d.is_none());
    }

    /// SetTransform3D then GetTransform3D on a 3D node returns the input that was
    /// set without touching 2D storage.
    #[test]
    fn host_set_then_get_transform_3d_round_trips() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let mut host = EditorHost::with_service(service);
        let node_id = create_top_level_node(&mut host, "3d");

        let half = std::f64::consts::FRAC_PI_6;
        let position = [1.5, -2.5, 9.0];
        let rotation = [0.0, 0.0, half.sin(), half.cos()];
        let scale = [4.0, 0.5, 2.0];
        let set = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.World.WorldNodes.SetTransform3D")
                .with_argument("node", node_id.clone().into())
                .with_argument(
                    "transform",
                    transform_3d_argument(position, rotation, scale),
                ),
        );
        assert!(set.is_success(), "set 3D transform: {set:?}");

        let got = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldNodes.GetTransform3D")
                .with_argument("node", node_id.into()),
        );
        let value = got.value.expect("3D node has a transform");
        for (got_component, expected) in f64_vec(&value, "position").into_iter().zip(position) {
            assert!((got_component - expected).abs() < 1.0e-5);
        }
        for (got_component, expected) in f64_vec(&value, "rotation").into_iter().zip(rotation) {
            assert!((got_component - expected).abs() < 1.0e-5);
        }
        for (got_component, expected) in f64_vec(&value, "scale").into_iter().zip(scale) {
            assert!((got_component - expected).abs() < 1.0e-5);
        }
    }

    /// Dimension-specific transform routes reject the other transform-bearing
    /// dimension instead of adapting the data.
    #[test]
    fn host_transform_routes_reject_wrong_dimension() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let mut host = EditorHost::with_service(service);
        let node_2d = create_top_level_node(&mut host, "2d");
        let node_3d = create_top_level_node(&mut host, "3d");

        let get_3d_on_2d = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldNodes.GetTransform3D")
                .with_argument("node", node_2d.clone().into()),
        );
        assert_eq!(
            get_3d_on_2d.error.expect("2D is not 3D").kind,
            EditorHostErrorKind::State
        );

        let set_2d_on_3d = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.World.WorldNodes.SetTransform2D")
                .with_argument("node", node_3d.into())
                .with_argument(
                    "transform",
                    transform_2d_argument([1.0, 2.0], 0.0, [1.0, 1.0]),
                ),
        );
        assert_eq!(
            set_2d_on_3d.error.expect("3D is not 2D").kind,
            EditorHostErrorKind::State
        );

        let old_route = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldNodes.GetTransform")
                .with_argument("node", node_2d.into()),
        );
        assert_eq!(
            old_route.error.expect("old route is removed").kind,
            EditorHostErrorKind::MissingRoute
        );
    }

    /// An explicit `dimension = "3d"` under a general parent violates the edge rule
    /// (a general parent accepts only general children) and is a clean command
    /// failure rather than a silently broken edge.
    #[test]
    fn host_create_node_dimension_3d_under_general_parent_fails() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        service.select_nodes(&[]);
        let mut host = EditorHost::with_service(service);

        // Create a top-level general parent first.
        let parent_response = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
                "options",
                object([("dimension", "general".to_string().into())]),
            ),
        );
        let parent_id = parent_response.value.unwrap().as_str().unwrap().to_string();

        let response = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
                "options",
                object([
                    ("parent", parent_id.clone().into()),
                    ("dimension", "3d".to_string().into()),
                ]),
            ),
        );

        let error = response.error.expect("3D under general parent fails");
        assert_eq!(error.kind, EditorHostErrorKind::State);
        // No node was attached under the general parent.
        assert!(!host
            .service()
            .snapshot()
            .nodes
            .iter()
            .any(|node| node.parent_id.as_deref() == Some(parent_id.as_str())));
    }

    /// An unrecognized `dimension` value is a clean argument error that lists the
    /// valid keys, not a silent fallback.
    #[test]
    fn host_create_node_unknown_dimension_is_invalid_argument() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let mut host = EditorHost::with_service(service);

        let response = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
                "options",
                object([("dimension", "invalid".to_string().into())]),
            ),
        );

        let error = response.error.expect("unknown dimension fails");
        assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
        assert!(error.message.contains("general"));
        assert!(error.message.contains("2d"));
        assert!(error.message.contains("3d"));
    }

    /// Omitting `dimension` is a hard argument error. The route must not infer
    /// from the parent or fall back to top-level 3D.
    #[test]
    fn host_create_node_absent_dimension_is_invalid_argument() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        service.select_nodes(&[]);
        let mut host = EditorHost::with_service(service);

        let response = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode")
                .with_argument("options", object([("name", "Solo".to_string().into())])),
        );

        let error = response.error.expect("missing dimension fails");
        assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
        assert!(error.message.contains("dimension"));
    }

    /// Regression (live-found): the protocol is deterministic. A CreateNode with
    /// the `parent` option ABSENT lands at the top level of the open node file
    /// EVEN WHEN a node is selected — it never nests under the current selection
    /// the way the in-process GUI shell does. (Each create selects the new node,
    /// so a selection-dependent default silently nested back-to-back creates.)
    #[test]
    fn host_create_node_absent_parent_ignores_selection_and_lands_top_level() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        // Select an existing node; the route must still create at top level.
        let selected = service.snapshot().nodes[0].id.clone();
        service.select_node(&selected);
        let mut host = EditorHost::with_service(service);

        let response = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
                "options",
                object([
                    ("name", "Detached".to_string().into()),
                    ("dimension", "3d".to_string().into()),
                ]),
            ),
        );

        assert!(response.is_success(), "absent-parent create: {response:?}");
        let node_id = response.value.unwrap().as_str().unwrap().to_string();
        let node = host
            .service()
            .snapshot()
            .nodes
            .into_iter()
            .find(|node| node.id == node_id)
            .expect("created node is in the snapshot");
        assert!(
            node.parent_id.is_none(),
            "absent parent must land at top level regardless of selection, got {:?}",
            node.parent_id
        );
    }

    /// Same determinism guarantee for an explicit JSON `null` parent: it means
    /// top level, never the current selection.
    #[test]
    fn host_create_node_null_parent_ignores_selection_and_lands_top_level() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let selected = service.snapshot().nodes[0].id.clone();
        service.select_node(&selected);
        let mut host = EditorHost::with_service(service);

        let response = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
                "options",
                object([
                    ("name", "Detached".to_string().into()),
                    ("parent", EditorHostValue::Null),
                    ("dimension", "3d".to_string().into()),
                ]),
            ),
        );

        assert!(response.is_success(), "null-parent create: {response:?}");
        let node_id = response.value.unwrap().as_str().unwrap().to_string();
        let node = host
            .service()
            .snapshot()
            .nodes
            .into_iter()
            .find(|node| node.id == node_id)
            .expect("created node is in the snapshot");
        assert!(
            node.parent_id.is_none(),
            "null parent must land at top level regardless of selection, got {:?}",
            node.parent_id
        );
    }

    /// An explicit non-empty `parent` id still nests the new node under it (the
    /// deterministic default only governs the absent/null case).
    #[test]
    fn host_create_node_explicit_parent_nests_under_it() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let parent_id = service.snapshot().nodes[0].id.clone();
        let mut host = EditorHost::with_service(service);

        let response = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
                "options",
                object([
                    ("name", "Child".to_string().into()),
                    ("parent", parent_id.clone().into()),
                    ("dimension", "3d".to_string().into()),
                ]),
            ),
        );

        assert!(
            response.is_success(),
            "explicit-parent create: {response:?}"
        );
        let node_id = response.value.unwrap().as_str().unwrap().to_string();
        let node = host
            .service()
            .snapshot()
            .nodes
            .into_iter()
            .find(|node| node.id == node_id)
            .expect("created node is in the snapshot");
        assert_eq!(node.parent_id.as_deref(), Some(parent_id.as_str()));
    }

    /// Regression (live-found): the create-edge failure reads as a CREATE error
    /// and never leaks the transient new node id (it is rolled back and never
    /// observable, so an agent that tried to GetNode it would 404). It must name
    /// the parent id and both kinds, framed as "cannot create".
    #[test]
    fn host_create_node_edge_failure_says_create_and_hides_transient_id() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        service.select_nodes(&[]);
        let mut host = EditorHost::with_service(service);

        // A top-level general parent, then a 2D child under it (forbidden edge).
        let parent_response = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
                "options",
                object([("dimension", "general".to_string().into())]),
            ),
        );
        let parent_id = parent_response.value.unwrap().as_str().unwrap().to_string();

        let response = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
                "options",
                object([
                    ("parent", parent_id.clone().into()),
                    ("dimension", "2d".to_string().into()),
                ]),
            ),
        );

        let error = response.error.expect("2D under general parent fails");
        assert_eq!(error.kind, EditorHostErrorKind::State);
        // Framed as a creation error that names the parent and both kinds.
        assert!(
            error.message.contains("cannot create"),
            "message frames a create, got: {}",
            error.message
        );
        assert!(
            error.message.contains(&parent_id)
                && error.message.contains("2D")
                && error.message.contains("General"),
            "message names the parent id and both kinds, got: {}",
            error.message
        );
        assert!(
            !error.message.contains("reparent"),
            "a create must not be phrased as a reparent, got: {}",
            error.message
        );
        // The transient new-node id is never observable: only the root and the
        // general parent exist, so no third id leaked into the message. (Assert
        // no extra node was attached under the general parent either.)
        assert!(!host
            .service()
            .snapshot()
            .nodes
            .iter()
            .any(|node| node.parent_id.as_deref() == Some(parent_id.as_str())));
    }

    /// Build a host whose project carries a saved node asset, returning the host,
    /// the asset's project-relative path, and the tempdir guard (which the caller
    /// must keep alive so the asset resolves off disk). Used by the instantiate
    /// determinism tests below.
    fn host_with_saved_node_asset() -> (EditorHost, String, tempfile::TempDir) {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (mut service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        // A child node to capture as a reusable node asset.
        let (_, child_id) = service.create_node_with_options(
            Some("Reusable"),
            crate::state::NewNodeParent::TopLevel,
            None,
            NodeDimension::D3,
        );
        let child_id = child_id.expect("child node created");
        let mut host = EditorHost::with_service(service);
        let saved = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.World.NodeAssets.CreateNodeAsset")
                .with_argument("node", child_id.into())
                .with_argument("name", "Reusable".into()),
        );
        assert!(saved.is_success(), "save node asset: {saved:?}");
        let asset_path = saved.value.unwrap().as_str().unwrap().to_string();
        (host, asset_path, temp)
    }

    #[test]
    fn host_route_edits_node_asset_node_field() {
        let (mut host, asset_path, temp) = host_with_saved_node_asset();
        let asset_id = host
            .service()
            .snapshot()
            .assets
            .iter()
            .find(|asset| asset.path == asset_path)
            .unwrap()
            .id
            .clone();
        let project_dir = temp.path().join("sample-project");
        let node_path = project_dir.join(&asset_path);
        let node_toml = acacia_node::read_node_file(&node_path).unwrap();
        let node_file: acacia_node::NodeFile = toml::from_str(&node_toml).unwrap();
        let node_id = node_file.nodes[0].id.to_string();

        let response = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Assets.NodeAssets.SetNodeField")
                .with_argument("asset", asset_id.into())
                .with_argument("node", node_id.into())
                .with_argument("field", "name".into())
                .with_argument("value", "Card QA".into()),
        );

        assert!(response.is_success(), "edit node asset field: {response:?}");
        let node_toml = acacia_node::read_node_file(&node_path).unwrap();
        let node_file: acacia_node::NodeFile = toml::from_str(&node_toml).unwrap();
        assert_eq!(node_file.nodes[0].name, "Card QA");
    }

    /// Regression (live-found): Instantiate is deterministic too. An absent
    /// `parent` lands the new instance at the top level of the open node file,
    /// independent of the current selection.
    #[test]
    fn host_instantiate_absent_parent_ignores_selection_and_lands_top_level() {
        let (mut host, asset_path, _temp) = host_with_saved_node_asset();
        // Select an existing node; instantiate must still land at top level.
        let selected = host.service().snapshot().nodes[0].id.clone();
        host.service_mut().select_node(&selected);

        let response = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.World.NodeAssets.Instantiate")
                .with_argument("nodeAssetPath", asset_path.into()),
        );

        assert!(
            response.is_success(),
            "absent-parent instantiate: {response:?}"
        );
        let node_id = response.value.unwrap().as_str().unwrap().to_string();
        let node = host
            .service()
            .snapshot()
            .nodes
            .into_iter()
            .find(|node| node.id == node_id)
            .expect("instance is in the snapshot");
        assert!(
            node.parent_id.is_none(),
            "absent parent must land at top level regardless of selection, got {:?}",
            node.parent_id
        );
    }

    /// Same determinism guarantee for Instantiate with an explicit JSON `null`
    /// parent.
    #[test]
    fn host_instantiate_null_parent_ignores_selection_and_lands_top_level() {
        let (mut host, asset_path, _temp) = host_with_saved_node_asset();
        let selected = host.service().snapshot().nodes[0].id.clone();
        host.service_mut().select_node(&selected);

        let response = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.World.NodeAssets.Instantiate")
                .with_argument("nodeAssetPath", asset_path.into())
                .with_argument("parent", EditorHostValue::Null),
        );

        assert!(
            response.is_success(),
            "null-parent instantiate: {response:?}"
        );
        let node_id = response.value.unwrap().as_str().unwrap().to_string();
        let node = host
            .service()
            .snapshot()
            .nodes
            .into_iter()
            .find(|node| node.id == node_id)
            .expect("instance is in the snapshot");
        assert!(
            node.parent_id.is_none(),
            "null parent must land at top level regardless of selection, got {:?}",
            node.parent_id
        );
    }

    #[test]
    fn host_routes_component_field_edit_by_entity_id() {
        let (mut host, node_id) = audio_listener_host();

        let response = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.World.WorldInspector.SetComponentField")
                .with_argument("node", node_id.clone().into())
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
            EditorHostRequest::command("Acacia.Editor.World.WorldInspector.SetComponentField")
                .with_argument("node", node_id.into())
                .with_argument("component", "AudioListener".into())
                .with_argument("field", "volume".into()),
        );

        assert_eq!(
            response.error.unwrap().kind,
            EditorHostErrorKind::InvalidArguments
        );
    }

    #[test]
    fn host_routes_typed_inspector_schema_values_and_component_lifecycle() {
        let (mut host, node_id) = audio_listener_host();
        let listener_ref = object([
            ("stableId", "acacia.audio.AudioListener".into()),
            ("displayName", "Audio Listener".into()),
        ]);
        let emitter_ref = object([
            ("stableId", "acacia.audio.AudioEmitter".into()),
            ("displayName", "Audio Emitter".into()),
        ]);

        let schemas = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetComponentSchemas")
                .with_argument("node", node_id.clone().into()),
        );
        assert!(schemas.is_success());
        let EditorHostValue::List(schemas) = schemas.value.unwrap() else {
            panic!("expected schema list");
        };
        assert_eq!(schemas.len(), 1);
        assert_eq!(string_field(&schemas[0], "displayName"), "Audio Listener");
        let properties = list_field(&schemas[0], "properties");
        assert_eq!(string_field(&properties[0], "kind"), "Float");

        let value = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetValue")
                .with_argument("node", node_id.clone().into())
                .with_argument("componentType", listener_ref)
                .with_argument("path", "volume".into()),
        );
        assert!(value.is_success());
        assert_eq!(
            string_field(value.value.as_ref().unwrap(), "kind"),
            "Double"
        );
        assert_eq!(f64_field(value.value.as_ref().unwrap(), "doubleValue"), 1.0);

        let attachable = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetAttachableComponents")
                .with_argument("node", node_id.clone().into()),
        );
        assert!(attachable.is_success());
        let EditorHostValue::List(attachable) = attachable.value.unwrap() else {
            panic!("expected attachable list");
        };
        assert!(attachable
            .iter()
            .any(|schema| string_field(schema, "displayName") == "Audio Emitter"));

        let attached = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.AttachComponent")
                .with_argument("node", node_id.clone().into())
                .with_argument("componentType", emitter_ref.clone()),
        );
        assert!(attached.is_success());

        let edited = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.SetValue")
                .with_argument("node", node_id.clone().into())
                .with_argument("componentType", emitter_ref.clone())
                .with_argument("path", "gain".into())
                .with_argument(
                    "value",
                    object([
                        ("kind", "Double".into()),
                        ("doubleValue", EditorHostValue::F64(0.5)),
                    ]),
                ),
        );
        assert!(edited.is_success());
        let edited_value = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetValue")
                .with_argument("node", node_id.clone().into())
                .with_argument("componentType", emitter_ref.clone())
                .with_argument("path", "gain".into()),
        );
        assert_eq!(
            f64_field(edited_value.value.as_ref().unwrap(), "doubleValue"),
            0.5
        );

        let reset = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.ResetComponent")
                .with_argument("node", node_id.clone().into())
                .with_argument("componentType", emitter_ref.clone()),
        );
        assert!(reset.is_success());
        let reset_value = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetValue")
                .with_argument("node", node_id.clone().into())
                .with_argument("componentType", emitter_ref.clone())
                .with_argument("path", "gain".into()),
        );
        assert_eq!(
            f64_field(reset_value.value.as_ref().unwrap(), "doubleValue"),
            0.75
        );

        let context = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.Inspect")
                .with_argument("node", node_id.clone().into()),
        );
        assert!(context.is_success());
        assert_eq!(
            list_field(context.value.as_ref().unwrap(), "nodes").len(),
            1
        );
        assert_eq!(
            list_field(context.value.as_ref().unwrap(), "components").len(),
            2
        );

        let removed = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.RemoveComponent")
                .with_argument("node", node_id.clone().into())
                .with_argument("componentType", emitter_ref),
        );
        assert!(removed.is_success());
        let schemas = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetComponentSchemas")
                .with_argument("node", node_id.into()),
        );
        let EditorHostValue::List(schemas) = schemas.value.unwrap() else {
            panic!("expected schema list");
        };
        assert!(!schemas
            .iter()
            .any(|schema| string_field(schema, "displayName") == "Audio Emitter"));
    }

    #[test]
    fn host_routes_launcher_open_project_and_recents() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let recents = temp.path().join("recents.toml");
        let launcher = LauncherService::with_recents_path(&recents);
        launcher
            .create_project(&project_dir, crate::project::ProjectTemplate::Default)
            .unwrap();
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
            ComponentDimension::Any,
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

        // Author a project on disk whose startup world's root node carries an
        // AudioListener component, then persist it.
        let mut authoring = EditorState::default();
        crate::project::create_project_into_state(
            &mut authoring,
            &project_dir,
            crate::project::ProjectTemplate::Default,
        )
        .unwrap();
        let mut nodes = authoring.snapshot().nodes;
        let mut listener = toml::Table::new();
        listener.insert("volume".to_string(), toml::Value::Float(0.25));
        nodes[0]
            .components
            .insert("AudioListener".to_string(), toml::Value::Table(listener));
        authoring.set_nodes(nodes);
        crate::project::save_project_world_from_state(&authoring).unwrap();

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
        let root_id = host.service().snapshot().nodes[0].id.clone();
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
    fn host_engine_packages_routes_list_and_write_requested_packages() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("package-routes");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let mut host = EditorHost::with_service(service);

        let listed = host.dispatch(EditorHostRequest::value(
            "Acacia.Editor.Packages.EnginePackages.GetPackages",
        ));
        assert!(listed.is_success(), "GetPackages failed: {listed:?}");
        let EditorHostValue::Object(fields) = listed.value.unwrap() else {
            panic!("GetPackages should return an object");
        };
        let EditorHostValue::List(enabled) = fields.get("enabled").unwrap() else {
            panic!("enabled should be a list");
        };
        assert!(
            enabled
                .iter()
                .any(|value| value.as_str() == Some("acacia-core")),
            "resolved package list must include required core package"
        );
        assert!(
            !enabled
                .iter()
                .any(|value| value.as_str() == Some("acacia-editor")),
            "project package list must not include editor tooling package"
        );

        let set = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Packages.EnginePackages.SetEnabled")
                .with_argument(
                    "enabled",
                    EditorHostValue::List(vec!["acacia-ui".into(), "acacia-render2d".into()]),
                ),
        );
        assert!(set.is_success(), "SetEnabled failed: {set:?}");
        let manifest = std::fs::read_to_string(project_dir.join("acacia.toml")).unwrap();
        assert!(manifest.contains(r#""acacia-ui""#));
        assert!(manifest.contains(r#""acacia-render2d""#));
        assert!(!manifest.contains("[plugins]"));
    }

    #[test]
    fn host_engine_packages_set_rejects_required_engine_package() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("package-required");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
        let mut host = EditorHost::with_service(service);

        let response = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Packages.EnginePackages.SetEnabled")
                .with_argument("enabled", EditorHostValue::List(vec!["acacia-core".into()])),
        );

        assert_eq!(
            response.error.unwrap().kind,
            EditorHostErrorKind::InvalidArguments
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
    fn host_reports_script_reload_state_policy_and_lock() {
        let mut host = EditorHost::new();

        let initial = host.dispatch(EditorHostRequest::value(
            "Acacia.Editor.Scripting.ScriptReloadState",
        ));
        assert!(initial.is_success());
        let initial_value = initial.value.as_ref().expect("state value");
        assert_eq!(string_field(initial_value, "state"), "Idle");
        assert_eq!(string_field(initial_value, "policy"), "ReloadAndContinue");
        assert!(!bool_field(initial_value, "locked"));

        let locked = host.dispatch(EditorHostRequest::command(
            "Acacia.Editor.Scripting.LockScriptReload",
        ));
        assert!(locked.is_success());
        let after_lock = host.dispatch(EditorHostRequest::value(
            "Acacia.Editor.Scripting.ScriptReloadState",
        ));
        assert!(bool_field(
            after_lock.value.as_ref().expect("state value"),
            "locked"
        ));

        let unlocked = host.dispatch(EditorHostRequest::command(
            "Acacia.Editor.Scripting.UnlockScriptReload",
        ));
        assert!(unlocked.is_success());
        let after_unlock = host.dispatch(EditorHostRequest::value(
            "Acacia.Editor.Scripting.ScriptReloadState",
        ));
        assert!(!bool_field(
            after_unlock.value.as_ref().expect("state value"),
            "locked"
        ));
    }

    #[test]
    fn host_script_change_policy_accepts_only_v1_names() {
        let mut host = EditorHost::new();

        let accepted = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Scripting.SetScriptChangePolicy")
                .with_argument("policy", "ReloadAfterPlay".into()),
        );
        assert!(accepted.is_success());
        let value = accepted.value.as_ref().expect("policy value");
        assert_eq!(string_field(value, "policy"), "ReloadAfterPlay");

        let rejected = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Scripting.SetScriptChangePolicy")
                .with_argument("policy", "reload_after_play".into()),
        );
        assert_eq!(
            rejected.error.unwrap().kind,
            EditorHostErrorKind::InvalidArguments
        );
    }

    #[test]
    fn host_lists_builtin_importer_descriptors() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let launcher = LauncherService::new();
        launcher
            .create_project(&project_dir, crate::project::ProjectTemplate::Default)
            .unwrap();
        let mut host = EditorHost::with_parts(EditorService::new(), launcher);

        let opened = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Launcher.Launcher.OpenProject")
                .with_argument("path", project_dir.display().to_string().into()),
        );
        assert!(opened.is_success());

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
        assert!(importers
            .iter()
            .all(|value| !string_field(value, "displayName").contains("fallback")));
    }

    #[test]
    fn host_commits_managed_import_outputs_to_project_assets() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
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
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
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

    fn script_attach_host() -> (EditorHost, String) {
        let node_id = uuid::Uuid::new_v4().to_string();
        let node = Node::new(node_id.clone(), "Player");
        let mut state = EditorState::default();
        state.set_nodes(vec![node]);
        state.set_script_behavior_manifest(
            vec![crate::state::ScriptBehaviorEntry {
                full_name: "Game.SampleBehaviour".to_string(),
                simple_name: "SampleBehaviour".to_string(),
                type_id: 1,
                callback_mask: 0,
                dimension: crate::state::ScriptDimension::General,
                fields: Vec::new(),
            }],
            None,
        );
        (
            EditorHost::with_service(EditorService::from_state(state)),
            node_id,
        )
    }

    #[test]
    fn host_attaches_and_detaches_scripts_over_routes() {
        let (mut host, node_id) = script_attach_host();

        let available = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetAttachableScripts")
                .with_argument("node", node_id.clone().into()),
        );
        let Some(EditorHostValue::List(scripts)) = available.value else {
            panic!("expected script list");
        };
        assert_eq!(
            scripts,
            vec![EditorHostValue::String("Game.SampleBehaviour".into())]
        );

        let attach = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.AttachScript")
                .with_argument("node", node_id.clone().into())
                .with_argument("script", "Game.SampleBehaviour".into()),
        );
        assert!(attach.is_success(), "attach failed: {:?}", attach.error);
        assert!(host
            .service()
            .snapshot()
            .nodes
            .iter()
            .find(|node| node.id == node_id)
            .unwrap()
            .scripts
            .contains_key("Game.SampleBehaviour"));

        // The script no longer appears as attachable once attached.
        let available = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetAttachableScripts")
                .with_argument("node", node_id.clone().into()),
        );
        let Some(EditorHostValue::List(scripts)) = available.value else {
            panic!("expected script list");
        };
        assert!(scripts.is_empty());

        let detach = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.DetachScript")
                .with_argument("node", node_id.clone().into())
                .with_argument("script", "Game.SampleBehaviour".into()),
        );
        assert!(detach.is_success(), "detach failed: {:?}", detach.error);
        assert!(!host
            .service()
            .snapshot()
            .nodes
            .iter()
            .find(|node| node.id == node_id)
            .unwrap()
            .scripts
            .contains_key("Game.SampleBehaviour"));
    }

    #[test]
    fn host_attach_script_requires_script_argument() {
        let (mut host, node_id) = script_attach_host();
        let response = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.AttachScript")
                .with_argument("node", node_id.into()),
        );
        assert_eq!(
            response.error.unwrap().kind,
            EditorHostErrorKind::InvalidArguments
        );
    }

    #[test]
    fn host_dispatches_serialized_json_requests() {
        let temp = tempfile::tempdir().unwrap();
        let project_dir = temp.path().join("sample-project");
        let (service, _) =
            EditorService::create_project(&project_dir, crate::project::ProjectTemplate::Default)
                .unwrap();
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
