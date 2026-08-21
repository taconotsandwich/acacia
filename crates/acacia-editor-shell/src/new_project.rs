//! New Project dialog logic: template selection and pre-scaffold validation.
//!
//! The validation is a plain function so it can be unit-tested without the Slint
//! UI: the dialog calls [`validate_new_project`] before invoking the launcher's
//! scaffolder, surfacing any error text inline instead of scaffolding into an
//! invalid location.

use std::path::{Path, PathBuf};

/// Filesystem-illegal characters that must not appear in a project name. The set
/// covers the union of Windows/macOS/Linux reserved characters plus the path
/// separators (a name is a single directory component, never a path).
const ILLEGAL_NAME_CHARS: &[char] = &['/', '\\', ':', '*', '?', '"', '<', '>', '|', '\0'];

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
/// 1. The trimmed name is non-empty and contains at least one alphanumeric
///    character (the scaffold derives a PascalCase C# namespace from it; an
///    all-symbol name would produce an empty namespace).
/// 2. The name contains no filesystem-illegal characters.
/// 3. A parent location is chosen, exists, and is a directory.
/// 4. The target `parent/name` does not already exist.
pub fn validate_new_project(
    name: &str,
    parent_location: &str,
) -> Result<ValidatedNewProject, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Enter a project name.".to_string());
    }
    if !trimmed.chars().any(|c| c.is_alphanumeric()) {
        return Err("Project name must contain at least one letter or number.".to_string());
    }
    if let Some(bad) = trimmed.chars().find(|c| ILLEGAL_NAME_CHARS.contains(c)) {
        let shown = if bad == '\0' {
            "NUL".to_string()
        } else {
            bad.to_string()
        };
        return Err(format!("Project name cannot contain '{shown}'."));
    }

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
