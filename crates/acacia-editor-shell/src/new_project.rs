//! New Project dialog logic: template selection and pre-scaffold validation.
//!
//! The validation is a plain function so it can be unit-tested without the Slint
//! UI: the dialog calls [`validate_new_project`] before invoking the launcher's
//! scaffolder, surfacing any error text inline instead of scaffolding into an
//! invalid location.

use std::path::{Path, PathBuf};

use acacia_editor::project::ProjectTemplate;

/// The template options offered by the New Project dialog. Maps to the
/// `acacia_editor` (re-exported `acacia_project`) `ProjectTemplate` so the shell
/// never depends on `acacia-project` directly. The integer key is what the Slint
/// bridge stores and round-trips through `new-project-template`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectTemplateChoice {
    /// Default 3D project (full deferred/forward+ renderer set, C# scripts).
    Default3D,
    /// 2D project (`[plugins] groups = ["2D"]`, a `Camera2D`, no C# scaffold).
    Game2D,
}

impl ProjectTemplateChoice {
    /// Decode the bridge's integer template key (0 = Default 3D, 1 = 2D).
    /// Any unknown value falls back to the 3D default.
    pub fn from_key(key: i32) -> Self {
        match key {
            1 => ProjectTemplateChoice::Game2D,
            _ => ProjectTemplateChoice::Default3D,
        }
    }

    /// The `acacia_editor` template this choice scaffolds.
    pub fn to_template(self) -> ProjectTemplate {
        match self {
            ProjectTemplateChoice::Default3D => ProjectTemplate::Default,
            ProjectTemplateChoice::Game2D => ProjectTemplate::Game2D,
        }
    }
}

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
mod tests {
    use super::*;

    fn temp_dir() -> tempfile::TempDir {
        tempfile::tempdir().unwrap()
    }

    #[test]
    fn template_choice_round_trips_keys() {
        assert_eq!(
            ProjectTemplateChoice::from_key(0),
            ProjectTemplateChoice::Default3D
        );
        assert_eq!(
            ProjectTemplateChoice::from_key(1),
            ProjectTemplateChoice::Game2D
        );
        // Unknown keys fall back to the 3D default.
        assert_eq!(
            ProjectTemplateChoice::from_key(7),
            ProjectTemplateChoice::Default3D
        );
        assert_eq!(
            ProjectTemplateChoice::Default3D.to_template(),
            ProjectTemplate::Default
        );
        assert_eq!(
            ProjectTemplateChoice::Game2D.to_template(),
            ProjectTemplate::Game2D
        );
    }

    #[test]
    fn rejects_empty_name() {
        let parent = temp_dir();
        let err = validate_new_project("   ", &parent.path().display().to_string()).unwrap_err();
        assert!(err.contains("project name"), "got: {err}");
    }

    #[test]
    fn rejects_all_symbol_name() {
        let parent = temp_dir();
        let err = validate_new_project("___", &parent.path().display().to_string()).unwrap_err();
        assert!(err.contains("letter or number"), "got: {err}");
    }

    #[test]
    fn rejects_illegal_characters() {
        let parent = temp_dir();
        let parent_str = parent.path().display().to_string();
        for bad in ['/', '\\', ':', '*', '?', '"', '<', '>', '|'] {
            let name = format!("game{bad}name");
            let err = validate_new_project(&name, &parent_str).unwrap_err();
            assert!(err.contains("cannot contain"), "char {bad:?} -> {err}");
        }
    }

    #[test]
    fn rejects_missing_parent() {
        let parent = temp_dir();
        let missing = parent.path().join("does-not-exist");
        let err = validate_new_project("MyGame", &missing.display().to_string()).unwrap_err();
        assert!(err.contains("does not exist"), "got: {err}");
    }

    #[test]
    fn rejects_parent_that_is_a_file() {
        let parent = temp_dir();
        let file = parent.path().join("a-file.txt");
        std::fs::write(&file, "x").unwrap();
        let err = validate_new_project("MyGame", &file.display().to_string()).unwrap_err();
        assert!(err.contains("not a folder"), "got: {err}");
    }

    #[test]
    fn rejects_existing_target_dir() {
        let parent = temp_dir();
        std::fs::create_dir(parent.path().join("MyGame")).unwrap();
        let err = validate_new_project("MyGame", &parent.path().display().to_string()).unwrap_err();
        assert!(err.contains("already exists"), "got: {err}");
    }

    #[test]
    fn accepts_valid_request_and_trims_name() {
        let parent = temp_dir();
        let validated =
            validate_new_project("  My Game  ", &parent.path().display().to_string()).unwrap();
        assert_eq!(validated.name, "My Game");
        assert_eq!(validated.project_dir, parent.path().join("My Game"));
    }
}
