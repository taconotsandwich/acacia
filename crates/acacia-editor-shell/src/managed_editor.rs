#![allow(dead_code, unused_imports)]

use std::path::{Path, PathBuf};

#[path = "managed_editor/bootstrap.rs"]
mod bootstrap;
#[path = "managed_editor/declarations.rs"]
mod declarations;
#[path = "managed_editor/paths.rs"]
mod paths;

pub use bootstrap::load_startup_declarations;
pub use declarations::{
    AssetActionDeclaration, AssetPreviewProviderDeclaration, CommandDeclaration,
    ComponentTypeDeclaration, EditorOverlayDeclaration, EditorToolDeclaration,
    EditorWindowDeclaration, InspectorEditorDeclaration, ManagedEditorDeclarations,
    ManagedTypeDeclaration, MenuItemDeclaration, NodeCreationDeclaration, ShortcutDeclaration,
};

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
    let dotnet = acacia_scripting_build::ensure_pinned_dotnet_sdk().map_err(|error| {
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
    #[error("managed editor declaration JSON was invalid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("managed editor declaration '{id}' has unsupported node dimension '{dimension}'")]
    UnsupportedDimension { id: String, dimension: String },
    #[error("managed editor window '{id}' has unsupported dock area '{area}'")]
    UnsupportedDockArea { id: String, area: String },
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

pub fn shutdown_startup_session() -> Result<(), ManagedEditorInvokeError> {
    let dotnet_dir = resolve_dotnet_dir().ok_or(ManagedEditorInvokeError::DotnetDirNotFound)?;
    let runtime_config =
        required_file_for_invoke(dotnet_dir.join("Acacia.Editor.runtimeconfig.json"))?;
    let editor_dll = required_file_for_invoke(dotnet_dir.join("Acacia.Editor.dll"))?;
    let host = shared_managed_editor_host(&runtime_config)?;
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
    let invoke = resolve_callback::<StartupStringFn>(host.runtime(), &editor_dll, method)?;
    let rc = unsafe { invoke(bytes.as_ptr(), bytes_len) };
    if rc != 0 {
        return Err(ManagedEditorInvokeError::BootstrapFailed {
            code: rc,
            detail: std::env::var("ACACIA_EDITOR_PLUGIN_INVOKE_ERROR")
                .ok()
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| "no managed error detail was provided".to_string()),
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
mod tests {
    use super::*;
    use declarations::validate_declarations;

    #[test]
    fn parses_managed_node_declarations() {
        let json = r#"{
            "windows": [],
            "commands": [],
            "menuItems": [],
            "shortcuts": [],
            "nodeCreations": [{
                "id": "acacia.create.camera2d",
                "menuPath": "Create/Camera2D",
                "displayName": "Camera2D",
                "dimension": "2d",
                "components": [{ "stableId": "Camera2D", "displayName": "Camera2D" }],
                "iconId": "photo",
                "order": 30,
                "placement": "none"
            }],
            "tools": [],
            "assetActions": [],
            "assetPreviewProviders": [],
            "overlays": [],
            "inspectorEditors": [],
            "loadedPluginAssemblies": ["Acacia.Editor"]
        }"#;

        let declarations: ManagedEditorDeclarations = serde_json::from_str(json).unwrap();
        validate_declarations(&declarations).unwrap();
        let creation = declarations.node_creations.first().unwrap();
        assert_eq!(
            creation.dimension_kind(),
            Some(acacia_editor::state::NodeDimension::D2)
        );
        assert_eq!(creation.menu_title(), "Camera2D");
        assert_eq!(creation.component_names(), vec!["Camera2D"]);
    }

    #[test]
    fn rejects_unknown_node_dimension() {
        let declarations = ManagedEditorDeclarations {
            windows: Vec::new(),
            commands: Vec::new(),
            menu_items: Vec::new(),
            shortcuts: Vec::new(),
            node_creations: vec![NodeCreationDeclaration {
                id: "bad".to_string(),
                menu_path: "Create/Bad".to_string(),
                display_name: "Bad".to_string(),
                dimension: "ui".to_string(),
                components: Vec::new(),
                icon_id: "document".to_string(),
                order: 0,
                placement: "none".to_string(),
            }],
            tools: Vec::new(),
            asset_actions: Vec::new(),
            asset_preview_providers: Vec::new(),
            overlays: Vec::new(),
            inspector_editors: Vec::new(),
            build_processors: Vec::new(),
            loaded_plugin_assemblies: Vec::new(),
        };

        assert!(matches!(
            validate_declarations(&declarations),
            Err(ManagedEditorLoadError::UnsupportedDimension { .. })
        ));
    }

    #[test]
    fn declarations_and_bootstrap_are_split_from_managed_editor_root() {
        let root_src = include_str!("managed_editor.rs");
        let declarations_src = include_str!("managed_editor/declarations.rs");
        let bootstrap_src = include_str!("managed_editor/bootstrap.rs");

        assert!(
            root_src.contains("#[path = \"managed_editor/declarations.rs\"]\nmod declarations;"),
            "managed editor root must load declarations through a focused module"
        );
        assert!(
            root_src.contains("#[path = \"managed_editor/bootstrap.rs\"]\nmod bootstrap;"),
            "managed editor root must load FFI bootstrap through a focused module"
        );

        for name in [
            "EditorWindowDeclaration",
            "CommandDeclaration",
            "MenuItemDeclaration",
            "ShortcutDeclaration",
            "NodeCreationDeclaration",
            "ComponentTypeDeclaration",
            "EditorToolDeclaration",
            "AssetActionDeclaration",
            "AssetPreviewProviderDeclaration",
            "ManagedTypeDeclaration",
            "EditorOverlayDeclaration",
            "InspectorEditorDeclaration",
            "ManagedEditorDeclarations",
        ] {
            let declaration = format!("{}{}", "pub struct ", name);
            assert!(
                !root_src.contains(&declaration),
                "managed editor root must not own declaration struct `{declaration}`"
            );
            assert!(
                declarations_src.contains(&declaration),
                "declarations module must own `{declaration}`"
            );
        }

        for (prefix, name) in [
            ("fn ", "load_startup_declarations("),
            ("fn ", "resolve_callback<T>("),
        ] {
            let helper = format!("{prefix}{name}");
            assert!(
                !root_src.contains(&helper),
                "managed editor root must not own FFI bootstrap helper `{helper}`"
            );
            assert!(
                bootstrap_src.contains(&helper),
                "bootstrap module must own helper `{helper}`"
            );
        }
    }
}
