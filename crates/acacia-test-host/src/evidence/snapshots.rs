use super::{EvidenceError, EvidenceStore};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use acacia_test::{FailureKind, SnapshotTolerance, TestFailure, compare_snapshot};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub(super) struct SnapshotStore {
    project: PathBuf,
    baselines: PathBuf,
    artifacts: PathBuf,
    update: bool,
    store: Arc<dyn EvidenceStore>,
}

impl SnapshotStore {
    pub(super) fn baseline(&self, name: &str) -> PathBuf {
        self.baselines.join(name)
    }
    pub(super) fn updating(&self) -> bool {
        self.update
    }

    pub(super) fn prepare_baseline(&self, path: &Path) -> Result<(), TestFailure> {
        self.validate_baseline(path)?;
        let parent = path.parent().expect("baseline has a parent");
        self.store.create_dir_all(parent).map_err(infrastructure)?;
        self.validate_baseline(path)
    }

    pub(super) fn validate_baseline(&self, path: &Path) -> Result<(), TestFailure> {
        let mut existing = path;
        while !self.store.exists(existing) && !self.store.is_symlink(existing) {
            existing = existing
                .parent()
                .ok_or_else(|| infrastructure("baseline has no existing parent"))?;
        }
        let resolved = self.store.canonicalize(existing).map_err(infrastructure)?;
        if !resolved.starts_with(&self.project) || self.store.is_symlink(path) {
            return Err(infrastructure("snapshot baseline must remain inside the project"));
        }
        Ok(())
    }
    pub(super) fn new(
        project: &Path,
        artifacts: &Path,
        id: &str,
        update: bool,
        store: Arc<dyn EvidenceStore>,
    ) -> Result<Self, EvidenceError> {
        let project = store
            .canonicalize(project)
            .map_err(|source| EvidenceError::Canonicalize {
                path: project.to_path_buf(),
                source,
            })?;
        let key = Sha256::digest(id.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        Ok(Self {
            baselines: project.join("tests/baselines").join(key),
            project,
            artifacts: artifacts.join("snapshots"),
            update,
            store,
        })
    }

    pub(super) fn compare(
        &self,
        name: &str,
        actual: &Value,
        tolerance: SnapshotTolerance,
        artifacts: &mut Vec<String>,
    ) -> Result<(), TestFailure> {
        acacia_test::engine::validate_snapshot_tolerance(tolerance)
            .map_err(|error| TestFailure::assertion(error.to_string()))?;
        if name.is_empty()
            || Path::new(name)
                .components()
                .any(|part| !matches!(part, Component::Normal(_)))
        {
            return Err(TestFailure::assertion(
                "snapshot names must be relative paths without parent components",
            ));
        }
        let actual_path = self.artifacts.join(format!("{name}.actual.json"));
        let baseline_path = self.baseline(&format!("{name}.json"));
        if self.store.exists(&actual_path) {
            return Err(TestFailure::assertion(format!(
                "snapshot name was used more than once: {name}"
            )));
        }
        write(self.store.as_ref(), &actual_path, actual)?;
        artifacts.push(actual_path.to_string_lossy().into_owned());
        if self.updating() {
            self.prepare_baseline(&baseline_path)?;
            write(self.store.as_ref(), &baseline_path, actual)?;
            return Ok(());
        }
        self.validate_baseline(&baseline_path)?;
        let bytes = match self.store.read(&baseline_path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(TestFailure::assertion(format!(
                    "snapshot baseline is missing: {}; review the actual artifact, then run with --update-baselines to create it",
                    baseline_path.display()
                )));
            }
            Err(error) => return Err(infrastructure(error)),
        };
        let expected: Value = serde_json::from_slice(&bytes).map_err(infrastructure)?;
        let differences = compare_snapshot(&expected, actual, tolerance)
            .map_err(|error| TestFailure::assertion(error.to_string()))?;
        if differences.is_empty() {
            return Ok(());
        }
        let diff_path = self.artifacts.join(format!("{name}.diff.json"));
        write(
            self.store.as_ref(),
            &diff_path,
            &serde_json::to_value(&differences).map_err(infrastructure)?,
        )?;
        artifacts.push(diff_path.to_string_lossy().into_owned());
        let mut failure = TestFailure::assertion(format!(
            "snapshot {name:?} differs at {} (up to 32 differences retained)",
            differences[0].path
        ));
        acacia_test::engine::set_failure_expected(&mut failure, Some(expected));
        acacia_test::engine::set_failure_actual(&mut failure, Some(actual.clone()));
        Err(failure)
    }
}

fn write(store: &dyn EvidenceStore, path: &Path, value: &Value) -> Result<(), TestFailure> {
    store
        .create_dir_all(path.parent().expect("snapshot has a parent"))
        .map_err(infrastructure)?;
    store
        .write(path, &serde_json::to_vec_pretty(value).map_err(infrastructure)?)
        .map_err(infrastructure)
}

fn infrastructure(error: impl std::fmt::Display) -> TestFailure {
    TestFailure::new(FailureKind::Infrastructure, error.to_string())
}

#[cfg(test)]
#[path = "../tests/evidence/snapshots/mod.rs"]
mod tests;
