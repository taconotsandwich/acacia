use std::{
    fmt, io,
    path::{Component, PathBuf},
    sync::Arc,
};

use acacia_test::TestLog;

mod images;
mod logs;
mod remote;
mod snapshots;
mod store;
use acacia_test::{FailureKind, Observation, TestCommand, TestFailure};
use logs::CapturedLogs;
pub use logs::{capture_logs, observes_logs, prepare_frame};
pub use remote::RemoteEvidence;
pub use store::{EvidenceStore, FileEvidenceStore, MemoryEvidenceStore};

#[derive(Debug)]
pub enum EvidenceError {
    CreateDirectory { path: PathBuf, source: io::Error },
    Canonicalize { path: PathBuf, source: io::Error },
    InvalidArtifactName { name: String },
    NoExistingParent { path: PathBuf },
    EscapesRunDirectory { path: PathBuf },
    ArtifactAlreadyExists { name: String },
    WriteArtifact { path: PathBuf, source: io::Error },
    ReadArtifact { path: PathBuf, source: io::Error },
    CopyArtifact { path: PathBuf, source: io::Error },
    UnsupportedCommand,
}

impl fmt::Display for EvidenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CreateDirectory { source, .. } => write!(f, "create test artifact directory: {source}"),
            Self::Canonicalize { source, .. } => fmt::Display::fmt(source, f),
            Self::InvalidArtifactName { .. } => {
                f.write_str("artifact names must be relative paths without parent components")
            }
            Self::NoExistingParent { .. } => f.write_str("artifact has no existing parent"),
            Self::EscapesRunDirectory { .. } => f.write_str("artifact must remain inside its run directory"),
            Self::ArtifactAlreadyExists { name } => write!(f, "test artifact already exists: {name}"),
            Self::WriteArtifact { source, .. } => write!(f, "write test artifact: {source}"),
            Self::ReadArtifact { source, .. } => write!(f, "read test artifact: {source}"),
            Self::CopyArtifact { source, .. } => write!(f, "copy test artifact: {source}"),
            Self::UnsupportedCommand => f.write_str("runtime command cannot execute after the host has stopped"),
        }
    }
}

impl std::error::Error for EvidenceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::CreateDirectory { source, .. }
            | Self::Canonicalize { source, .. }
            | Self::WriteArtifact { source, .. }
            | Self::ReadArtifact { source, .. }
            | Self::CopyArtifact { source, .. } => Some(source),
            Self::InvalidArtifactName { .. }
            | Self::NoExistingParent { .. }
            | Self::EscapesRunDirectory { .. }
            | Self::ArtifactAlreadyExists { .. }
            | Self::UnsupportedCommand => None,
        }
    }
}

pub struct Evidence {
    pub root: PathBuf,
    pub observations: Vec<Observation>,
    pub artifacts: Vec<String>,
    logs: Vec<TestLog>,
    expected_logs: Vec<(String, u32)>,
    captured: CapturedLogs,
    emitted_logs: usize,
    snapshots: snapshots::SnapshotStore,
    failures: Vec<TestFailure>,
    store: Arc<dyn EvidenceStore>,
}

impl Evidence {
    pub fn new(root: PathBuf, project: &std::path::Path, id: &str, update: bool) -> Result<Self, EvidenceError> {
        Self::with_store(root, project, id, update, Arc::new(FileEvidenceStore))
    }

    pub fn with_store(
        root: PathBuf,
        project: &std::path::Path,
        id: &str,
        update: bool,
        store: Arc<dyn EvidenceStore>,
    ) -> Result<Self, EvidenceError> {
        store
            .create_dir_all(&root)
            .map_err(|source| EvidenceError::CreateDirectory {
                path: root.clone(),
                source,
            })?;
        let root = store
            .canonicalize(&root)
            .map_err(|source| EvidenceError::Canonicalize { path: root, source })?;
        let snapshots = snapshots::SnapshotStore::new(project, &root, id, update, Arc::clone(&store))?;
        Ok(Self {
            root,
            observations: Vec::new(),
            artifacts: Vec::new(),
            logs: Vec::new(),
            expected_logs: Vec::new(),
            captured: CapturedLogs::default(),
            emitted_logs: 0,
            snapshots,
            failures: Vec::new(),
            store,
        })
    }

    pub fn logs(&self) -> Vec<acacia_test::TestLog> {
        self.logs.clone()
    }

    pub fn drain_logs(&mut self) -> Vec<acacia_test::TestLog> {
        let logs = self.logs();
        let fresh = logs[self.emitted_logs..].to_vec();
        self.emitted_logs = logs.len();
        fresh
    }

    pub fn install(&self, app: &mut acacia_app::App) {
        self.captured.install(app);
    }

    pub fn collect(&mut self) {
        self.captured.collect(&mut self.logs);
    }

    pub(crate) fn clock(&self) -> (u64, u64) {
        self.captured.clock()
    }

