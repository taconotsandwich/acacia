//! Runs that land whole or not at all.

use super::*;

/// Why an atomic batch refuses to call `operation`, directly or from a tool, if
/// it does.
pub(crate) fn atomic_refusal(operation: &str) -> Option<String> {
    let admitted = routes::route_spec(operation).is_some_and(|spec| spec.rolls_back());
    (!admitted).then(|| {
        format!(
            "{operation} is refused: an atomic batch may call only session-scoped routes that are queries or that \
             one undo takes back"
        )
    })
}

/// What stops a run that named the revision its edit is based on, once.
pub(super) fn revision_conflict(services: &EditorServices, run: &mut Run) -> Option<AgenticError> {
    let expected = run.expect_revision.take()?;
    let snapshot = services.session().borrow().snapshot();
    let mut events = services.agentic_board.events();
    events.sample(&snapshot);
    let current = events.world_revision();
    (current != expected).then(|| {
        AgenticError::new(
            "conflict",
            format!("The world is at revision {current}, not {expected}; read it again first"),
        )
    })
}

/// Run every step now, inside one undo step, so nothing else runs between them
/// and one undo takes them all back when a step fails.
pub(super) fn run_atomic(services: &EditorServices, metrics: EditorSurfaceMetrics, run: &mut Run) -> AgenticOutcome {
    let calls = std::mem::take(&mut run.calls);
    let (head, depth, scope) = {
        let mut session = services.session().borrow_mut();
        let depth = session.operation_scope_depth();
        if session.play_session_state().is_active() || depth > 0 {
            return AgenticOutcome::Failure {
                error: AgenticError::new(
                    "not_atomic",
                    "Nothing can be undone during Play or inside an open undo operation scope",
                ),
            };
        }
        (
            session.undo_history_head().0,
            depth,
            session.begin_operation_scope("Agentic batch"),
        )
    };
    services.agentic_atomic.set(true);
    let mut results = Vec::with_capacity(calls.len());
    let mut failure = None;
    for (index, call) in calls.iter().enumerate() {
        match atomic_step(services, metrics, run, call) {
            AgenticOutcome::Failure { error } => {
                failure = Some(AgenticError::new(
                    error.code,
                    format!("Step {} ({}) failed: {}", index + 1, call.call.operation, error.message),
                ));
                break;
            }
            success => results.push(json!(success)),
        }
    }
    services.agentic_atomic.set(false);
    {
        let mut session = services.session().borrow_mut();
        session.close_operation_scopes(depth + 1, "its atomic batch ended");
        session.end_operation_scope(scope);
    }
    let Some(failure) = failure else {
        return AgenticOutcome::Success {
            value: json!({"results":results}),
        };
    };
    AgenticOutcome::Failure {
        error: match roll_back(services, metrics, head) {
            Ok(()) => AgenticError::new(failure.code, format!("{} The batch was rolled back.", failure.message)),
            Err(reason) => AgenticError::new(
                "rollback_failed",
                format!(
                    "{} Rolling back failed too, so the earlier steps remain: {reason}",
                    failure.message
                ),
            ),
        },
    }
}

fn atomic_step(services: &EditorServices, metrics: EditorSurfaceMetrics, run: &Run, call: &Call) -> AgenticOutcome {
    let Some(owner) = call.provider else {
        return AgenticOutcome::from(services.agentic_board.timed(Some(&run.id), &call.call.operation, || {
            // No route that starts a job is admitted here.
            native_call(services, metrics, &call.call, &mut None)
        }));
    };
    match poll_provider(services, run, call, true) {
        Ok(AgenticInvocation::Complete { outcome }) => outcome,
        Err(error) => AgenticOutcome::Failure { error },
        // Other work could run while this waited, and nothing it did later could
        // be taken back.
        Ok(AgenticInvocation::Pending) => {
            let _ = provider(services, owner).invoke(&RouteRequest::Abandon { id: run.id.clone() });
            AgenticOutcome::Failure {
                error: AgenticError::new("not_atomic", "The tool awaited, and an atomic batch runs in one tick"),
            }
        }
    }
}

/// Undo back to `head`, the step before the batch. What it undoes stays on the
/// redo stack, as with any undo.
fn roll_back(
    services: &EditorServices,
    metrics: EditorSurfaceMetrics,
    head: Option<acacia_editor::EditorTransactionId>,
) -> Result<(), String> {
    if services.session().borrow().undo_history_head().0 == head {
        return Ok(());
    }
    let undo = acacia_editor_protocol::EditorHostRequest::new(routes::api::EDITOR_SESSION_UNDO_UNDO);
    let response = services.dispatch(&acacia_editor::host::EditorHost, metrics, &undo);
    if let Some(error) = response.error {
        return Err(error.message);
    }
    if services.session().borrow().undo_history_head().0 != head {
        return Err("The undo history no longer leads back to before the batch".into());
    }
    Ok(())
}
