use std::path::Path;

use acacia_editor::{host::EditorHost, session::EditorSession, state::ConsoleEntry};
use acacia_editor_protocol::startup::{StartupEvent, StartupProgress, StartupStep};
use acacia_paths::AcaciaPaths;

use crate::launcher::CliLauncher;
use crate::project_init::{ProjectOpenError, empty_editor, open_project_with_progress};
use crate::project_packages::{ProjectPackagesError, validate_startup_editor_package_support};

#[derive(Debug, thiserror::Error)]
pub enum EditorStartupError {
    #[error(transparent)]
    Packages(#[from] ProjectPackagesError),

    #[error(transparent)]
    Open(#[from] ProjectOpenError),
}

pub mod paths;
pub mod renderers;
#[cfg(feature = "benchmarks")]
pub mod workload;

pub struct PreparedEditor {
    pub host: EditorHost,
    pub session: EditorSession,
    pub failure: Option<EditorStartupError>,
}

/// Prepare the project before starting project-bound workers or creating windows.
/// Project-open failures recover with an empty session unless strict startup is requested.
/// Extensions activate only after the live services have been constructed.
///
/// The session shows the launcher's recent projects and takes projects off the
/// list through `launcher`, which the program that hosts it makes from the
/// folders the user's programs keep across projects. Without one the session has
/// no list. The launcher puts a project on its list as it starts the editor.
///
/// The packages, project, import and world steps of the start are reported to
/// `progress` as they begin.
pub fn prepare_editor(
    project: &Path,
    strict: bool,
    launcher: Option<CliLauncher>,
    progress: StartupProgress<'_>,
) -> Result<PreparedEditor, EditorStartupError> {
    match prepare_project(project, launcher.clone(), progress) {
        Ok(editor) => Ok(editor),
        Err(error) if strict => Err(error),
        Err(error) => {
            let (host, session) = empty_editor()?;
            let mut session = with_launcher(session, launcher);
            session.push_console_entry(ConsoleEntry::error(
                format!("Startup project failed to load: {error}"),
                "project",
            ));
            Ok(PreparedEditor {
                host,
                session,
                failure: Some(error),
            })
        }
    }
}

fn with_launcher(session: EditorSession, launcher: Option<CliLauncher>) -> EditorSession {
    match launcher {
        Some(launcher) => session.with_launcher(launcher),
        None => session,
    }
}

fn prepare_project(
    project: &Path,
    launcher: Option<CliLauncher>,
    progress: StartupProgress<'_>,
) -> Result<PreparedEditor, EditorStartupError> {
    progress(StartupEvent::Step {
        step: StartupStep::Packages,
        detail: String::new(),
    });
    validate_startup_editor_package_support(project)?;
    let (host, session) = open_project_with_progress(project, progress)?;
    let session = with_launcher(session, launcher);
    Ok(PreparedEditor {
        host,
        session,
        failure: None,
    })
}

pub fn initial_panel_availability(project: Option<&Path>) -> acacia_editor::panels::PanelAvailability {
    if let Some(project) = project {
        match acacia_editor::project_capabilities::panel_availability_for_project(project) {
            Ok(available) => return available,
            Err(error) => tracing::error!("failed to resolve editor package panels: {error}"),
        }
    }
    let core = acacia_engine_packages::resolve_engine_packages(std::iter::empty::<&str>())
        .expect("required editor packages resolve");
    acacia_editor::panels::PanelAvailability::for_packages(&core)
}

pub fn create_dock() -> acacia_editor::dock::controller::DockState {
    use acacia_editor::dock::controller::DockState;
    AcaciaPaths::discover()
        .map(DockState::with_paths)
        .unwrap_or_else(|error| {
            tracing::error!("failed to resolve global editor state paths: {error}");
            DockState::new()
        })
}

pub fn initialize_dock(session: &mut EditorSession, dock: &mut acacia_editor::dock::controller::DockState) {
    let project = (!session.project_path().is_empty()).then(|| std::path::PathBuf::from(session.project_path()));
    dock.set_panel_availability(initial_panel_availability(project.as_deref()));
    if let Some(project) = project
        && let Err(error) = dock.bind_project(project)
    {
        session.push_console_entry(ConsoleEntry::error(format!("Rejected dock layout: {error}"), "editor"));
    }
}

#[cfg(test)]
#[path = "tests/startup.rs"]
mod tests;
