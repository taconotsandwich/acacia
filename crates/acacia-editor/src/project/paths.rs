use std::path::{Component, Path, PathBuf};

use acacia_asset::{
    registry::{AssetRegistry, RegistryEntry},
    AssetKey,
};
use acacia_core::AssetId;

use crate::state::EditorState;

use super::{journal::AssetFileMove, EditorProjectError};

pub(super) fn source_path_from_registry_path(path: &str) -> String {
    path.split_once('#')
        .map(|(source, _)| source.to_string())
        .unwrap_or_else(|| path.to_string())
}

pub(super) fn resolve_asset_source_file(
    project_dir: &Path,
    source_path: &str,
) -> Result<Option<PathBuf>, EditorProjectError> {
    let project_root = project_dir.canonicalize()?;
    let candidate = project_dir.join(source_path);
    if !candidate.exists() {
        return Ok(None);
    }
    let canonical = candidate.canonicalize()?;
    if !canonical.starts_with(&project_root) {
        return Err(EditorProjectError::InvalidAssetPath(
            source_path.to_string(),
        ));
    }

    Ok(Some(candidate))
}

fn retarget_same_source_asset_path(path: &str, source_path: &str, target_path: &str) -> String {
    if path == source_path {
        return target_path.to_string();
    }

    let suffix = path
        .strip_prefix(source_path)
        .and_then(|value| value.strip_prefix('#'))
        .expect("same-source asset path should start with the source path");
    format!("{target_path}#{suffix}")
}

pub(super) fn retarget_same_source_asset_entries(
    entries: &mut [RegistryEntry],
    source_path: &str,
    target_path: &str,
) -> Result<(), EditorProjectError> {
    let affected_indices = entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            (source_path_from_registry_path(&entry.path) == source_path).then_some(index)
        })
        .collect::<Vec<_>>();
    let updates = affected_indices
        .iter()
        .map(|index| {
            (
                *index,
                retarget_same_source_asset_path(&entries[*index].path, source_path, target_path),
            )
        })
        .collect::<Vec<_>>();

    for (position, (_, new_path)) in updates.iter().enumerate() {
        if updates[..position]
            .iter()
            .any(|(_, existing_path)| existing_path == new_path)
            || entries
                .iter()
                .enumerate()
                .any(|(index, entry)| !affected_indices.contains(&index) && entry.path == *new_path)
        {
            return Err(EditorProjectError::AssetPathExists(new_path.clone()));
        }
    }

    for (index, new_path) in updates {
        entries[index].path = new_path.clone();
        entries[index].key = AssetKey::project(&new_path).ok();
    }

    Ok(())
}

pub(super) fn remove_asset_entries_for_delete(
    entries: &mut Vec<RegistryEntry>,
    id: AssetId,
    asset_id: &str,
) -> Result<RegistryEntry, EditorProjectError> {
    let removed_entry = entries
        .iter()
        .find(|entry| entry.id == id)
        .cloned()
        .ok_or_else(|| EditorProjectError::AssetNotFound(asset_id.to_string()))?;
    let source_path = source_path_from_registry_path(&removed_entry.path);

    if removed_entry.path == source_path {
        entries.retain(|entry| source_path_from_registry_path(&entry.path) != source_path);
    } else {
        entries.retain(|entry| entry.id != id);
    }

    Ok(removed_entry)
}

#[derive(serde::Serialize)]
struct RegistryFileWrite {
    assets: Vec<RegistryEntry>,
}

pub(super) fn registry_from_entries(
    entries: Vec<RegistryEntry>,
) -> Result<AssetRegistry, EditorProjectError> {
    let toml = toml::to_string(&RegistryFileWrite { assets: entries })
        .map_err(acacia_asset::error::AssetRegistryError::from)?;
    Ok(AssetRegistry::from_toml(&toml)?)
}

pub(super) fn apply_asset_file_moves(
    moves: impl IntoIterator<Item = AssetFileMove>,
) -> Result<(), EditorProjectError> {
    let mut completed = Vec::new();
    for file_move in moves {
        if !file_move.from.exists() {
            rollback_asset_file_moves(&completed);
            return Err(EditorProjectError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("asset file {} was not found", file_move.from.display()),
            )));
        }
        if file_move.to.exists() {
            rollback_asset_file_moves(&completed);
            return Err(EditorProjectError::AssetPathExists(
                file_move.to.display().to_string(),
            ));
        }
        if let Some(parent) = file_move.to.parent() {
            if let Err(err) = std::fs::create_dir_all(parent) {
                rollback_asset_file_moves(&completed);
                return Err(EditorProjectError::Io(err));
            }
        }
        if let Err(err) = std::fs::rename(&file_move.from, &file_move.to) {
            rollback_asset_file_moves(&completed);
            return Err(EditorProjectError::Io(err));
        }
        completed.push(file_move);
    }
    Ok(())
}

