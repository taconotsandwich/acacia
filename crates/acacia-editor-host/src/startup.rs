use std::path::Path;

use acacia_editor::{host::EditorHost, session::EditorSession, state::ConsoleEntry};

use crate::managed_editor::{
    apply_startup_inspector_editors, load_builtin_editor_declarations,
    load_project_editor_declarations, ManagedEditorDeclarations,
};
use crate::project_init::{empty_editor, open_project};
use crate::project_packages::validate_startup_editor_package_support;

pub mod paths;
pub mod renderers;

pub struct PreparedEditor {
    pub host: EditorHost,
    pub session: EditorSession,
    pub declarations: ManagedEditorDeclarations,
    pub failure: Option<String>,
}

/// Prepare the project before starting project-bound workers or creating windows.
/// An unavailable extension set leaves a valid project open for rebuilding.
/// Project-open failures recover with an empty session; strict startup fails on either.
pub fn prepare_editor(
    project: &Path,
    strict: bool,
) -> Result<PreparedEditor, Box<dyn std::error::Error>> {
    match prepare_project(project, strict) {
        Ok(editor) => Ok(editor),
        Err(error) if strict => Err(error),
        Err(error) => {
            let failure = error.to_string();
            let (host, mut session) = empty_editor()?;
            session.push_console_entry(ConsoleEntry::error(
                format!("Startup project failed to load: {failure}"),
                "project",
            ));
            let declarations = recovery_declarations(&mut session);
            Ok(PreparedEditor {
                host,
                session,
                declarations,
                failure: Some(failure),
            })
        }
    }
}

fn prepare_project(
    project: &Path,
    strict: bool,
) -> Result<PreparedEditor, Box<dyn std::error::Error>> {
    validate_startup_editor_package_support(project).map_err(std::io::Error::other)?;
    let (host, mut session) = open_project(project)?;
    let declarations = match load_project_editor_declarations(
        Path::new(session.project_path()),
        None,
    ) {
        Ok(declarations) => declarations,
        Err(error) if strict => return Err(error.into()),
        Err(error) => {
            session.push_console_entry(ConsoleEntry::error(
                format!("Project editor extensions are unavailable: {error}. Rebuild the project's scripts or plugins to load its editor extensions."),
                "scripting",
            ));
            recovery_declarations(&mut session)
        }
    };
    let applied = apply_startup_inspector_editors(&mut session, &declarations);
    if !applied.is_success() {
        return Err(std::io::Error::other(applied.message).into());
    }
    if let Err(error) = session.register_existing_project(Path::new(session.project_path())) {
        session.push_console_entry(ConsoleEntry::warn(
            format!("Could not register startup project in recents: {error}"),
            "project",
        ));
    }
    Ok(PreparedEditor {
        host,
        session,
        declarations,
        failure: None,
    })
}

fn recovery_declarations(session: &mut EditorSession) -> ManagedEditorDeclarations {
    match load_builtin_editor_declarations() {
        Ok(declarations) => declarations,
        Err(error) => {
            session.push_console_entry(ConsoleEntry::error(
                format!("Built-in editor declarations are unavailable: {error}. Repair the editor installation to restore its authoring menus."),
                "editor",
            ));
            ManagedEditorDeclarations::default()
        }
    }
}

pub fn initial_panel_availability(
    project: Option<&Path>,
) -> acacia_editor::panels::PanelAvailability {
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
    acacia_paths::AcaciaPaths::discover()
        .map(DockState::with_paths)
        .unwrap_or_else(|error| {
            tracing::error!("failed to resolve global editor state paths: {error}");
            DockState::new()
        })
}

pub fn initialize_dock(
    session: &mut EditorSession,
    dock: &mut acacia_editor::dock::controller::DockState,
) {
    let project = (!session.project_path().is_empty())
        .then(|| std::path::PathBuf::from(session.project_path()));
    dock.set_panel_availability(initial_panel_availability(project.as_deref()));
    if let Some(project) = project {
        if let Err(error) = dock.bind_project(project) {
            session.push_console_entry(ConsoleEntry::error(
                format!("Rejected dock layout: {error}"),
                "editor",
            ));
        }
    }
}

#[cfg(test)]
#[path = "tests/startup.rs"]
mod tests;
