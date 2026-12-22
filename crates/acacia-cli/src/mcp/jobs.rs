//! The jobs this server runs itself.

use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use acacia_editor_protocol::{
    agentic::ObserveArguments,
    jobs::{
        Job, JobId,
        board::{JobBoard, MAX_JOBS, MAX_PENDING, MAX_RETAINED_BYTES, busy},
    },
};
use acacia_scripting_tools::RouteError;
use serde_json::Value;

use crate::routes::hosted_run::HostedRun;

/// How long the server waits at its end for its jobs to heed that, and to stop
/// the processes they started.
const CLOSE_WAIT: Duration = Duration::from_secs(5);

/// The jobs of one server. Each runs on a thread of its own, side by side with
/// the others and with the tool calls that ask about it, until it is over or the
/// server ends.
pub struct HostedJobs {
    board: Arc<JobBoard>,
    project: Option<PathBuf>,
    /// Taken before any lock of the board.
    kept: Mutex<Kept>,
    /// A job is no longer among those running.
    settled: Condvar,
}

#[derive(Default)]
struct Kept {
    /// How many jobs there ever were, which numbers the next one.
    started: u64,
    running: Vec<Running>,
    /// Those that are over, in the order they ended.
    over: VecDeque<Over>,
    is_closed: bool,
}

struct Running {
    id: JobId,
    cancellation: Arc<AtomicBool>,
}

struct Over {
    id: JobId,
    result_bytes: usize,
}

impl HostedJobs {
    /// No jobs yet, and `project` as what they work on.
    pub fn of(project: Option<PathBuf>) -> Self {
        Self {
            board: Arc::default(),
            project,
            kept: Mutex::default(),
            settled: Condvar::new(),
        }
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether `name`, a job's id or a cursor, is one of this server's.
    pub fn gave(&self, name: &str) -> bool {
        self.board.gave(name)
    }

    /// Run `run` as a job whose result has at most `max_bytes` of text, and answer
    /// that job at once.
    pub fn start(self: &Arc<Self>, run: HostedRun, max_bytes: usize) -> Result<Job, RouteError> {
        let cancellation = Arc::new(AtomicBool::new(false));
        let record = {
            let mut kept = self.kept();
            if kept.is_closed || kept.running.len() >= MAX_PENDING {
                return Err(busy());
            }
            while kept.running.len() + kept.over.len() >= MAX_JOBS {
                self.forget_oldest(&mut kept);
            }
            kept.started += 1;
            let record = run.record_on(
                Arc::clone(&self.board),
                kept.started,
                self.project.as_deref(),
                max_bytes,
            );
            kept.running.push(Running {
                id: record.id().clone(),
                cancellation: Arc::clone(&cancellation),
            });
            record
        };
        let id = record.id().clone();
        let job = self.board.job(id.as_str()).expect("the board shows a job it records");
        let settles = Settles {
            jobs: Arc::clone(self),
            id,
        };
        std::thread::Builder::new()
            .name("acacia-job".into())
            .spawn(move || {
                let settles = settles;
                run.run(settles.jobs.project.as_deref(), &cancellation, Some(record));
            })
            .map_err(|error| RouteError::new("busy", format!("No thread is there for the job: {error}")))?;
        Ok(job)
    }

    /// Ask for the job `id` to stop, and answer it as it stands.
    pub fn cancel(&self, id: &str) -> Result<Value, RouteError> {
        let job = self.board.cancel(id, self.project.as_deref())?;
        if let Some(running) = self.kept().running.iter().find(|running| running.id.as_str() == id) {
            running.cancellation.store(true, Ordering::Release);
        }
        Ok(job)
    }

    /// One look at the events of these jobs and at the job `args` name, one whose
    /// record another process left in the project among them.
    pub fn observe(&self, args: &ObserveArguments) -> Result<Value, RouteError> {
        self.board.observe(args.clone(), self.project.as_deref())
    }

    /// Take no more jobs and stop those that run, which the end of this process
    /// leaves interrupted: nobody is there to be told how they came out.
    pub fn close(&self) {
        let mut kept = self.kept();
        kept.is_closed = true;
        self.board.close_records();
        for running in &kept.running {
            running.cancellation.store(true, Ordering::Release);
        }
        let stopped = self
            .settled
            .wait_timeout_while(kept, CLOSE_WAIT, |kept| !kept.running.is_empty());
        let (kept, _) = stopped.unwrap_or_else(PoisonError::into_inner);
        for running in &kept.running {
            tracing::warn!(job = %running.id, "A job did not stop in time");
        }
    }

    /// The job `id` runs no more.
    fn settle(&self, id: &JobId) {
        let result_bytes = self
            .board
            .job(id.as_str())
            .and_then(|job| job.result)
            .map_or(0, |result| result.to_string().len());
        let mut kept = self.kept();
        kept.running.retain(|running| running.id != *id);
        kept.over.push_back(Over {
            id: id.clone(),
            result_bytes,
        });
        // The newest is kept whatever its size: somebody waits for it.
        while kept.over.len() > 1 && kept.over.iter().map(|over| over.result_bytes).sum::<usize>() > MAX_RETAINED_BYTES
        {
            self.forget_oldest(&mut kept);
        }
        drop(kept);
        self.settled.notify_all();
    }

    fn forget_oldest(&self, kept: &mut Kept) {
        if let Some(oldest) = kept.over.pop_front() {
            self.board.forget(oldest.id.as_str());
        }
    }
}

/// Settles its job when the thread of that job ends, however it does.
struct Settles {
    jobs: Arc<HostedJobs>,
    id: JobId,
}

impl Drop for Settles {
    fn drop(&mut self) {
        self.jobs.settle(&self.id);
    }
}

#[cfg(test)]
#[path = "../tests/mcp/jobs.rs"]
mod tests;
