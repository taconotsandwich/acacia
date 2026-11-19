use std::path::PathBuf;
use std::time::Duration;

use acacia_asset::Sha256Digest;
use acacia_import_protocol::{FrameError, HelloError, ImportFailure, WorkerCatalogProvenanceError};

#[derive(Debug, thiserror::Error)]
pub enum WorkerStartupError {
    #[error(transparent)]
    Process(#[from] acacia_process_supervisor::ProcessRunError),
    #[error("invalid import worker executable `{path}`: {message}")]
    InvalidExecutable { path: PathBuf, message: String },
    #[error("failed to hash import worker `{path}` before launch: {source}")]
    HashExecutable {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("import worker `{path}` changed from pinned build {expected} to {actual}")]
    ExecutableChanged {
        path: PathBuf,
        expected: Sha256Digest,
        actual: Sha256Digest,
    },
    #[error("failed to start import worker `{path}`: {source}")]
    Spawn {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("failed to contain import worker `{path}` process tree: {source}")]
    Containment {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("import worker `{path}` did not provide a protocol stdin pipe")]
    MissingStdin { path: PathBuf },
    #[error("import worker `{path}` did not provide a protocol stdout pipe")]
    MissingStdout { path: PathBuf },
    #[error("failed to start import worker `{path}` protocol driver: {source}")]
    DriverThread {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("failed to start import worker `{path}` process reaper: {source}")]
    ReaperThread {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("import worker `{path}` protocol driver stopped during startup")]
    DriverStopped { path: PathBuf },
    #[error("import worker `{path}` did not become ready within {timeout:?}")]
    TimedOut { path: PathBuf, timeout: Duration },
    #[error("failed to send import worker `{path}` its session token: {source}")]
    WriteSessionToken { path: PathBuf, source: FrameError },
    #[error("failed to read import worker `{path}` hello: {source}")]
    ReadHello { path: PathBuf, source: FrameError },
    #[error("import worker `{path}` failed hello authentication: {source}")]
    AuthenticateHello { path: PathBuf, source: HelloError },
    #[error("failed to initialize import worker `{path}`: {source}")]
    WriteInitialization { path: PathBuf, source: FrameError },
    #[error("failed to read import worker `{path}` readiness: {source}")]
    ReadReady { path: PathBuf, source: FrameError },
    #[error("import worker `{path}` rejected initialization: {message}")]
    Fatal { path: PathBuf, message: String },
    #[error("import worker `{path}` sent `{frame}` instead of readiness")]
    UnexpectedReadyFrame { path: PathBuf, frame: &'static str },
    #[error("import worker `{path}` build identity `{actual}` does not match `{expected}`")]
    BuildIdentity {
        path: PathBuf,
        expected: String,
        actual: String,
    },
    #[error("import worker `{path}` returned an invalid catalog: {source}")]
    CatalogProvenance {
        path: PathBuf,
        source: WorkerCatalogProvenanceError,
    },
}

impl WorkerStartupError {
    pub(super) fn timed_out(&self) -> bool {
        matches!(self, Self::TimedOut { .. })
            || matches!(self, Self::Process(error) if error.kind == acacia_process_supervisor::ProcessRunErrorKind::Deadline)
    }
}

pub(super) enum InvocationError {
    Process(acacia_process_supervisor::ProcessRunError),
    RequestCanceled(acacia_process_supervisor::ProcessRunError),
    Remote(ImportFailure),
    Transport(WorkerTransportError),
}

#[derive(Debug, thiserror::Error)]
pub(super) enum WorkerTransportError {
    #[error("import worker request exceeded its {timeout:?} deadline")]
    TimedOut { timeout: Duration },
    #[error("import worker protocol driver stopped")]
    DriverStopped,
    #[error("{0}")]
    Protocol(String),
}

impl WorkerTransportError {
    pub(super) fn timed_out(&self) -> bool {
        matches!(self, Self::TimedOut { .. })
    }
}
