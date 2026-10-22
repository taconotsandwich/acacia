use crate::project_capabilities::enabled_build_targets_for_project;
use crate::state::EditorPanelSnapshot;
use acacia_engine_packages::PlatformBuildTargetSpec;
use std::path::Path;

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
            Err(message) => {
                if error.is_empty() {
                    error = message;
                }
                Vec::new()
            }
        };
        let selected = resolve_target(&targets, view.target.as_deref());
        if let Err(message) = &selected {
            if error.is_empty() {
                error = message.clone();
            }
        }
        let selected = selected.ok();
        Self {
            selected_index: selected
                .and_then(|selected| {
                    targets
                        .iter()
                        .position(|target| target.token == selected.token)
                })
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
    pub fn target_for_project(
        &self,
        project: &Path,
    ) -> Result<&'static PlatformBuildTargetSpec, String> {
        resolve_target(
            &enabled_build_targets_for_project(project)?,
            self.target.as_deref(),
        )
    }
}

fn resolve_target(
    targets: &[&'static PlatformBuildTargetSpec],
    requested: Option<&str>,
) -> Result<&'static PlatformBuildTargetSpec, String> {
    if let Some(requested) = requested {
        return targets
            .iter()
            .copied()
            .find(|target| target.token == requested)
            .ok_or_else(|| format!("Build target '{requested}' is not enabled for this project."));
    }
    targets
        .iter()
        .copied()
        .find(|target| target.token == host_target_token())
        .or_else(|| targets.first().copied())
        .ok_or_else(|| "No platform build targets are enabled.".to_owned())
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