    pub fn accept(&mut self, command: TestCommand, frame: u64, fixed_tick: u64) -> Result<(), EvidenceError> {
        match command {
            TestCommand::MatchSnapshot {
                name,
                value,
                tolerance,
                source,
            } => {
                if let Err(mut failure) = self.snapshots.compare(&name, &value, tolerance, &mut self.artifacts) {
                    failure.frame = Some(frame);
                    failure.fixed_tick = Some(fixed_tick);
                    failure.source = source;
                    self.failures.push(failure);
                }
            }
            TestCommand::Observe { name, value } => self.observations.push(Observation {
                name,
                value,
                frame,
                fixed_tick,
            }),
            TestCommand::ExpectLog { message, count } => self.expected_logs.push((message, count)),
            TestCommand::AttachText { name, text } => {
                let path = self.artifact_path(&name)?;
                self.store
                    .write(&path, text.as_bytes())
                    .map_err(|source| EvidenceError::WriteArtifact {
                        path: path.clone(),
                        source,
                    })?;
                self.artifacts.push(path.to_string_lossy().into_owned());
            }
            TestCommand::AttachFile { name, path } => {
                let destination = self.artifact_path(&name)?;
                let source_path = PathBuf::from(&path);
                let bytes = self
                    .store
                    .read(&source_path)
                    .map_err(|source| EvidenceError::ReadArtifact {
                        path: source_path,
                        source,
                    })?;
                self.store
                    .write(&destination, &bytes)
                    .map_err(|source| EvidenceError::CopyArtifact {
                        path: destination.clone(),
                        source,
                    })?;
                self.artifacts.push(destination.to_string_lossy().into_owned());
            }
            TestCommand::ReleaseAll => {}
            _ => return Err(EvidenceError::UnsupportedCommand),
        }
        Ok(())
    }

    fn artifact_path(&self, name: &str) -> Result<PathBuf, EvidenceError> {
        let path = std::path::Path::new(name);
        if name.is_empty()
            || name == "logs.json"
            || path.starts_with("snapshots")
            || path.starts_with("images")
            || path.components().any(|part| !matches!(part, Component::Normal(_)))
        {
            return Err(EvidenceError::InvalidArtifactName { name: name.to_owned() });
        }
        let path = self.root.join(path);
        let mut existing = path.as_path();
        while !self.store.exists(existing) && !self.store.is_symlink(existing) {
            existing = existing
                .parent()
                .ok_or_else(|| EvidenceError::NoExistingParent { path: path.clone() })?;
        }
        if !self
            .store
            .canonicalize(existing)
            .map_err(|source| EvidenceError::Canonicalize {
                path: existing.to_path_buf(),
                source,
            })?
            .starts_with(&self.root)
            || self.store.is_symlink(&path)
        {
            return Err(EvidenceError::EscapesRunDirectory { path });
        }
        if let Some(parent) = path.parent() {
            self.store
                .create_dir_all(parent)
                .map_err(|source| EvidenceError::CreateDirectory {
                    path: parent.to_path_buf(),
                    source,
                })?;
        }
        if self.store.exists(&path) {
            return Err(EvidenceError::ArtifactAlreadyExists { name: name.to_owned() });
        }
        Ok(path)
    }

    pub fn validate(&mut self) -> Vec<TestFailure> {
        let mut failures = std::mem::take(&mut self.failures);
        if !self.captured.complete() {
            failures.push(TestFailure::new(
                FailureKind::Infrastructure,
                "test console evidence is incomplete because log entries were dropped",
            ));
        }
        let mut consumed = vec![false; self.logs.len()];
        for (message, expected) in &self.expected_logs {
            let mut count = 0;
            for (index, log) in self.logs.iter().enumerate() {
                if !consumed[index] && log.message.contains(message) {
                    consumed[index] = true;
                    count += 1;
                }
            }
            if count != *expected {
                failures.push(TestFailure::new(
                    FailureKind::Assertion,
                    format!("expected {expected} log entries containing {message:?}, observed {count}"),
                ));
            }
        }
        for (log, consumed) in self.logs.iter().zip(consumed) {
            if log.level == "error" && !consumed {
                let mut failure = TestFailure::new(
                    FailureKind::Script,
                    format!("unexpected error on frame {}: {}", log.frame, log.message),
                );
                failure.frame = Some(log.frame);
                failures.push(failure);
            }
        }
        match serde_json::to_vec_pretty(&self.logs)
            .map_err(|error| error.to_string())
            .and_then(|bytes| {
                self.store
                    .write(&self.root.join("logs.json"), &bytes)
                    .map_err(|error| error.to_string())
            }) {
            Ok(()) => self
                .artifacts
                .push(self.root.join("logs.json").to_string_lossy().into_owned()),
            Err(error) => failures.push(TestFailure::new(
                FailureKind::Infrastructure,
                format!("retain test logs: {error}"),
            )),
        }
        failures
    }
}

pub fn is_input(command: &TestCommand) -> bool {
    matches!(
        command,
        TestCommand::Press { .. }
            | TestCommand::Release { .. }
            | TestCommand::TypeText { .. }
            | TestCommand::MovePointer { .. }
            | TestCommand::PressMouse { .. }
            | TestCommand::ReleaseMouse { .. }
            | TestCommand::Scroll { .. }
            | TestCommand::SetGamepadButton { .. }
            | TestCommand::SetGamepadAxis { .. }
            | TestCommand::ReleaseAll
    )
}

#[cfg(test)]
#[path = "tests/evidence.rs"]
mod tests;