fn rollback_asset_file_moves(completed: &[AssetFileMove]) {
    for file_move in completed.iter().rev() {
        let _ = std::fs::rename(&file_move.to, &file_move.from);
    }
}

pub(super) fn write_project_file_atomically(
    path: &Path,
    contents: &[u8],
) -> Result<(), EditorProjectError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let file_name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("file");
    let tmp_path = path.with_file_name(format!(
        ".{file_name}.{}.tmp",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default()
    ));

    match std::fs::write(&tmp_path, contents).and_then(|_| std::fs::rename(&tmp_path, path)) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = std::fs::remove_file(tmp_path);
            Err(EditorProjectError::Io(err))
        }
    }
}

pub(super) fn editor_asset_trash_file(project_dir: &Path, entry: &RegistryEntry) -> PathBuf {
    project_dir.join(".acacia-cache/editor-trash").join(format!(
        "{}-{}",
        entry.id,
        asset_name(&entry.path)
    ))
}

pub(super) fn open_project_dir_from_state(
    state: &EditorState,
) -> Result<PathBuf, EditorProjectError> {
    if state.project_path().is_empty() {
        return Err(EditorProjectError::NoOpenProject);
    }

    Ok(PathBuf::from(state.project_path()))
}

pub(super) fn parse_asset_id(asset_id: &str) -> Result<AssetId, EditorProjectError> {
    asset_id
        .parse::<AssetId>()
        .map_err(|_| EditorProjectError::AssetNotFound(asset_id.to_string()))
}

pub(super) fn normalize_project_relative_path(path: &str) -> Result<String, EditorProjectError> {
    let value = path.trim().replace('\\', "/");
    if value.is_empty() || value.chars().any(char::is_control) {
        return Err(EditorProjectError::InvalidProjectRelativePath(value));
    }

    let normalized = normalize_relative_components(&value)
        .ok_or_else(|| EditorProjectError::InvalidProjectRelativePath(value.clone()))?;
    if normalized
        .split('/')
        .next()
        .is_some_and(|part| part.ends_with(':'))
    {
        return Err(EditorProjectError::InvalidProjectRelativePath(value));
    }
    Ok(normalized)
}

pub(super) fn existing_project_relative_file(
    project_dir: &Path,
    relative_path: &str,
) -> Result<(String, PathBuf), EditorProjectError> {
    let normalized = normalize_project_relative_path(relative_path)?;
    let candidate = project_dir.join(&normalized);
    let project_root = project_dir.canonicalize()?;
    let target = candidate.canonicalize()?;
    if !target.starts_with(&project_root) {
        return Err(EditorProjectError::InvalidProjectRelativePath(normalized));
    }
    Ok((normalized, candidate))
}

pub(super) fn writable_project_relative_file(
    project_dir: &Path,
    relative_path: &str,
) -> Result<(String, PathBuf), EditorProjectError> {
    let normalized = normalize_project_relative_path(relative_path)?;
    let candidate = project_dir.join(&normalized);
    let project_root = project_dir.canonicalize()?;
    let target = match candidate.canonicalize() {
        Ok(target) => target,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            canonical_existing_parent(&candidate, &normalized)?
        }
        Err(err) => return Err(EditorProjectError::Io(err)),
    };
    if !target.starts_with(&project_root) {
        return Err(EditorProjectError::InvalidProjectRelativePath(normalized));
    }
    Ok((normalized, candidate))
}

fn canonical_existing_parent(
    candidate: &Path,
    normalized: &str,
) -> Result<PathBuf, EditorProjectError> {
    let mut parent = candidate
        .parent()
        .ok_or_else(|| EditorProjectError::InvalidProjectRelativePath(normalized.to_string()))?;
    loop {
        match parent.canonicalize() {
            Ok(path) => return Ok(path),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                parent = parent.parent().ok_or_else(|| {
                    EditorProjectError::InvalidProjectRelativePath(normalized.to_string())
                })?;
            }
            Err(err) => return Err(EditorProjectError::Io(err)),
        }
    }
}

