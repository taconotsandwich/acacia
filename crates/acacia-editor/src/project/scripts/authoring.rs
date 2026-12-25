use std::path::Path;

use acacia_asset::asset_type_for_path;
use acacia_import::ProjectImportService;
use acacia_project::{manifest::ProjectManifest, scaffold};

use crate::state::EditorState;

use super::super::EditorProjectError;
use super::super::asset_registry::{publish_registered_asset, show_registered_asset};
use super::super::journal::take_back_files;
use super::super::paths::open_project_dir_from_state;

/// Create a script in the open project and register its asset, answering the
/// script's path in the project.
pub fn create_project_script_asset(
    service: &ProjectImportService,
    state: &mut EditorState,
    script_name: &str,
) -> Result<String, EditorProjectError> {
    let project_dir = open_project_dir_from_state(state)?;
    let path = write_project_script(&project_dir, script_name)?;
    let store = publish_registered_asset(service, &project_dir, &path, asset_type_for_path(&path))
        .map_err(|error| take_back_files(error, &[(project_dir.join(&path), None)], &[]))?;
    state.mark_scripts_dirty();
    show_registered_asset(service, state, &project_dir, &store, &path);
    state.report_info(format!("Created C# script {path}."), "scripting");
    Ok(path)
}

/// Write a script from the project template, with the C# project it belongs to
/// when there is none, and answer its path in the project. The next import
/// registers its asset.
pub fn write_project_script(project_dir: &Path, script_name: &str) -> Result<String, EditorProjectError> {
    let manifest = ProjectManifest::load(project_dir)?;
    let class_name = normalize_script_class_name(script_name)?;
    require_csharp_scripting_package(&manifest)?;
    scaffold::ensure_csproj(project_dir, &manifest.project.name)?;
    let path = format!("assets/scripts/csharp/{class_name}.cs");
    let script_path = project_dir.join(&path);
    if script_path.exists() {
        return Err(EditorProjectError::ScriptExists(script_path.display().to_string()));
    }
    let namespace = project_script_namespace(&manifest.project.name);
    std::fs::write(&script_path, script_template(&namespace, &class_name))?;
    Ok(path)
}

/// What the editor reports when a project has no C# scripting to build.
pub const NO_SCRIPT_BUILD_MESSAGE: &str = "C# scripting is not enabled for this project; there is nothing to build.";

/// Whether Build Scripts has managed scripts or Rust editor plugins to build.
pub fn project_builds_scripts(project_path: &Path) -> Result<bool, EditorProjectError> {
    let manifest = ProjectManifest::load(project_path)?;
    Ok(!manifest.editor_plugins.is_empty() || manifest.resolve_engine_packages()?.contains("acacia-script-cs"))
}

/// Whether a server's script build has managed scripts to build. Rust editor
/// plugins are the editor's alone, so a project with only those has none.
pub fn project_builds_server_scripts(project_path: &Path) -> Result<bool, EditorProjectError> {
    let manifest = ProjectManifest::load(project_path)?;
    Ok(manifest.resolve_engine_packages()?.contains("acacia-script-cs"))
}

pub(in crate::project) fn require_csharp_scripting_package(
    manifest: &ProjectManifest,
) -> Result<(), EditorProjectError> {
    if manifest.resolve_engine_packages()?.contains("acacia-script-cs") {
        Ok(())
    } else {
        Err(EditorProjectError::EnginePackageDisabled("acacia-script-cs"))
    }
}

pub(in crate::project) fn normalize_script_class_name(value: &str) -> Result<String, EditorProjectError> {
    let value = value.trim();
    let value = value.strip_suffix(".cs").unwrap_or(value);
    if !is_valid_csharp_identifier(value) {
        return Err(EditorProjectError::InvalidScriptName(value.to_string()));
    }
    Ok(value.to_string())
}

fn is_valid_csharp_identifier(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !(first == '_' || first.is_ascii_alphabetic()) {
        return false;
    }
    chars.all(|value| value == '_' || value.is_ascii_alphanumeric()) && !is_csharp_keyword(value)
}

pub(in crate::project) fn project_script_namespace(project_name: &str) -> String {
    scaffold::csharp_project_namespace(project_name)
}

pub(in crate::project) fn script_template(namespace: &str, class_name: &str) -> String {
    format!(
        r#"using Acacia.Engine;

namespace {namespace}.Scripts;

public class {class_name} : AcaciaScript, IStart, IUpdate
{{
    public void Start()
    {{
    }}

    public void Update()
    {{
    }}
}}
"#
    )
}

fn is_csharp_keyword(value: &str) -> bool {
    matches!(
        value,
        "abstract"
            | "as"
            | "base"
            | "bool"
            | "break"
            | "byte"
            | "case"
            | "catch"
            | "char"
            | "checked"
            | "class"
            | "const"
            | "continue"
            | "decimal"
            | "default"
            | "delegate"
            | "do"
            | "double"
            | "else"
            | "enum"
            | "event"
            | "explicit"
            | "extern"
            | "false"
            | "finally"
            | "fixed"
            | "float"
            | "for"
            | "foreach"
            | "goto"
            | "if"
            | "implicit"
            | "in"
            | "int"
            | "interface"
            | "internal"
            | "is"
            | "lock"
            | "long"
            | "namespace"
            | "new"
            | "null"
            | "object"
            | "operator"
            | "out"
            | "override"
            | "params"
            | "private"
            | "protected"
            | "public"
            | "readonly"
            | "ref"
            | "return"
            | "sbyte"
            | "sealed"
            | "short"
            | "sizeof"
            | "stackalloc"
            | "static"
            | "string"
            | "struct"
            | "switch"
            | "this"
            | "throw"
            | "true"
            | "try"
            | "typeof"
            | "uint"
            | "ulong"
            | "unchecked"
            | "unsafe"
            | "ushort"
            | "using"
            | "virtual"
            | "void"
            | "volatile"
            | "while"
    )
}
