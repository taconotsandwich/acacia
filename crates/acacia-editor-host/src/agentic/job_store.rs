use acacia_editor_protocol::agentic::{AgenticJob, AgenticJobStatus};
use acacia_file_lock::FileLock;
use std::{
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// A session holds this file locked for as long as it lives. The system lets go
/// of the lock however the process ends, so a free lock proves the session is
/// gone, which a recorded process id, free to be reused, cannot.
const ALIVE: &str = "alive.lock";

/// How many ended sessions a project keeps the records of.
const KEPT_ENDED_SESSIONS: usize = 16;

fn jobs_root(project: &Path) -> PathBuf {
    project.join(".acacia/editor/jobs")
}

/// Where a job id's record lives. A job id comes from a client and names a path
/// here, so it must be exactly what a session makes: `<session uuid>:<sequence>`.
fn record_path(project: &Path, id: &str) -> Option<PathBuf> {
    let (session, sequence) = id.rsplit_once(':')?;
    let session = uuid::Uuid::parse_str(session).ok()?;
    let sequence: u64 = sequence.parse().ok()?;
    Some(
        jobs_root(project)
            .join(session.to_string())
            .join(format!("{sequence}.json")),
    )
}

fn session_ended(session: &Path) -> bool {
    File::open(session.join(ALIVE)).is_ok_and(|alive| FileLock::try_lock_shared(alive).is_ok())
}

/// The job a session left in `project`, for answering after that session is
/// gone. A job its session did not finish is interrupted: nothing resumes it.
pub(super) fn read(project: &Path, id: &str) -> Option<AgenticJob> {
    let path = record_path(project, id)?;
    let mut job: AgenticJob = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
    if !job.status.is_terminal() && path.parent().is_some_and(session_ended) {
        job.status = AgenticJobStatus::Interrupted;
    }
    Some(job)
}

/// Where one session keeps its job records.
#[derive(Debug)]
pub(super) struct JobStore {
    project: PathBuf,
    _alive: FileLock,
}

impl JobStore {
    pub(super) fn open(project: &Path, session: &str) -> io::Result<Self> {
        let root = jobs_root(project);
        let directory = root.join(session);
        fs::create_dir_all(&directory)?;
        let alive = File::create(directory.join(ALIVE))?;
        let alive = FileLock::try_lock(alive).map_err(io::Error::other)?;
        forget_old_sessions(&root);
        Ok(Self {
            project: project.to_owned(),
            _alive: alive,
        })
    }

    pub(super) fn serves(&self, project: &Path) -> bool {
        self.project == project
    }

    /// Replace the record whole, so a reader never finds half of one.
    pub(super) fn write(&self, job: &AgenticJob) -> io::Result<()> {
        let path = record_path(&self.project, &job.job_id)
            .ok_or_else(|| io::Error::other("Malformed job id"))?;
        let partial = path.with_extension("partial");
        fs::write(&partial, serde_json::to_vec(job)?)?;
        fs::rename(partial, path)
    }

    pub(super) fn remove(&self, id: &str) {
        if let Some(path) = record_path(&self.project, id) {
            let _ = fs::remove_file(path);
        }
    }
}

fn forget_old_sessions(root: &Path) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    let mut ended: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|session| session_ended(session))
        .filter_map(|session| Some((fs::metadata(&session).ok()?.modified().ok()?, session)))
        .collect();
    ended.sort();
    let surplus = ended.len().saturating_sub(KEPT_ENDED_SESSIONS);
    for (_, session) in ended.into_iter().take(surplus) {
        let _ = fs::remove_dir_all(session);
    }
}
