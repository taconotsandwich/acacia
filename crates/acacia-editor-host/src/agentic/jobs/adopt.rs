//! Runs for the work that `run` did not start.

use super::*;

/// Give every session job that no run waits for a run of its own. A build, an
/// import or a bake is then one job to observe and cancel, whoever started it:
/// the editor's windows, C#, a saved file or Play.
pub(crate) fn adopt_session_jobs(services: &EditorServices) {
    let mut jobs = services.agentic_jobs.borrow_mut();
    let queued = services.session().borrow().jobs_after(jobs.seen);
    for job in queued {
        jobs.seen = Some(job.id);
        let shows_a_run = jobs.runs.values().any(|run| run.panel_id == Some(job.id));
        if shows_a_run || jobs.runs.values().any(|run| run.following == Some(job.id)) {
            continue;
        }
        jobs.next += 1;
        let sequence = jobs.next;
        let id = JobId::new(services.agentic_board.events().id(), sequence).to_string();
        let mut run = Run {
            adopted: true,
            queued_at_ms: job.queued_at_ms,
            ..Run::new(id, job.label.clone(), services.project_root())
        };
        run.follow(job.id);
        run.show_followed(&job);
        services.agentic_board.post(run.posted(), run.project.as_deref());
        jobs.runs.insert(sequence, run);
    }
}
