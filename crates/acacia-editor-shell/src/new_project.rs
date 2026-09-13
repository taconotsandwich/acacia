//! New Project dialog logic: template selection and pre-scaffold validation.
//!
//! The validation is a plain function so it can be unit-tested without the Slint
//! UI: the dialog calls [`validate_new_project`] before invoking the launcher's
//! scaffolder, surfacing any error text inline instead of scaffolding into an
//! invalid location.

use std::path::{Path, PathBuf};

/// A validated New Project request, ready to hand to the launcher's scaffolder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidatedNewProject {
    /// The directory the project will be scaffolded into (`parent/name`).
    pub project_dir: PathBuf,
    /// The trimmed project name.
    pub name: String,
}

/// Validate a New Project request without touching the filesystem beyond the
/// existence checks. Returns the resolved target directory on success, or a
/// human-readable error string (shown inline in the dialog) on failure.
///
/// Rules, in order:
/// 1. The trimmed name follows the shared project-name convention.
/// 2. A parent location is chosen, exists, and is a directory.
/// 3. The target `parent/name` does not already exist.
pub fn validate_new_project(
    name: &str,
    parent_location: &str,
) -> Result<ValidatedNewProject, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Enter a project name.".to_string());
    }
    acacia_project::manifest::validate_project_name(trimmed).map_err(|err| err.to_string())?;

    let parent_trimmed = parent_location.trim();
    if parent_trimmed.is_empty() {
        return Err("Choose a location for the project.".to_string());
    }
    let parent = Path::new(parent_trimmed);
    if !parent.exists() {
        return Err(format!("Location does not exist:\n{}", parent.display()));
    }
    if !parent.is_dir() {
        return Err(format!("Location is not a folder:\n{}", parent.display()));
    }

    let project_dir = parent.join(trimmed);
    if project_dir.exists() {
        return Err(format!(
            "A file or folder named '{trimmed}' already exists here."
        ));
    }

    Ok(ValidatedNewProject {
        project_dir,
        name: trimmed.to_string(),
    })
}

#[cfg(test)]
#[path = "tests/new_project/mod.rs"]
mod tests;
