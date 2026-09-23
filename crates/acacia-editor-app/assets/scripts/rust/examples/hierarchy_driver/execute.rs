use acacia_app::ControlledClock;
use acacia_editor::session::EditorSession;
use acacia_editor_host::session_thread::SessionThread;
use acacia_test::{TestCommand, TestPresentation, WindowTestAction};
use acacia_test_host::{runtime_host::ApplicationHost, Host};

use super::{
    fault, paths,
    projection::{project_command, project_state, WorldMetadata},
    protocol::{
        DriverErrorCode, DriverErrorProjection, HierarchyCallbackObservation,
        HierarchyCallbackRequest,
    },
    support, surface,
};

pub(super) fn execute(
    request: &HierarchyCallbackRequest,
) -> Result<HierarchyCallbackObservation, DriverErrorProjection> {
    let (project, world) = paths::validate_paths(request)?;
    let source = acacia_node::read_node_file(&world).map_err(setup)?;
    let node_file = acacia_node::parse_node_file(&source).map_err(setup)?;
    let metadata = WorldMetadata::from_node_file(&node_file);
    let (mut session, _) = EditorSession::open_project(&project)
        .map_err(|error| fault(DriverErrorCode::ProjectOpenFailed, error.to_string()))?;
    paths::apply_initial_selection(&mut session, request.selected_node_id.as_deref())?;
    paths::validate_node_ids(&session, request)?;
    let thread = SessionThread::spawn(move || session).map_err(setup)?;
    let (app, thread, canvas) = support::fixture_from(thread);
    let mut host = ApplicationHost::new(
        app,
        ControlledClock {
            frame_delta_secs: 1.0 / 60.0,
            fixed_delta_secs: None,
        },
        TestPresentation::Headless,
    )
    .map_err(setup)?;
    let result = (|| {
        let handle = thread.handle();
        let before = project_state(&handle.read().snapshot, &metadata)?;
        let rows_before = surface::hierarchy(&host, canvas, &handle)?;
        let diagnostics_before = surface::diagnostics(&host, canvas, &handle)?;
        let start = surface::point(&host, canvas, &request.source_id, 0.5)?;
        let end = surface::point(
            &host,
            canvas,
            &request.target_id,
            match request.drop_zone {
                super::protocol::CallbackDropZone::Before => 0.1,
                super::protocol::CallbackDropZone::Inside => 0.5,
                super::protocol::CallbackDropZone::After => 0.9,
            },
        )?;
        let commands = handle.observe_commands();
        host.queue_input(&TestCommand::Window {
            window: 0.into(),
            action: WindowTestAction::Focus { focused: true },
            source: None,
        })
        .map_err(setup)?;
        host.queue_input(&TestCommand::MovePointer {
            window: 0,
            x: start[0],
            y: start[1],
        })
        .map_err(setup)?;
        host.queue_input(&TestCommand::PressMouse {
            window: 0,
            button: "LeftButton".into(),
        })
        .map_err(setup)?;
        step(&mut host)?;
        host.queue_input(&TestCommand::MovePointer {
            window: 0,
            x: end[0],
            y: end[1],
        })
        .map_err(setup)?;
        step(&mut host)?;
        if !surface::drag_active(&host, canvas)? {
            return Err(fault(
                DriverErrorCode::CallbackNotDispatched,
                "authored hierarchy did not start the pointer drag",
            ));
        }
        host.queue_input(&TestCommand::ReleaseMouse {
            window: 0,
            button: "LeftButton".into(),
        })
        .map_err(setup)?;
        step(&mut host)?;
        let mut commands: Vec<_> = commands.try_iter().collect();
        let count = commands.len() as u32;
        let command = commands.pop().ok_or_else(|| {
            fault(
                DriverErrorCode::CallbackNotDispatched,
                "authored hierarchy did not submit a drop command",
            )
        })?;
        let after_snapshot = handle.read().snapshot;
        let diagnostics_after = surface::diagnostics(&host, canvas, &handle)?;
        if !diagnostics_after.starts_with(&diagnostics_before) {
            return Err(fault(
                DriverErrorCode::ProjectionFailed,
                "existing public log rows changed during the drag",
            ));
        }
        Ok(HierarchyCallbackObservation {
            callback_invocation_count: count,
            source_id: request.source_id.clone(),
            target_id: request.target_id.clone(),
            drop_zone: request.drop_zone,
            before,
            after: project_state(&after_snapshot, &metadata)?,
            rows_before,
            rows_after: surface::hierarchy(&host, canvas, &handle)?,
            appended_diagnostics: diagnostics_after[diagnostics_before.len()..].to_vec(),
            command: project_command(command),
            drag_active_after: surface::drag_active(&host, canvas)?,
        })
    })();
    let shutdown = host.shutdown();
    let joined = thread.stop();
    match (result, shutdown, joined) {
        (Ok(result), Ok(()), Ok(())) => Ok(result),
        (Err(error), _, _) => Err(error),
        (_, Err(error), _) => Err(setup(error)),
        (_, _, Err(error)) => Err(setup(error)),
    }
}

fn step(host: &mut ApplicationHost) -> Result<(), DriverErrorProjection> {
    for _ in 0..4 {
        host.step().map_err(setup)?;
    }
    Ok(())
}

fn setup(error: impl std::fmt::Display) -> DriverErrorProjection {
    fault(DriverErrorCode::HeadlessPlatformFailed, error.to_string())
}
