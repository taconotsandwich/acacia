use std::path::{Component, Path, PathBuf};
use std::{fs::OpenOptions, io::Write};

use acacia_asset::{AssetKey, registry::RegistryEntry};
use acacia_core::AssetId;

use crate::state::EditorState;

use super::{EditorProjectError, journal::AssetFileMove};

#[path = "paths/registry.rs"]
mod registry;

pub use registry::source_path_from_registry_path;

/// The file of `source_path` in `project_dir`, while it exists; a path
/// that leaves the project is refused.
pub fn resolve_asset_source_file(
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

/// The project file the asset at `registry_path` was authored in, the part
/// before any `#` subasset suffix. `None` when it is missing or resolves
/// outside the project.
pub fn registry_source_file(project_dir: &Path, registry_path: &str) -> Option<PathBuf> {
    resolve_asset_source_file(project_dir, &source_path_from_registry_path(registry_path))
        .ok()
        .flatten()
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
        if let Some(parent) = file_move.to.parent()
            && let Err(err) = std::fs::create_dir_all(parent)
        {
            rollback_asset_file_moves(&completed);
            return Err(EditorProjectError::Io(err));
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

pub fn write_project_file_atomically(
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
    let tmp_path = path.with_file_name(format!(".{file_name}.{}.tmp", AssetId::new()));
    let write = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)?;
        file.write_all(contents)?;
        file.sync_all()?;
        acacia_asset::durable_fs::replace(&tmp_path, path)?;
        if let Some(parent) = path.parent() {
            acacia_asset::durable_fs::sync_directory(parent)?;
        }
        Ok::<(), std::io::Error>(())
    })();

    match write {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = std::fs::remove_file(tmp_path);
            Err(EditorProjectError::Io(err))
        }
    }
}

pub(super) fn editor_asset_trash_file(project_dir: &Path, entry: &RegistryEntry) -> PathBuf {
    acacia_paths::project_cache_dir(project_dir)
        .join("editor-trash")
        .join(format!("{}-{}", entry.id(), asset_name(entry.path())))
}

/// The absolute source file of the registered asset `asset_id`, while that
/// file exists.
pub(crate) fn registered_asset_source_file(state: &EditorState, asset_id: &str) -> Option<PathBuf> {
    let asset = state.assets().iter().find(|asset| asset.id == asset_id)?;
    let project_dir = open_project_dir_from_state(state).ok()?;
    let source_path = source_path_from_registry_path(&asset.path);
    resolve_asset_source_file(&project_dir, &source_path).ok()?
}

pub fn open_project_dir_from_state(state: &EditorState) -> Result<PathBuf, EditorProjectError> {
    if state.project_path().is_empty() {
        return Err(EditorProjectError::NoOpenProject);
    }

    Ok(PathBuf::from(state.project_path()))
}

/// Format `path` for a user-facing message: relative to `project_dir` when
/// it lies inside the project, falling back to the absolute path otherwise
/// (e.g. an externally-added asset outside the project root). Editor
/// diagnostics should never leak the host's ~140-char absolute path when a
/// short, project-relative one exists.
pub(super) fn display_relative(path: &Path, project_dir: &Path) -> String {
    path.strip_prefix(project_dir)
        .map(|relative| relative.display().to_string())
        .unwrap_or_else(|_| path.display().to_string())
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

pub fn writable_project_relative_file(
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
pub fn normalize_asset_stem(name: &str) -> Result<String, EditorProjectError> {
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
