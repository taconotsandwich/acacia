use crate::{
    editor::{component_manifest_for_project, session_with_manifest},
    error::EditorCliError,
};
use acacia_editor::project::ProjectLock;
use acacia_editor_host::{editor_services::EditorServices, launcher::StoreLauncher, session_thread::SessionThread};
use acacia_editor_protocol::{
    EditorHostRequest,
    editor_lock::{EditorPresence, HostMode},
    routes::api,
};
use std::{
    path::Path,
    time::{Duration, Instant},
};

/// Host a session on `project`, whose editor lock it holds for as long as it
/// has the project open. Fails, naming it, when another editor does.
pub(crate) fn start(project: Option<&Path>) -> Result<SessionThread, EditorCliError> {
    let _span = tracing::info_span!(target: "acacia::editor_host", "editor_host_startup").entered();
    let started = Instant::now();
    let manifest = {
        let _manifest_span = tracing::info_span!(target: "acacia::editor_host", "load_component_manifest").entered();
        component_manifest_for_project(project)?
    };
    tracing::info!(
        target: "acacia::editor_host",
        milestone = "manifest_loaded",
        elapsed_ms = started.elapsed().as_secs_f64() * 1000.0,
        "editor host manifest loaded"
    );
    let project = project.map(Path::canonicalize).transpose()?;
    let thread = {
        let _spawn_span = tracing::info_span!(target: "acacia::editor_host", "spawn_session_thread").entered();
        SessionThread::spawn_services(move || {
            let mut session = session_with_manifest(manifest);
            session.set_project_lock(ProjectLock::of(EditorPresence::new(HostMode::Headless)));
            if let Some(project) = project {
                let response = acacia_editor::host::EditorHost.dispatch(
                    &mut session,
                    EditorHostRequest::new(api::LAUNCHER_EDITOR_START)
                        .with_argument("path", project.display().to_string().into()),
                );
                if let Some(error) = response.error {
                    return Err(error.message.into());
                }
            }
            // Attached once the project is open: a project this host serves
            // is not one the user opened.
            EditorServices::headless(session.with_launcher(StoreLauncher::discover()?)).map_err(Into::into)
        })
        .map_err(EditorCliError::StartSession)?
    };
    tracing::info!(
        target: "acacia::editor_host",
        milestone = "session_started",
        elapsed_ms = started.elapsed().as_secs_f64() * 1000.0,
        "editor host session started"
    );
    let handle = thread.handle();
    {
        let _ext_span = tracing::info_span!(target: "acacia::editor_host", "initialize_extensions").entered();
        handle
            .with_services(|services| services.initialize_extensions(true, &|_| {}))
            .ok_or(EditorCliError::StoppedDuringStartup)??;
    }
    tracing::info!(
        target: "acacia::editor_host",
        milestone = "extensions_initialized",
        elapsed_ms = started.elapsed().as_secs_f64() * 1000.0,
        "editor host extensions initialized"
    );
    handle.run_frames(Duration::from_millis(50), std::task::Waker::noop().clone());
    tracing::info!(
        target: "acacia::editor_host",
        milestone = "startup_complete",
        elapsed_ms = started.elapsed().as_secs_f64() * 1000.0,
        "editor host startup settled"
    );
    Ok(thread)
}

/// Serve a persistent session until asked to stop, or until it has gone
/// `idle_timeout` with no client and no work.
pub fn serve_headless(project: &Path, socket: &Path, idle_timeout: Option<Duration>) -> Result<(), EditorCliError> {
    let _span = tracing::info_span!(target: "acacia::editor_host", "editor_host_serve").entered();
    let thread = start(Some(project))?;
    let handle = thread.handle();
    let control = handle.start_control(socket.to_owned())?;
    let idle_out = |limit: Duration| handle.idle_for().is_some_and(|idle| idle >= limit);
    while !handle
        .with_services(|services| services.stop_requested())
        .unwrap_or(true)
        && !idle_timeout.is_some_and(idle_out)
    {
        std::thread::park_timeout(Duration::from_millis(100));
    }
    drop(control);
    thread.stop().map_err(EditorCliError::StopSession)
}
