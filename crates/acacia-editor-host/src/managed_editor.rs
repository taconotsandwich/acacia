#![allow(dead_code, unused_imports)]

use std::path::{Path, PathBuf};

#[path = "managed_editor/bootstrap.rs"]
mod bootstrap;
#[path = "managed_editor/declarations.rs"]
mod declarations;
mod gizmos;
mod invocations;
mod snapshots;
mod tools;
pub use gizmos::ManagedGizmoDrawing;
pub use snapshots::{open_windows, viewport_overlays, ViewportOverlayState};
pub use tools::{
    activate_tool, draw_tool, tool_key, tool_pointer, ToolModifiers, ToolPointer, ToolPointerPhase,
    ToolResponse,
};
pub(crate) mod live_host;
mod node_creation;
#[path = "managed_editor/paths.rs"]
mod paths;
#[path = "managed_editor/producer.rs"]
mod producer;
mod project;
pub use invocations::{ExtensionInvocations, ExtensionProvider, LoadedEditorDeclarations};
pub use node_creation::create_node_from_declaration;
#[path = "managed_editor/rust_producer.rs"]
mod rust_producer;

pub use bootstrap::load_startup_declarations;
pub use declarations::{
    AssetActionDeclaration, AssetPreviewProviderDeclaration, CommandDeclaration,
    ComponentTypeDeclaration, EditorOverlayDeclaration, EditorSettingsPageDeclaration,
    EditorToolDeclaration, EditorWindowDeclaration, InspectorEditorDeclaration,
    ManagedEditorDeclarations, ManagedTypeDeclaration, MenuItemDeclaration,
    NodeCreationDeclaration, ShortcutDeclaration,
};

pub use producer::{default_declaration_producer, CoreClrDeclarationProducer, DeclarationProducer};
pub use project::{
    apply_declared_tools, apply_startup_inspector_editors, apply_startup_settings_pages,
    load_builtin_editor_declarations, load_project_editor_declarations,
    load_project_startup_declarations,
};
pub use rust_producer::RustDeclarationProducer;

use bootstrap::{resolve_callback, StartupShutdownFn, StartupStringFn};
use paths::resolve_dotnet_dir;

static MANAGED_EDITOR_DOTNET: std::sync::OnceLock<acacia_scripting_build::DotnetSdk> =
    std::sync::OnceLock::new();

fn managed_editor_dotnet() -> Result<
    &'static acacia_scripting_build::DotnetSdk,
    acacia_script_cs::hosting::runtime::ScriptingError,
> {
    if let Some(dotnet) = MANAGED_EDITOR_DOTNET.get() {
        return Ok(dotnet);
    }
    let dotnet =
        acacia_scripting_build::ensure_pinned_dotnet_sdk(&Default::default()).map_err(|error| {
            acacia_script_cs::hosting::runtime::ScriptingError::ManagedLoadFailed(format!(
                "prepare pinned .NET SDK for managed editor: {error}"
            ))
        })?;
    let _ = MANAGED_EDITOR_DOTNET.set(dotnet);
    Ok(MANAGED_EDITOR_DOTNET
        .get()
        .expect("successful managed editor SDK provisioning must be cached"))
}

fn shared_managed_editor_host(
    runtime_config: &Path,
) -> Result<
    &'static acacia_script_cs::hosting::bridge::CoreClrHost,
    acacia_script_cs::hosting::runtime::ScriptingError,
> {
    let dotnet = managed_editor_dotnet()?;
    let hostfxr = dotnet.hostfxr_path().map_err(|error| {
        acacia_script_cs::hosting::runtime::ScriptingError::ManagedLoadFailed(format!(
            "resolve pinned hostfxr for managed editor: {error}"
        ))
    })?;
    acacia_runtime::shared_coreclr_host_with_hostfxr(
        runtime_config,
        &hostfxr,
        acacia_script_cs::hosting::abi::ManagedHostKind::Editor,
    )
}

