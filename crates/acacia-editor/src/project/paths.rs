use std::path::{Path, PathBuf};

use acacia_asset::{AssetKey, registry::RegistryEntry};
use acacia_core::AssetId;
use acacia_paths::project_relative::normalize_project_relative_path;

use crate::state::EditorState;

use super::{EditorProjectError, journal::AssetFileMove};

#[path = "paths/registry.rs"]
mod registry;

pub use registry::source_path_from_registry_path;

/// The file of `source_path` in `project_dir`, while it exists; a path
/// that leaves the project is refused.
pub fn resolve_asset_source_file(project_dir: &Path, source_path: &str) -> Result<Option<PathBuf>, EditorProjectError> {
    let project_root = project_dir.canonicalize()?;
    let candidate = project_dir.join(source_path);
    if !candidate.exists() {
        return Ok(None);
    }
    let canonical = candidate.canonicalize()?;
    if !canonical.starts_with(&project_root) {
        return Err(EditorProjectError::InvalidAssetPath(source_path.to_string()));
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

pub(super) fn apply_asset_file_moves(moves: impl IntoIterator<Item = AssetFileMove>) -> Result<(), EditorProjectError> {
    let mut completed = Vec::new();
    for file_move in moves {
        if !file_move.from.exists() {
            rollback_asset_file_moves(&completed);
            return Err(EditorProjectError::IO(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("asset file {} was not found", file_move.from.display()),
            )));
        }
        if file_move.to.exists() {
            rollback_asset_file_moves(&completed);
            return Err(EditorProjectError::AssetPathExists(file_move.to.display().to_string()));
        }
        if let Some(parent) = file_move.to.parent()
            && let Err(err) = std::fs::create_dir_all(parent)
        {
            rollback_asset_file_moves(&completed);
            return Err(EditorProjectError::IO(err));
        }
        if let Err(err) = std::fs::rename(&file_move.from, &file_move.to) {
            rollback_asset_file_moves(&completed);
            return Err(EditorProjectError::IO(err));
        }
        completed.push(file_move);
    }
    Ok(())
}

pub(super) fn rollback_asset_file_moves(completed: &[AssetFileMove]) {
    for file_move in completed.iter().rev() {
        let _ = std::fs::rename(&file_move.to, &file_move.from);
    }
}

pub fn write_project_file_atomically(path: &Path, contents: &[u8]) -> Result<(), EditorProjectError> {
    acacia_paths::durable_fs::atomic_write(path, contents).map_err(EditorProjectError::IO)
}

pub(super) fn editor_asset_trash_file(project_dir: &Path, entry: &RegistryEntry) -> PathBuf {
    acacia_paths::project_cache_dir(project_dir)
        .join("editor-trash")
        .join(format!("{}-{}", entry.id(), asset_name(entry.path())))
}

/// Where the editor trash keeps `folder` while undo step `transaction_id`
/// has it out of the project.
pub(super) fn editor_folder_trash_dir(
    project_dir: &Path,
    transaction_id: crate::EditorTransactionId,
    folder: &Path,
) -> PathBuf {
    let name = folder.file_name().unwrap_or_default().to_string_lossy();
    acacia_paths::project_cache_dir(project_dir)
        .join("editor-trash")
        .join(format!("{transaction_id}-{name}"))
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

pub(super) fn normalize_asset_path(path: &str) -> Result<String, EditorProjectError> {
    let value = path.trim().replace('\\', "/");
    if value.is_empty() {
        return Err(EditorProjectError::EmptyAssetPath);
    }
    let normalized =
        normalize_project_relative_path(&value).map_err(|_| EditorProjectError::InvalidAssetPath(value.clone()))?;
    if normalized != "assets" && !normalized.starts_with("assets/") {
        return Err(EditorProjectError::InvalidAssetPath(value));
    }
    AssetKey::project(&normalized).map_err(|_| EditorProjectError::InvalidAssetPath(value))?;
    Ok(normalized)
}

pub(crate) fn normalize_asset_labels(labels: impl IntoIterator<Item = String>) -> Vec<String> {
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

pub(super) fn asset_name(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or(path)
        .to_string()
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
