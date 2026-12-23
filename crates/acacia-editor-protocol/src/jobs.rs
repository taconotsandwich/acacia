pub mod board;
pub mod events;
pub mod output;

use crate::startup::unix_now_ms;
use acacia_file_lock::FileLock;
use acacia_scripting_tools::RouteError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    borrow::Borrow,
    fmt,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

/// A session holds this file locked for as long as it lives. The system lets go
/// of the lock however the process ends, so a free lock proves the session is
/// gone, which a recorded process id, free to be reused, cannot.
const ALIVE: &str = "alive.lock";

/// How many ended sessions a project keeps the records of, however old.
const KEPT_ENDED_SESSIONS: usize = 16;

/// How long a project keeps the records of every ended session. Each `acacia`
/// command is a session, and a commit hook runs one for each staged file, so a
/// count alone would lose an editor's records within a minute.
const KEPT_FOR: Duration = Duration::from_secs(24 * 60 * 60);

/// How much of a result a project will keep. A tool's answer has already fit in
/// memory; this stops one from filling a disk as well.
const MAX_ARTIFACT_BYTES: usize = 64 * 1024 * 1024;

const DEFAULT_PAGE_BYTES: usize = 64 * 1024;

/// A page must fit in one message once JSON escapes it, at six bytes to a byte.
const MAX_PAGE_BYTES: usize = 1024 * 1024;

/// The name of a job: `<session uuid>:<sequence>`, which is also where the
/// job's record lives. Tools that belong to no run name their answer with
/// their own text, so any text can be an id; the store accepts only the form
/// a session makes.
#[derive(Clone, Debug, Default, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct JobId(String);

impl JobId {
    pub fn new(session: &str, sequence: u64) -> Self {
        Self(format!("{session}:{sequence}"))
    }

    pub fn from_text(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for JobId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Borrow<str> for JobId {
    fn borrow(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum JobStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
    /// Cancelled, but it ignored that past its grace period. Its work may still
    /// be running; the session no longer waits for it.
    Abandoned,
    /// Its session ended before it did. Nothing resumes it, so the edits it made
    /// are all it will ever make; check them before running it again.
    Interrupted,
}

impl JobStatus {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Succeeded | Self::Failed | Self::Cancelled | Self::Abandoned | Self::Interrupted
        )
    }

    /// The status of the job an observed page carries, when it carries one.
    pub fn of_page(page: &Value) -> Option<Self> {
        Self::deserialize(&page["job"]["status"]).ok()
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub job_id: JobId,
    /// What the job does, in a few words.
    pub label: String,
    pub status: JobStatus,
    pub progress_percent: u8,
    /// Where the job stands now, or how it ended.
    pub message: String,
    pub cancellation_requested: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default)]
    pub queued_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<f64>,
}

impl Job {
    /// The job of an answer that belongs to no run: it is over, and nothing can
    /// observe it, so the name of its `route` is id enough.
    pub fn already_over(route: &str, value: Value) -> Self {
        let now_ms = unix_now_ms();
        Self {
            job_id: JobId::from_text(route),
            label: route.to_owned(),
            status: JobStatus::Succeeded,
            progress_percent: 100,
            message: format!("Completed {route}."),
            cancellation_requested: false,
            result: Some(json!({"value":value})),
            queued_at_ms: now_ms,
            started_at_ms: Some(now_ms),
            duration_ms: Some(0.0),
        }
    }
}

/// What a run of `operations`, one after another, is called.
pub fn run_label<'a>(mut operations: impl ExactSizeIterator<Item = &'a str>) -> String {
    let more = operations.len().saturating_sub(1);
    let first = operations.next().unwrap_or_default();
    match more {
        0 => first.to_owned(),
        more => format!("{first} and {more} more"),
    }
}

/// A name for a session, unlike that of any other.
pub fn new_session_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// A job's duration in milliseconds at microsecond resolution. A value with
/// at most three decimals reads back from the job store's JSON unchanged; a
/// full-precision float can come back one unit in the last place off.
pub fn duration_ms(elapsed: Duration) -> f64 {
    elapsed.as_micros() as f64 / 1000.0
}

fn jobs_root(project: &Path) -> PathBuf {
    project.join(".acacia/editor/jobs")
}

/// A job id's session directory and sequence. A job id comes from a client and
/// names a path here, so it must be exactly what a session makes:
/// `<session uuid>:<sequence>`.
fn job_location(project: &Path, id: &str) -> Option<(PathBuf, u64)> {
    let (session, sequence) = id.rsplit_once(':')?;
    let session = uuid::Uuid::parse_str(session).ok()?;
    Some((jobs_root(project).join(session.to_string()), sequence.parse().ok()?))
}

fn record_path(project: &Path, id: &str) -> Option<PathBuf> {
    let (session, sequence) = job_location(project, id)?;
    Some(session.join(format!("{sequence}.json")))
}

/// Where an artifact id's text lives: `<session uuid>:<sequence>:<part>`.
fn artifact_path(project: &Path, id: &str) -> Option<PathBuf> {
    let (job, part) = id.rsplit_once(':')?;
    let part: u64 = part.parse().ok()?;
    let (session, sequence) = job_location(project, job)?;
    Some(session.join(format!("{sequence}-{part}.artifact")))
}

fn session_ended(session: &Path) -> bool {
    File::open(session.join(ALIVE)).is_ok_and(|alive| FileLock::try_lock_shared(alive).is_ok())
}

/// Where one session keeps its job records.
#[derive(Debug)]
pub struct JobStore {
    project: PathBuf,
    /// The session's lock, which only the session itself holds.
    _alive: Option<FileLock>,
}

