use std::{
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
    pub fn new(
        root: PathBuf,
        project: &std::path::Path,
        id: &str,
        update: bool,
    ) -> Result<Self, String> {
        Self::with_store(root, project, id, update, Arc::new(FileEvidenceStore))
    }

    pub fn with_store(
        root: PathBuf,
        project: &std::path::Path,
        id: &str,
        update: bool,
        store: Arc<dyn EvidenceStore>,
    ) -> Result<Self, String> {
        store
            .create_dir_all(&root)
            .map_err(|error| format!("create test artifact directory: {error}"))?;
        let root = store
            .canonicalize(&root)
            .map_err(|error| error.to_string())?;
        let snapshots =
            snapshots::SnapshotStore::new(project, &root, id, update, Arc::clone(&store))?;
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

    pub fn accept(
        &mut self,
        command: TestCommand,
        frame: u64,
        fixed_tick: u64,
    ) -> Result<(), String> {
        match command {
            TestCommand::MatchSnapshot {
                name,
                value,
                tolerance,
                source,
            } => {
                if let Err(mut failure) =
                    self.snapshots
                        .compare(&name, &value, tolerance, &mut self.artifacts)
                {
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
                    .map_err(|error| host_error(format!("write test artifact: {error}")))?;
                self.artifacts.push(path.to_string_lossy().into_owned());
            }
            TestCommand::AttachFile { name, path } => {
                let destination = self.artifact_path(&name)?;
                let bytes = self
                    .store
                    .read(std::path::Path::new(&path))
                    .map_err(|error| format!("read test artifact: {error}"))?;
                self.store
                    .write(&destination, &bytes)
                    .map_err(|error| host_error(format!("copy test artifact: {error}")))?;
                self.artifacts
                    .push(destination.to_string_lossy().into_owned());
            }
            TestCommand::ReleaseAll => {}
            _ => return Err("runtime command cannot execute after the host has stopped".into()),
        }
        Ok(())
    }

    fn artifact_path(&self, name: &str) -> Result<PathBuf, String> {
        let path = std::path::Path::new(name);
        if name.is_empty()
            || name == "logs.json"
            || path.starts_with("snapshots")
            || path.starts_with("images")
            || path
                .components()
                .any(|part| !matches!(part, Component::Normal(_)))
        {
            return Err(host_error(
                "artifact names must be relative paths without parent components",
            ));
        }
        let path = self.root.join(path);
        let mut existing = path.as_path();
        while !self.store.exists(existing) && !self.store.is_symlink(existing) {
            existing = existing.parent().ok_or("artifact has no existing parent")?;
        }
        if !self
            .store
            .canonicalize(existing)
            .map_err(|error| error.to_string())?
            .starts_with(&self.root)
            || self.store.is_symlink(&path)
        {
            return Err("artifact must remain inside its run directory".to_owned());
        }
        if let Some(parent) = path.parent() {
            self.store
                .create_dir_all(parent)
                .map_err(|error| host_error(error.to_string()))?;
        }
        if self.store.exists(&path) {
            return Err(host_error(format!("test artifact already exists: {name}")));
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
                    format!(
                        "expected {expected} log entries containing {message:?}, observed {count}"
                    ),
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

fn host_error(message: impl Into<String>) -> String {
    message.into()
}

#[cfg(test)]
#[path = "tests/evidence.rs"]
mod tests;
