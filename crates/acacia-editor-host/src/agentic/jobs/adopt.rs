//! Runs for the work that `run` did not start.

use super::*;

/// Give every session job that no run waits for a run of its own. A build, an
/// import or a bake is then one job to observe and cancel, whoever started it:
/// the editor's windows, C#, a saved file or Play. Answers whether it gave any,
/// which the Tasks panel shows once the snapshot is published.
pub(crate) fn adopt_session_jobs(services: &EditorServices) -> bool {
    let mut jobs = services.agentic_jobs.borrow_mut();
    let mut adopted = false;
    let queued = services.session().borrow().jobs_after(jobs.seen);
    for job in queued {
        jobs.seen = Some(job.id);
        if jobs.run_of(job.id).is_none() {
            adopt(services, &mut jobs, &job);
            adopted = true;
        }
    }
    adopted
}

/// The id of the run that stands for `job`, for the code that started it. The
/// job gets one of its own now if no run waits for it, and the others that
/// started since wait: a run may be about to follow one of them. `None` once
/// the project the job belonged to has closed.
pub(crate) fn run_of_session_job(services: &EditorServices, job: EditorJobId) -> Option<String> {
    let mut jobs = services.agentic_jobs.borrow_mut();
    if let Some(run) = jobs.run_of(job) {
        return Some(run.id.clone());
    }
    let job = services.session().borrow().job(job)?;
    Some(adopt(services, &mut jobs, &job))
}

/// Make the run that stands for `job` and answer its id.
fn adopt(services: &EditorServices, jobs: &mut Jobs, job: &EditorJobSnapshot) -> String {
    jobs.next += 1;
    let sequence = jobs.next;
    let id = JobId::new(services.agentic_board.jobs.events().id(), sequence).to_string();
    let mut run = Run {
        adopted: true,
        queued_at_ms: job.queued_at_ms,
        ..Run::new(id.clone(), job.label.clone(), services.project_root())
    };
    run.follow(job.id);
    run.show_followed(job);
    services.session().borrow_mut().add_run_job(run.shown());
    services.agentic_board.jobs.post(run.posted(), run.project.as_deref());
    services.background().hand_over_run(job.id, &id);
    jobs.runs.insert(sequence, run);
    id
}