impl JobStore {
    pub fn open(project: &Path, session: &str) -> io::Result<Self> {
        let root = jobs_root(project);
        let directory = root.join(session);
        fs::create_dir_all(&directory)?;
        let alive = File::create(directory.join(ALIVE))?;
        let alive = FileLock::try_lock(alive).map_err(io::Error::other)?;
        forget_old_sessions(&root);
        Ok(Self {
            project: project.to_owned(),
            _alive: Some(alive),
        })
    }

    /// The store of a session another process holds, for a worker that does one
    /// of its jobs. The session made its folder and stays the one it lives by.
    pub fn of_worker(project: &Path) -> Self {
        Self {
            project: project.to_owned(),
            _alive: None,
        }
    }

    pub fn serves(&self, project: &Path) -> bool {
        self.project == project
    }

    /// The job a session left in `project`, for answering after that session is
    /// gone. A job its session did not finish is interrupted: nothing resumes it.
    pub fn read(project: &Path, id: &str) -> Option<Job> {
        let path = record_path(project, id)?;
        let mut job: Job = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
        if !job.status.is_terminal() && path.parent().is_some_and(session_ended) {
            job.status = JobStatus::Interrupted;
        }
        Some(job)
    }

    /// The whole result in a job's record, from its artifact when the record
    /// holds only the start of it.
    pub fn result(project: &Path, id: &str) -> Option<Value> {
        let result = Self::read(project, id)?.result?;
        match result["artifact"].as_str().filter(|_| result["truncated"] == true) {
            Some(artifact) => serde_json::from_slice(&fs::read(artifact_path(project, artifact)?).ok()?).ok(),
            None => Some(result),
        }
    }

    /// One page of a result too large to hand back whole.
    pub fn read_artifact(project: Option<&Path>, args: Value) -> Result<Value, RouteError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        struct Page {
            artifact: String,
            #[serde(default)]
            offset: usize,
            max_bytes: Option<usize>,
        }
        let page: Page =
            serde_json::from_value(args).map_err(|error| RouteError::new("invalid_arguments", error.to_string()))?;
        let max_bytes = page.max_bytes.unwrap_or(DEFAULT_PAGE_BYTES);
        if !(1..=MAX_PAGE_BYTES).contains(&max_bytes) {
            return Err(RouteError::new(
                "invalid_arguments",
                format!("maxBytes must be 1-{MAX_PAGE_BYTES}"),
            ));
        }
        let text = project
            .and_then(|project| artifact_path(project, &page.artifact))
            .and_then(|path| fs::read_to_string(path).ok())
            .ok_or_else(|| RouteError::new("missing_artifact", "This project no longer holds that artifact"))?;
        if !text.is_char_boundary(page.offset) {
            return Err(RouteError::new(
                "invalid_arguments",
                "offset must be 0 or a nextOffset this artifact returned",
            ));
        }
        let end = page.offset.saturating_add(max_bytes).min(text.len());
        // A page always moves forward, even when one character outweighs maxBytes.
        let end = match text.floor_char_boundary(end) {
            end if end > page.offset => end,
            _ => text.ceil_char_boundary(end.max(page.offset + 1).min(text.len())),
        };
        Ok(json!({
            "text":&text[page.offset..end],
            "offset":page.offset,
            "nextOffset":(end < text.len()).then_some(end),
            "totalBytes":text.len()
        }))
    }

    /// Replace the record whole, so a reader never finds half of one.
    pub fn write(&self, job: &Job) -> io::Result<()> {
        let path =
            record_path(&self.project, job.job_id.as_str()).ok_or_else(|| io::Error::other("Malformed job id"))?;
        let partial = path.with_extension("partial");
        fs::write(&partial, serde_json::to_vec(job)?)?;
        fs::rename(partial, path)
    }

    /// [`Self::write_artifact`] as the first part, from 1, that `job` has none of.
    pub fn add_artifact(&self, job: &str, text: &str) -> io::Result<String> {
        let part = (1..)
            .find(|part| artifact_path(&self.project, &format!("{job}:{part}")).is_none_or(|path| !path.exists()))
            .unwrap_or_default();
        self.write_artifact(job, part, text)
    }

    /// Keep the whole of a result, answering with the artifact id that reads it.
    pub fn write_artifact(&self, job: &str, part: u64, text: &str) -> io::Result<String> {
        if text.len() > MAX_ARTIFACT_BYTES {
            return Err(io::Error::other("The result is too large to keep"));
        }
        let id = format!("{job}:{part}");
        let path = artifact_path(&self.project, &id).ok_or_else(|| io::Error::other("Malformed job id"))?;
        fs::write(path, text)?;
        Ok(id)
    }

    pub fn remove(&self, id: &str) {
        let Some((session, sequence)) = job_location(&self.project, id) else {
            return;
        };
        let _ = fs::remove_file(session.join(format!("{sequence}.json")));
        let parts = format!("{sequence}-");
        for entry in fs::read_dir(session).into_iter().flatten().flatten() {
            if entry.file_name().to_string_lossy().starts_with(&parts) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

/// Forget each ended session that is both past the newest ones kept and past the
/// time every session is kept for.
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
    let now = SystemTime::now();
    for (modified, session) in ended.into_iter().take(surplus) {
        if now.duration_since(modified).is_ok_and(|age| age > KEPT_FOR) {
            let _ = fs::remove_dir_all(session);
        }
    }
}

#[cfg(test)]
#[path = "tests/jobs.rs"]
mod tests;
