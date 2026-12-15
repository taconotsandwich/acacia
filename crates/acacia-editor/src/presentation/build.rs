use crate::project_capabilities::enabled_build_targets_for_project;
use crate::state::EditorPanelSnapshot;
use acacia_engine_packages::PlatformBuildTargetSpec;
use acacia_project::manifest::ManifestError;
use std::path::Path;

/// Failure resolving a project's platform build target.
#[derive(Debug, thiserror::Error)]
pub enum BuildTargetError {
    #[error("{0}")]
    Manifest(#[source] Box<ManifestError>),
    #[error("Build target '{target}' is not enabled for this project.")]
    TargetNotEnabled { target: String },
    #[error("No platform build targets are enabled.")]
    NoTargetsEnabled,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BuildView {
    pub(crate) target: Option<String>,
    pub release: bool,
    pub error: String,
}

pub struct BuildPanel {
    pub targets: Vec<&'static PlatformBuildTargetSpec>,
    pub selected_index: i32,
    pub run_supported: bool,
    pub release: bool,
    pub error: String,
}

pub struct BuildActions {
    pub configure: bool,
    pub build: bool,
    pub run: bool,
}

impl BuildActions {
    pub fn new(has_targets: bool, run_supported: bool, building: bool, playing: bool) -> Self {
        let configure = !building && !playing;
        let build = configure && has_targets;
        Self {
            configure,
            build,
            run: build && run_supported,
        }
    }
}

impl BuildPanel {
    pub fn from_snapshot(snapshot: &EditorPanelSnapshot) -> Self {
        let view = &snapshot.presentation.build;
        let targets = enabled_build_targets_for_project(Path::new(&snapshot.project_path));
        let mut error = view.error.clone();
        let targets = match targets {
            Ok(targets) => targets,
            Err(err) => {
                if error.is_empty() {
                    error = err.to_string();
                }
                Vec::new()
            }
        };
        let selected = resolve_target(&targets, view.target.as_deref());
        if let Err(err) = &selected
            && error.is_empty()
        {
            error = err.to_string();
        }
        let selected = selected.ok();
        Self {
            selected_index: selected
                .and_then(|selected| targets.iter().position(|target| target.token == selected.token))
                .map(|index| index as i32)
                .unwrap_or(-1),
            run_supported: selected.is_some_and(|target| target.run_supported),
            targets,
            release: view.release,
            error,
        }
    }
}

impl BuildView {
    pub fn target_for_project(&self, project: &Path) -> Result<&'static PlatformBuildTargetSpec, BuildTargetError> {
        let targets =
            enabled_build_targets_for_project(project).map_err(|err| BuildTargetError::Manifest(Box::new(err)))?;
        resolve_target(&targets, self.target.as_deref())
    }
}

fn resolve_target(
    targets: &[&'static PlatformBuildTargetSpec],
    requested: Option<&str>,
) -> Result<&'static PlatformBuildTargetSpec, BuildTargetError> {
    if let Some(requested) = requested {
        return targets
            .iter()
            .copied()
            .find(|target| target.token == requested)
            .ok_or_else(|| BuildTargetError::TargetNotEnabled {
                target: requested.to_owned(),
            });
    }
    targets
        .iter()
        .copied()
        .find(|target| target.token == host_target_token())
        .or_else(|| targets.first().copied())
        .ok_or(BuildTargetError::NoTargetsEnabled)
}

fn host_target_token() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

#[cfg(test)]
#[path = "../tests/presentation/build.rs"]
mod tests;
