use std::path::Path;

use acacia_editor::{host::EditorHost, session::EditorSession, state::ConsoleEntry};
use acacia_editor_protocol::startup::{StartupEvent, StartupProgress, StartupStep};
use acacia_paths::AcaciaPaths;

use crate::launcher::StoreLauncher;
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
/// The session keeps its projects on the launcher's list in `user_paths`, the
/// folders the user's programs keep across projects, and the startup project
/// goes on it as the project opened last. Without them the session has no
/// launcher.
///
/// The packages, project, import and world steps of the start are reported to
/// `progress` as they begin.
pub fn prepare_editor(
    project: &Path,
    strict: bool,
    user_paths: Option<&AcaciaPaths>,
    progress: StartupProgress<'_>,
) -> Result<PreparedEditor, EditorStartupError> {
    match prepare_project(project, user_paths, progress) {
        Ok(editor) => Ok(editor),
        Err(error) if strict => Err(error),
        Err(error) => {
            let (host, session) = empty_editor()?;
            let mut session = with_launcher(session, user_paths);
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

fn with_launcher(session: EditorSession, user_paths: Option<&AcaciaPaths>) -> EditorSession {
    match user_paths {
        Some(paths) => session.with_launcher(StoreLauncher::new(paths.clone())),
        None => session,
    }
}

fn prepare_project(
    project: &Path,
    user_paths: Option<&AcaciaPaths>,
    progress: StartupProgress<'_>,
) -> Result<PreparedEditor, EditorStartupError> {
    progress(StartupEvent::Step {
        step: StartupStep::Packages,
        detail: String::new(),
    });
    validate_startup_editor_package_support(project)?;
    let (host, session) = open_project_with_progress(project, progress)?;
    let mut session = with_launcher(session, user_paths);
    let project_path = session.project_path().to_owned();
    if let Err(error) = session.record_opened_project(&project_path) {
        session.push_console_entry(ConsoleEntry::warn(
            format!(
                "Could not put the startup project on the launcher's list: {}",
                error.message
            ),
            "project",
        ));
    }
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