pub(super) fn normalize_asset_path(path: &str) -> Result<String, EditorProjectError> {
    let value = path.trim().replace('\\', "/");
    if value.is_empty() {
        return Err(EditorProjectError::EmptyAssetPath);
    }
    if value.chars().any(char::is_control) {
        return Err(EditorProjectError::InvalidAssetPath(value));
    }

    let normalized = normalize_relative_components(&value)
        .ok_or_else(|| EditorProjectError::InvalidAssetPath(value.clone()))?;
    if normalized
        .split('/')
        .next()
        .is_some_and(|part| part.ends_with(':'))
    {
        return Err(EditorProjectError::InvalidAssetPath(value));
    }
    if normalized != "assets" && !normalized.starts_with("assets/") {
        return Err(EditorProjectError::InvalidAssetPath(value));
    }
    AssetKey::project(&normalized).map_err(|_| EditorProjectError::InvalidAssetPath(value))?;
    Ok(normalized)
}

pub(super) fn normalize_asset_labels(labels: Vec<String>) -> Vec<String> {
    let mut labels = labels
        .into_iter()
        .map(|label| label.trim().to_string())
        .filter(|label| !label.is_empty())
        .collect::<Vec<_>>();
    labels.sort();
    labels.dedup();
    labels
}

/// Validate an asset file stem (single path segment, no extension/separators).
pub(super) fn normalize_asset_stem(name: &str) -> Result<String, EditorProjectError> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains('.')
        || trimmed == "."
        || trimmed == ".."
    {
        return Err(EditorProjectError::InvalidAssetName(name.to_string()));
    }
    Ok(trimmed.to_string())
}

pub(super) fn normalize_asset_file_name(name: &str) -> Result<String, EditorProjectError> {
    let value = name.trim();
    if value.is_empty()
        || value == "."
        || value == ".."
        || value.contains('/')
        || value.contains('\\')
        || value.chars().any(char::is_control)
        || value.ends_with(':')
    {
        return Err(EditorProjectError::InvalidAssetPath(value.to_string()));
    }
    Ok(value.to_string())
}

pub(super) fn normalize_script_class_name(value: &str) -> Result<String, EditorProjectError> {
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

pub(super) fn project_script_namespace(project_name: &str) -> String {
    let namespace = pascal_case(project_name);
    if is_valid_csharp_identifier(&namespace) {
        namespace
    } else {
        format!("Acacia{namespace}")
    }
}

fn pascal_case(value: &str) -> String {
    let mut out = String::new();
    for part in value
        .split(|value: char| !value.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
    {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.extend(chars);
        }
    }
    if out.is_empty() {
        "AcaciaProject".to_string()
    } else {
        out
    }
}

pub(super) fn script_template(namespace: &str, class_name: &str) -> String {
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

fn normalize_relative_components(value: &str) -> Option<String> {
    let mut parts = Vec::new();
    for component in Path::new(value).components() {
        match component {
            Component::Normal(part) => parts.push(part.to_str()?.to_string()),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }

    (!parts.is_empty()).then(|| parts.join("/"))
}

pub(super) fn asset_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or(path)
        .to_string()
}

pub(super) fn infer_asset_kind(path: &str) -> &'static str {
    match Path::new(path)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
    {
        // Match the canonical registry/importer type name for `.acacia` node
        // files ("Node", set by `acacia-import`'s NodeImporter). A never-built
        // node file (no registry `type_name`) falls through to this inference, so
        // both the registered and path-inferred paths now produce the SAME kind
        // string. The instantiate gate and Instantiate menu match exactly one
        // value; the prior "Node File" outlier silently broke those for
        // registered node assets.
        "acacia" => "Node",
        "acacia-material" => "Material",
        "acaciadata" => "Data",
        "html" => "UIDocument",
        "css" => "CSS",
        "cs" => "Script",
        "csproj" => "Script Project",
        "sln" => "Solution",
        _ => "Asset",
    }
}

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn is_ui_document_path(path: &str) -> bool {
    matches!(
        Path::new(path).extension().and_then(|value| value.to_str()),
        Some("html")
    )
}

#[cfg(feature = "editor-package-acacia-ui")]
pub(super) fn is_css_stylesheet_path(path: &str) -> bool {
    matches!(
        Path::new(path).extension().and_then(|value| value.to_str()),
        Some("css")
    )
}

pub(super) fn is_node_asset_path(path: &str) -> bool {
    matches!(
        Path::new(path).extension().and_then(|value| value.to_str()),
        Some("acacia")
    )
}

pub(super) fn parse_bool_field(value: &str) -> Option<bool> {
    match value.trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}
