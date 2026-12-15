//! New Project dialog logic: template selection and pre-scaffold validation.
//!
//! The validation is a plain function so it can be unit-tested without the Slint
//! UI: the dialog calls [`validate_new_project`] before invoking the launcher's
//! scaffolder, surfacing any error text inline instead of scaffolding into an
//! invalid location.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewProjectDraft {
    pub open: bool,
    pub name: String,
    pub location: String,
    pub template: String,
    pub error: String,
}

impl NewProjectDraft {
    pub fn begin(&mut self, project: Option<&Path>, fallback: PathBuf) {
        let location = project
            .map(|root| {
                root.parent()
                    .filter(|parent| !parent.as_os_str().is_empty())
                    .unwrap_or(root)
                    .to_path_buf()
            })
            .unwrap_or(fallback);
        let template = acacia_project::scaffold::default_template_id();
        *self = Self {
            open: true,
            location: location.display().to_string(),
            template: template.as_ref().cloned().unwrap_or_default(),
            error: template.err().map(|error| error.to_string()).unwrap_or_default(),
            ..Default::default()
        };
    }

    pub fn edit(&mut self, field: &str, value: &str) {
        if !self.open {
            return;
        }
        match field {
            "name" => self.name = value.into(),
            "location" => self.location = value.into(),
            "template" => self.template = value.into(),
            _ => return,
        }
        self.error.clear();
    }

    pub fn cancel(&mut self) {
        *self = Self::default();
    }

    /// The absolute path the project would be created at, or the parent
    /// directory while no name is entered.
    pub fn target_path(&self) -> String {
        let location = self.location.trim();
        if location.is_empty() {
            return String::new();
        }
        let parent = Path::new(location);
        let parent = std::path::absolute(parent).unwrap_or_else(|_| parent.to_path_buf());
        let name = self.name.trim();
        let target = if name.is_empty() { parent } else { parent.join(name) };
        target.display().to_string()
    }
}

/// A project template the New Project dialog offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewProjectTemplate {
    pub id: String,
    pub label: String,
    pub description: String,
    /// The name of the editor icon that stands for the template.
    pub icon: String,
}

impl From<acacia_project::scaffold::TemplatePreset> for NewProjectTemplate {
    fn from(preset: acacia_project::scaffold::TemplatePreset) -> Self {
        Self {
            id: preset.id,
            label: preset.label,
            description: preset.description,
            icon: preset.icon,
        }
    }
}

/// A validated New Project request, ready to hand to the launcher's scaffolder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidatedNewProject {
    /// The directory the project will be scaffolded into (`parent/name`).
    pub project_dir: PathBuf,
    /// The trimmed project name.
    pub name: String,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum NewProjectValidationError {
    #[error("Enter a project name.")]
    EmptyName,

    #[error(transparent)]
    InvalidName(#[from] acacia_project::manifest::InvalidProjectName),

    #[error("Choose a location for the project.")]
    EmptyLocation,

    #[error("Location does not exist:\n{}", path.display())]
    LocationNotFound { path: PathBuf },

    #[error("Location is not a folder:\n{}", path.display())]
    LocationNotDirectory { path: PathBuf },

    #[error("A file or folder named '{name}' already exists here.")]
    AlreadyExists { name: String },
}

/// Validate a New Project request without touching the filesystem beyond the
/// existence checks. Returns the resolved target directory on success, or a
/// structured validation error on failure.
///
/// Rules, in order:
/// 1. The trimmed name follows the shared project-name convention.
/// 2. A parent location is chosen, exists, and is a directory.
/// 3. The target `parent/name` does not already exist.
pub fn validate_new_project(
    name: &str,
    parent_location: &str,
) -> Result<ValidatedNewProject, NewProjectValidationError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(NewProjectValidationError::EmptyName);
    }
    acacia_project::manifest::validate_project_name(trimmed)?;

    let parent_trimmed = parent_location.trim();
    if parent_trimmed.is_empty() {
        return Err(NewProjectValidationError::EmptyLocation);
    }
    let parent = Path::new(parent_trimmed);
    if !parent.exists() {
        return Err(NewProjectValidationError::LocationNotFound {
            path: parent.to_path_buf(),
        });
    }
    if !parent.is_dir() {
        return Err(NewProjectValidationError::LocationNotDirectory {
            path: parent.to_path_buf(),
        });
    }

    let project_dir = parent.join(trimmed);
    if project_dir.exists() {
        return Err(NewProjectValidationError::AlreadyExists {
            name: trimmed.to_string(),
        });
    }

    Ok(ValidatedNewProject {
        project_dir,
        name: trimmed.to_string(),
    })
}

#[cfg(test)]
#[path = "tests/new_project.rs"]
mod tests;
