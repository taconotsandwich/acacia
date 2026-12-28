use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};

use super::{
    InvalidProjectName, ManifestError, ProjectManifest, find_project_manifest, project_manifest_filename,
    validate_project_name,
};

const PACKAGE_REFRESH_JOURNALS: [&str; 2] = ["package-refresh", "package-refresh.staging"];

/// Outcome of renaming a project's `<name>.acaprj` manifest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectRenameResult {
    pub old_name: String,
    pub new_name: String,
    pub old_manifest: PathBuf,
    pub new_manifest: PathBuf,
    /// Save-data key in effect after the rename (`[project].save_name`).
    pub save_name: String,
    /// `true` when the rename wrote `[project].save_name` to preserve the
    /// project's pre-rename save key; `false` when it was already present or
    /// the rename was a no-op.
    pub save_name_written: bool,
}

/// Set `[project].save_name = save_name` in `manifest_text`, preserving
/// comments and formatting.
pub(crate) fn set_save_name_in_toml(manifest_text: &str, save_name: &str) -> Result<String, ManifestError> {
    validate_project_name(save_name).map_err(|source| ManifestError::InvalidSaveName {
        name: save_name.to_owned(),
        source,
    })?;
    let mut doc = manifest_text
        .parse::<toml_edit::DocumentMut>()
        .map_err(|source| ManifestError::EditToml(Box::new(source)))?;
    if !doc.contains_key("project") {
        let mut table = toml_edit::Table::new();
        table.insert("save_name", toml_edit::value(save_name));
        doc.insert("project", toml_edit::Item::Table(table));
    } else if let Some(project) = doc.get_mut("project").and_then(toml_edit::Item::as_table_mut) {
        project.insert("save_name", toml_edit::value(save_name));
    } else {
        return Err(ManifestError::ProjectSectionNotTable);
    }
    Ok(doc.to_string())
}

/// Write `[project].save_name = save_name` into an existing manifest file on
/// disk atomically, preserving formatting.
pub fn write_manifest_save_name(manifest_path: &Path, save_name: &str) -> Result<(), ManifestError> {
    let text = std::fs::read_to_string(manifest_path)?;
    let updated = set_save_name_in_toml(&text, save_name)?;
    acacia_paths::durable_fs::atomic_write(manifest_path, updated.as_bytes())?;
    Ok(())
}

/// Refuse to rename while an interrupted editor package refresh journal is
/// still present so the manifest text stays owned by recovery until the editor
/// finishes it.
fn ensure_no_pending_package_refresh(project_dir: &Path) -> Result<(), ManifestError> {
    let cache_dir = acacia_paths::project_cache_dir(project_dir);
    for journal in PACKAGE_REFRESH_JOURNALS {
        let path = cache_dir.join(journal);
        match std::fs::symlink_metadata(&path) {
            Ok(_) => {
                return Err(ManifestError::PendingPackageRefresh {
                    dir: project_dir.display().to_string(),
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(ManifestError::IO(error)),
        }
    }
    Ok(())
}

/// Rename the project at `project_dir` to `new_name` by renaming its unique
/// `<old>.acaprj` file to `<new_name>.acaprj` without renaming `project_dir`.
///
/// Refuses if an interrupted package-refresh journal is pending so the editor
/// can recover it first. When `[project].save_name` is absent, replaces the
/// existing manifest atomically with the text containing `save_name = "<old>"`
/// first and then renames the manifest in one step, so every intermediate
/// state on disk is a valid project keeping its save data. Uses an
/// intermediate temporary filename only for case-only renames (such as a
/// hand-made `Game.acaprj` -> `game.acaprj`) on case-insensitive filesystems.
pub fn rename_project(project_dir: &Path, new_name: &str) -> Result<ProjectRenameResult, ManifestError> {
    validate_project_name(new_name)?;
    ensure_no_pending_package_refresh(project_dir)?;
    let old_manifest = find_project_manifest(project_dir)?;
    let old_stem = old_manifest
        .file_stem()
        .and_then(OsStr::to_str)
        .filter(|stem| !stem.is_empty())
        .ok_or(ManifestError::InvalidProjectName(InvalidProjectName))?
        .to_owned();
    let raw = std::fs::read_to_string(&old_manifest)?;
    let parsed = ProjectManifest::from_toml_named(&raw, new_name)?;
    let new_manifest = project_dir.join(project_manifest_filename(new_name));

    if old_stem == new_name {
        return Ok(ProjectRenameResult {
            old_name: old_stem,
            new_name: new_name.to_owned(),
            old_manifest,
            new_manifest,
            save_name: parsed.project.effective_save_name().to_owned(),
            save_name_written: false,
        });
    }

    let (save_name, save_name_written, updated_text) = match parsed.project.save_name {
        Some(existing) => (existing, false, None),
        None => {
            let preserved = preserved_save_name(&old_stem, new_name);
            let edited = set_save_name_in_toml(&raw, &preserved)?;
            (preserved, true, Some(edited))
        }
    };

    let case_only = old_stem.eq_ignore_ascii_case(new_name);
    rename_manifest_transaction(
        project_dir,
        &old_manifest,
        &new_manifest,
        updated_text.as_deref(),
        case_only,
    )?;

    Ok(ProjectRenameResult {
        old_name: old_stem,
        new_name: new_name.to_owned(),
        old_manifest,
        new_manifest,
        save_name,
        save_name_written,
    })
}

fn preserved_save_name(old_stem: &str, new_name: &str) -> String {
    if validate_project_name(old_stem).is_ok() {
        return old_stem.to_owned();
    }
    let lowered = old_stem.to_ascii_lowercase();
    if validate_project_name(&lowered).is_ok() {
        lowered
    } else {
        new_name.to_owned()
    }
}

fn rename_manifest_transaction(
    project_dir: &Path,
    old_manifest: &Path,
    new_manifest: &Path,
    updated_text: Option<&str>,
    case_only: bool,
) -> Result<(), ManifestError> {
    if let Some(text) = updated_text {
        acacia_paths::durable_fs::atomic_write(old_manifest, text.as_bytes())?;
    }
    if case_only {
        let temp_path = project_dir.join(format!(".acaprj-rename.{}.tmp", uuid::Uuid::new_v4()));
        acacia_paths::durable_fs::rename(old_manifest, &temp_path)?;
        if let Err(error) = acacia_paths::durable_fs::rename(&temp_path, new_manifest) {
            let _ = acacia_paths::durable_fs::rename(&temp_path, old_manifest);
            return Err(error.into());
        }
    } else {
        acacia_paths::durable_fs::rename(old_manifest, new_manifest)?;
    }
    Ok(())
}
