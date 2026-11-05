use crate::{
    editor::{component_manifest_for_project, session_with_manifest},
    error::EditorCliError,
};
use acacia_editor_host::{editor_services::EditorServices, session_thread::SessionThread};
use acacia_editor_protocol::{EditorHostRequest, routes::api};
use std::{path::Path, time::Duration};

pub(crate) fn start(project: Option<&Path>) -> Result<SessionThread, EditorCliError> {
    let manifest = component_manifest_for_project(project)?;
    let project = project.map(Path::canonicalize).transpose()?;
    let thread = SessionThread::spawn_services(move || {
        let mut session = session_with_manifest(manifest);
        if let Some(project) = project {
            let response = acacia_editor::host::EditorHost.dispatch(
                &mut session,
                EditorHostRequest::new(api::LAUNCHER_LAUNCHER_OPEN_PROJECT)
                    .with_argument("path", project.display().to_string().into()),
            );
            if let Some(error) = response.error {
                return Err(error.message);
            }
        }
        EditorServices::headless(session)
    })
    .map_err(|error| EditorCliError::Other(error.to_string()))?;
    let handle = thread.handle();
    handle
        .with_services(|services| services.initialize_extensions(true))
        .ok_or_else(|| EditorCliError::Other("Headless host stopped during startup".into()))?
        .map_err(EditorCliError::Other)?;
    handle.run_frames(Duration::from_millis(50), std::task::Waker::noop().clone());
    Ok(thread)
}

/// Serve a persistent session until asked to stop, or until it has gone
/// `idle_timeout` with no client and no work.
pub fn serve_headless(
    project: &Path,
    socket: &Path,
    idle_timeout: Option<Duration>,
) -> Result<(), EditorCliError> {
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
    thread
        .stop()
        .map_err(|error| EditorCliError::Other(error.to_string()))
}
