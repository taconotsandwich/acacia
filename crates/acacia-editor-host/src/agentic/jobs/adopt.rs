//! Runs for the work that `run` did not start.

use super::*;

/// Give every session job that no run waits for a run of its own. A build, an
/// import or a bake is then one job to observe and cancel, whoever started it:
/// the editor's windows, C#, a saved file or Play. Answers whether it gave any,
/// which the Tasks panel shows once the snapshot is published.
pub(crate) fn adopt_session_jobs(services: &EditorServices) -> bool {
    let project = services.project_root();
    let mut jobs = services.agentic_jobs.borrow_mut();
    let mut session = services.session().borrow_mut();
    let mut adopted = false;
    for job in session.jobs_after(jobs.seen) {
        jobs.seen = Some(job.id);
        if jobs.runs.values().any(|run| run.following == Some(job.id)) {
            continue;
        }
        adopted = true;
        jobs.next += 1;
        let sequence = jobs.next;
        let id = JobId::new(services.agentic_board.events().id(), sequence).to_string();
        let mut run = Run {
            adopted: true,
            queued_at_ms: job.queued_at_ms,
            ..Run::new(id, job.label.clone(), project.clone())
        };
        run.follow(job.id);
        run.show_followed(&job);
        session.add_run_job(run.shown());
        services.agentic_board.post(run.posted(), run.project.as_deref());
        jobs.runs.insert(sequence, run);
    }
    adopted
}
