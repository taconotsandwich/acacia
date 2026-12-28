//! What the inspector reports about a project: the problems that stop the
//! editor opening it, and the ones it opens despite.

use acacia_engine_packages::{EditorPackageBuildManifest, EnginePackageError};
use acacia_project::manifest::ManifestError;

/// One problem the launcher found with a project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectCheck {
    /// The project names an engine version other than this engine's.
    EngineVersion { project: String, engine: String },
    /// The project's folder is gone from disk.
    FolderMissing,
    /// `<name>.acaprj` is missing or does not load.
    ManifestError(String),
    /// Engine packages the project enables that this engine, or the editor
    /// build that would open it, does not have.
    UnsupportedPackages(Vec<String>),
    /// No platform package is enabled, so the project has nothing to build
    /// for.
    NoPlatformTarget,
}

impl ProjectCheck {
    /// Whether the editor cannot open a project that fails this check.
    pub fn blocks_open(&self) -> bool {
        !matches!(self, Self::EngineVersion { .. } | Self::NoPlatformTarget)
    }

    pub fn title(&self) -> &'static str {
        match self {
            Self::EngineVersion { .. } => "Engine version differs",
            Self::FolderMissing => "Folder missing",
            Self::ManifestError(_) => "Manifest error",
            Self::UnsupportedPackages(_) => "Package not supported",
            Self::NoPlatformTarget => "No platform target",
        }
    }

    pub fn detail(&self) -> String {
        match self {
            Self::EngineVersion { project, engine } => {
                format!("The project names engine {project}; this engine is {engine}.")
            }
            Self::FolderMissing => "The project folder is no longer on disk.".into(),
            Self::ManifestError(error) => error.clone(),
            Self::UnsupportedPackages(packages) => {
                format!("Not in this build: {}", packages.join(", "))
            }
            Self::NoPlatformTarget => "Enable a platform package to build the project.".into(),
        }
    }
}

/// The checks on a manifest that loaded: its engine `version` against this
/// `engine`'s, and whether it enables any of `platform_targets`.
pub fn manifest_checks(version: &str, engine: &str, platform_targets: &[String]) -> Vec<ProjectCheck> {
    let mut checks = Vec::new();
    if version != engine {
        checks.push(ProjectCheck::EngineVersion {
            project: version.into(),
            engine: engine.into(),
        });
    }
    if platform_targets.is_empty() {
        checks.push(ProjectCheck::NoPlatformTarget);
    }
    checks
}

/// The check on a manifest that failed to load: a package this engine does
/// not know is unsupported, and anything else is a manifest error.
pub fn manifest_error(error: &ManifestError) -> ProjectCheck {
    match error {
        ManifestError::EnginePackages(EnginePackageError::Unknown(package)) => {
            ProjectCheck::UnsupportedPackages(vec![package.clone()])
        }
        error => ProjectCheck::ManifestError(error.to_string()),
    }
}

/// The check on the `enabled` packages the editor build `manifest` lacks, if
/// it lacks any.
pub fn editor_support(manifest: &EditorPackageBuildManifest, enabled: &[String]) -> Option<ProjectCheck> {
    let missing: Vec<_> = enabled
        .iter()
        .filter(|package| !manifest.enabled.contains(package))
        .cloned()
        .collect();
    (!missing.is_empty()).then_some(ProjectCheck::UnsupportedPackages(missing))
}

#[cfg(test)]
#[path = "../tests/project/checks.rs"]
mod tests;