#[derive(Debug, thiserror::Error)]
pub enum ManagedEditorLoadError {
    #[error("managed editor dotnet directory was not found; set ACACIA_EDITOR_DOTNET_DIR or build the editor bundle")]
    DotnetDirNotFound,
    #[error("managed editor file was not found: {0}")]
    MissingFile(String),
    #[error("managed editor plugin list could not be encoded: {0}")]
    PluginListEncode(serde_json::Error),
    #[error("managed editor bootstrap returned code {code}: {detail}")]
    BootstrapFailed { code: i32, detail: String },
    #[error("managed editor bootstrap returned an invalid buffer")]
    InvalidBuffer,
    #[error("managed editor bootstrap returned non-UTF8 JSON: {0}")]
    Utf8(#[from] std::str::Utf8Error),
    #[error(transparent)]
    Declaration(#[from] acacia_script_manifest::editor::DeclarationError),
    #[error("project editor declarations could not be loaded: {0}")]
    Project(String),
    #[error(transparent)]
    Scripting(#[from] acacia_script_cs::hosting::runtime::ScriptingError),
}

#[derive(Debug, thiserror::Error)]
pub enum ManagedEditorInvokeError {
    #[error("managed editor dotnet directory was not found; set ACACIA_EDITOR_DOTNET_DIR or build the editor bundle")]
    DotnetDirNotFound,
    #[error("managed editor file was not found: {0}")]
    MissingFile(String),
    #[error("managed editor invocation value was too large")]
    InvalidInput,
    #[error("managed editor bootstrap returned code {code}: {detail}")]
    BootstrapFailed { code: i32, detail: String },
    #[error(transparent)]
    Scripting(#[from] acacia_script_cs::hosting::runtime::ScriptingError),
}

pub fn execute_command(command_id: &str) -> Result<(), ManagedEditorInvokeError> {
    invoke_startup_string("ExecuteStartupCommand", command_id)
}

pub fn open_window(window_id: &str) -> Result<(), ManagedEditorInvokeError> {
    invoke_startup_string("OpenStartupWindow", window_id)
}

pub fn close_window(window_id: &str) -> Result<(), ManagedEditorInvokeError> {
    invoke_startup_string("CloseStartupWindow", window_id)
}

/// Create the declared overlays of viewport `viewport_id` in the managed session.
pub fn open_viewport(viewport_id: &str) -> Result<(), ManagedEditorInvokeError> {
    invoke_startup_string("OpenStartupViewport", viewport_id)
}

/// Destroy the overlays viewport `viewport_id` holds in the managed session.
pub fn close_viewport(viewport_id: &str) -> Result<(), ManagedEditorInvokeError> {
    invoke_startup_string("CloseStartupViewport", viewport_id)
}

pub fn shutdown_startup_session() -> Result<(), ManagedEditorInvokeError> {
    let _load = bootstrap::STARTUP_LOAD_GATE
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let dotnet_dir = resolve_dotnet_dir().ok_or(ManagedEditorInvokeError::DotnetDirNotFound)?;
    let runtime_config =
        required_file_for_invoke(dotnet_dir.join("Acacia.Editor.runtimeconfig.json"))?;
    let editor_dll = required_file_for_invoke(dotnet_dir.join("Acacia.Editor.dll"))?;
    let host = shared_managed_editor_host(&runtime_config)?;
    live_host::bind(host.runtime(), &editor_dll)?;
    let shutdown = resolve_callback::<StartupShutdownFn>(
        host.runtime(),
        &editor_dll,
        "ShutdownStartupSession",
    )?;
    unsafe { shutdown() };
    Ok(())
}

fn invoke_startup_string(method: &str, value: &str) -> Result<(), ManagedEditorInvokeError> {
    let dotnet_dir = resolve_dotnet_dir().ok_or(ManagedEditorInvokeError::DotnetDirNotFound)?;
    let runtime_config =
        required_file_for_invoke(dotnet_dir.join("Acacia.Editor.runtimeconfig.json"))?;
    let editor_dll = required_file_for_invoke(dotnet_dir.join("Acacia.Editor.dll"))?;
    let bytes = value.as_bytes();
    let bytes_len =
        i32::try_from(bytes.len()).map_err(|_| ManagedEditorInvokeError::InvalidInput)?;
    let host = shared_managed_editor_host(&runtime_config)?;
    live_host::bind(host.runtime(), &editor_dll)?;
    let invoke = resolve_callback::<StartupStringFn>(host.runtime(), &editor_dll, method)?;
    let rc = unsafe { invoke(bytes.as_ptr(), bytes_len) };
    if rc != 0 {
        return Err(ManagedEditorInvokeError::BootstrapFailed {
            code: rc,
            detail: bootstrap::read_error(host.runtime(), &editor_dll),
        });
    }

    Ok(())
}

fn required_file(path: PathBuf) -> Result<PathBuf, ManagedEditorLoadError> {
    if path.is_file() {
        Ok(path)
    } else {
        Err(ManagedEditorLoadError::MissingFile(
            path.display().to_string(),
        ))
    }
}

fn required_file_for_invoke(path: PathBuf) -> Result<PathBuf, ManagedEditorInvokeError> {
    if path.is_file() {
        Ok(path)
    } else {
        Err(ManagedEditorInvokeError::MissingFile(
            path.display().to_string(),
        ))
    }
}

#[cfg(test)]
#[path = "tests/managed_editor/mod.rs"]
pub(crate) mod tests;

pub mod presentation;
