#![allow(dead_code)]

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use acacia_editor::state::NodeDimension;
use serde::Deserialize;

type LoadStartupDeclarationsFn =
    unsafe extern "C" fn(*const u8, i32, *mut *mut u8, *mut i32) -> i32;
type FreeStartupDeclarationsFn = unsafe extern "C" fn();
type StartupStringFn = unsafe extern "C" fn(*const u8, i32) -> i32;
type StartupShutdownFn = unsafe extern "C" fn();

const BOOTSTRAP_TYPE: &str = "Acacia.Editor.EditorPluginBootstrap, Acacia.Editor";

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedEditorDeclarations {
    #[serde(default)]
    pub windows: Vec<EditorWindowDeclaration>,
    #[serde(default)]
    pub commands: Vec<CommandDeclaration>,
    #[serde(default)]
    pub menu_items: Vec<MenuItemDeclaration>,
    #[serde(default)]
    pub shortcuts: Vec<ShortcutDeclaration>,
    #[serde(default)]
    pub node_creations: Vec<NodeCreationDeclaration>,
    #[serde(default)]
    pub tools: Vec<EditorToolDeclaration>,
    #[serde(default)]
    pub asset_actions: Vec<AssetActionDeclaration>,
    #[serde(default)]
    pub asset_preview_providers: Vec<AssetPreviewProviderDeclaration>,
    #[serde(default)]
    pub asset_importers: Vec<AssetImporterDeclaration>,
    #[serde(default)]
    pub asset_postprocessors: Vec<ManagedTypeDeclaration>,
    #[serde(default)]
    pub overlays: Vec<EditorOverlayDeclaration>,
    #[serde(default)]
    pub inspector_editors: Vec<InspectorEditorDeclaration>,
    #[serde(default)]
    pub build_processors: Vec<ManagedTypeDeclaration>,
    #[serde(default)]
    pub loaded_plugin_assemblies: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorWindowDeclaration {
    pub id: String,
    pub title: String,
    pub category: String,
    pub default_dock_area: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandDeclaration {
    pub id: String,
    pub display_name: String,
    pub category: String,
    pub description: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuItemDeclaration {
    pub path: String,
    pub command_id: String,
    pub order: i32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutDeclaration {
    pub command_id: String,
    pub shortcut: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeCreationDeclaration {
    pub id: String,
    pub menu_path: String,
    pub display_name: String,
    pub dimension: String,
    #[serde(default)]
    pub components: Vec<ComponentTypeDeclaration>,
    pub icon_id: String,
    pub order: i32,
    pub placement: String,
}

impl NodeCreationDeclaration {
    pub fn dimension_kind(&self) -> Option<NodeDimension> {
        match self.dimension.as_str() {
            "general" => Some(NodeDimension::General),
            "2d" => Some(NodeDimension::D2),
            "3d" => Some(NodeDimension::D3),
            _ => None,
        }
    }

    pub fn menu_title(&self) -> String {
        self.menu_path
            .strip_prefix("Create/")
            .filter(|value| !value.is_empty())
            .unwrap_or(self.display_name.as_str())
            .to_string()
    }

    pub fn component_names(&self) -> Vec<&str> {
        self.components
            .iter()
            .map(|component| component.stable_id.as_str())
            .collect()
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComponentTypeDeclaration {
    pub stable_id: String,
    pub display_name: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorToolDeclaration {
    pub id: String,
    pub display_name: String,
    pub tool: String,
    #[serde(default)]
    pub dimensions: Vec<String>,
    pub icon_id: String,
    pub order: i32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetActionDeclaration {
    pub id: String,
    pub menu_path: String,
    pub display_name: String,
    #[serde(default)]
    pub extensions: Vec<String>,
    pub icon_id: String,
    pub order: i32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetPreviewProviderDeclaration {
    pub id: String,
    pub display_name: String,
    #[serde(default)]
    pub extensions: Vec<String>,
    pub order: i32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetImporterDeclaration {
    pub id: String,
    pub display_name: String,
    #[serde(default)]
    pub extensions: Vec<String>,
    pub version: i32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ManagedTypeDeclaration {
    pub type_name: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorOverlayDeclaration {
    pub id: String,
    pub title: String,
    pub mode: String,
    pub order: i32,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectorEditorDeclaration {
    pub id: String,
    pub component_type: ComponentTypeDeclaration,
    pub display_name: String,
    pub priority: i32,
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
    Scripting(#[from] acacia_scripting::hosting::runtime::ScriptingError),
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
    Scripting(#[from] acacia_scripting::hosting::runtime::ScriptingError),
}

pub fn load_startup_declarations() -> Result<ManagedEditorDeclarations, ManagedEditorLoadError> {
    let dotnet_dir = resolve_dotnet_dir().ok_or(ManagedEditorLoadError::DotnetDirNotFound)?;
    let runtime_config = required_file(dotnet_dir.join("Acacia.Editor.runtimeconfig.json"))?;
    let editor_dll = required_file(dotnet_dir.join("Acacia.Editor.dll"))?;
    let plugin_paths = editor_plugin_paths();
    let plugin_paths_json =
        serde_json::to_string(&plugin_paths).map_err(ManagedEditorLoadError::PluginListEncode)?;

    let host = acacia_runtime::shared_coreclr_host(&runtime_config)?;
    let load = resolve_callback::<LoadStartupDeclarationsFn>(
        host.runtime(),
        &editor_dll,
        "LoadStartupDeclarations",
    )?;
    let free = resolve_callback::<FreeStartupDeclarationsFn>(
        host.runtime(),
        &editor_dll,
        "FreeStartupDeclarations",
    )?;

    let mut result_ptr: *mut u8 = std::ptr::null_mut();
    let mut result_len: i32 = 0;
    let bytes = plugin_paths_json.as_bytes();
    let bytes_len =
        i32::try_from(bytes.len()).map_err(|_| ManagedEditorLoadError::InvalidBuffer)?;
    let rc = unsafe { load(bytes.as_ptr(), bytes_len, &mut result_ptr, &mut result_len) };
    if rc != 0 {
        return Err(ManagedEditorLoadError::BootstrapFailed {
            code: rc,
            detail: std::env::var("ACACIA_EDITOR_PLUGIN_LOAD_ERROR")
                .ok()
                .filter(|value| !value.trim().is_empty())
                .unwrap_or_else(|| "no managed error detail was provided".to_string()),
        });
    }

    if result_ptr.is_null() || result_len < 0 {
        unsafe { free() };
        return Err(ManagedEditorLoadError::InvalidBuffer);
    }

    let result_len =
        usize::try_from(result_len).map_err(|_| ManagedEditorLoadError::InvalidBuffer)?;
    let json = unsafe {
        let slice = std::slice::from_raw_parts(result_ptr, result_len);
        std::str::from_utf8(slice)?.to_owned()
    };
    unsafe { free() };

    let declarations: ManagedEditorDeclarations = serde_json::from_str(&json)?;
    validate_declarations(&declarations)?;
    Ok(declarations)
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
    let host = acacia_runtime::shared_coreclr_host(&runtime_config)?;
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
    let host = acacia_runtime::shared_coreclr_host(&runtime_config)?;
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

fn resolve_callback<T>(
    runtime: &acacia_scripting::hosting::runtime::CoreClrRuntime,
    editor_dll: &Path,
    method: &str,
) -> Result<T, acacia_scripting::hosting::runtime::ScriptingError> {
    assert!(
        std::mem::size_of::<T>() == std::mem::size_of::<*mut c_void>(),
        "managed editor callback type size must match pointer size"
    );
    let ptr = runtime.get_function_pointer(editor_dll, BOOTSTRAP_TYPE, method)?;
    Ok(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&ptr) })
}

fn validate_declarations(
    declarations: &ManagedEditorDeclarations,
) -> Result<(), ManagedEditorLoadError> {
    for declaration in &declarations.node_creations {
        if declaration.dimension_kind().is_none() {
            return Err(ManagedEditorLoadError::UnsupportedDimension {
                id: declaration.id.clone(),
                dimension: declaration.dimension.clone(),
            });
        }
    }
    for declaration in &declarations.windows {
        match declaration.default_dock_area.as_str() {
            "Left" | "Right" | "Top" | "Bottom" | "Center" | "Floating" => {}
            area => {
                return Err(ManagedEditorLoadError::UnsupportedDockArea {
                    id: declaration.id.clone(),
                    area: area.to_string(),
                });
            }
        }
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

fn resolve_dotnet_dir() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("ACACIA_EDITOR_DOTNET_DIR").map(PathBuf::from) {
        if is_editor_dotnet_dir(&path) {
            return Some(path);
        }
    }

    candidate_dotnet_dirs()
        .into_iter()
        .find(|path| is_editor_dotnet_dir(path))
}

fn candidate_dotnet_dirs() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(current_exe) = std::env::current_exe() {
        if let Some(macos_dir) = current_exe.parent() {
            if let Some(contents_dir) = macos_dir.parent() {
                candidates.push(contents_dir.join("lib/dotnet"));
            }
        }
    }
    if let Ok(current_dir) = std::env::current_dir() {
        candidates.push(current_dir.join("target/dev-app/acacia.app/Contents/lib/dotnet"));
        candidates.push(current_dir.join("dotnet/Acacia/Editor/bin/Debug/net10.0"));
    }
    candidates
}

fn is_editor_dotnet_dir(path: &Path) -> bool {
    path.join("Acacia.Editor.dll").is_file()
        && path.join("Acacia.Editor.runtimeconfig.json").is_file()
}

fn editor_plugin_paths() -> Vec<String> {
    std::env::var_os("ACACIA_EDITOR_PLUGIN_ASSEMBLIES")
        .map(|value| {
            std::env::split_paths(&value)
                .map(|path| path.to_string_lossy().to_string())
                .filter(|path| !path.trim().is_empty())
                .collect()
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(creation.dimension_kind(), Some(NodeDimension::D2));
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
            asset_importers: Vec::new(),
            asset_postprocessors: Vec::new(),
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
}
