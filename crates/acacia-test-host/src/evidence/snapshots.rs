use super::EvidenceStore;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use acacia_test::{compare_snapshot, FailureKind, SnapshotTolerance, TestFailure};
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
            return Err(infrastructure(
                "snapshot baseline must remain inside the project",
            ));
        }
        Ok(())
    }
    pub(super) fn new(
        project: &Path,
        artifacts: &Path,
        id: &str,
        update: bool,
        store: Arc<dyn EvidenceStore>,
    ) -> Result<Self, String> {
        let project = store
            .canonicalize(project)
            .map_err(|error| error.to_string())?;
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
        tolerance.validate().map_err(TestFailure::assertion)?;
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
                return Err(TestFailure::assertion(format!("snapshot baseline is missing: {}; review the actual artifact, then run with --update-baselines to create it", baseline_path.display())));
            }
            Err(error) => return Err(infrastructure(error)),
        };
        let expected: Value = serde_json::from_slice(&bytes).map_err(infrastructure)?;
        let differences =
            compare_snapshot(&expected, actual, tolerance).map_err(TestFailure::assertion)?;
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
        failure.expected = Some(Box::new(expected));
        failure.actual = Some(Box::new(actual.clone()));
        Err(failure)
    }
}

fn write(store: &dyn EvidenceStore, path: &Path, value: &Value) -> Result<(), TestFailure> {
    store
        .create_dir_all(path.parent().expect("snapshot has a parent"))
        .map_err(infrastructure)?;
    store
        .write(
            path,
            &serde_json::to_vec_pretty(value).map_err(infrastructure)?,
        )
        .map_err(infrastructure)
}

fn infrastructure(error: impl std::fmt::Display) -> TestFailure {
    TestFailure::new(FailureKind::Infrastructure, error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn baselines_change_only_with_explicit_update_and_failures_retain_actual_and_diff() {
        let project = tempfile::tempdir().unwrap();
        let make = |run: &str, update| {
            SnapshotStore::new(
                project.path(),
                &project.path().join(run),
                "case",
                update,
                Arc::new(super::super::FileEvidenceStore),
            )
            .unwrap()
        };
        let expected = json!({"health": 10, "position": [1.0, 2.0]});
        let mut artifacts = Vec::new();
        let missing = make("missing", false)
            .compare(
                "player",
                &expected,
                SnapshotTolerance::default(),
                &mut artifacts,
            )
            .unwrap_err();
        assert_eq!(missing.kind, FailureKind::Assertion);
        assert!(!project.path().join("tests/baselines").exists());
        assert_eq!(artifacts.len(), 1);
        assert!(Path::new(&artifacts[0]).is_file());
        make("update", true)
            .compare(
                "player",
                &expected,
                SnapshotTolerance::default(),
                &mut artifacts,
            )
            .unwrap();
        make("matching", false)
            .compare(
                "player",
                &expected,
                SnapshotTolerance::default(),
                &mut artifacts,
            )
            .unwrap();
        let changed = json!({"health": 9, "position": [1.0, 2.0]});
        let difference = make("changed", false)
            .compare(
                "player",
                &changed,
                SnapshotTolerance::default(),
                &mut artifacts,
            )
            .unwrap_err();
        assert_eq!(difference.expected.as_deref(), Some(&expected));
        assert!(artifacts.last().unwrap().ends_with("player.diff.json"));
        make("still-original", false)
            .compare(
                "player",
                &expected,
                SnapshotTolerance::default(),
                &mut artifacts,
            )
            .unwrap();
    }

    #[test]
    fn invalid_names_cannot_write_outside_snapshot_directories() {
        let project = tempfile::tempdir().unwrap();
        let store = SnapshotStore::new(
            project.path(),
            &project.path().join("artifacts"),
            "case",
            true,
            Arc::new(super::super::FileEvidenceStore),
        )
        .unwrap();
        for name in ["", "../escape", "/absolute"] {
            assert!(store
                .compare(
                    name,
                    &Value::Null,
                    SnapshotTolerance::default(),
                    &mut Vec::new()
                )
                .is_err());
        }
        assert!(!project.path().join("artifacts").exists());
        assert!(!project.path().join("tests").exists());
    }

    #[cfg(unix)]
    #[test]
    fn external_baseline_symlinks_are_rejected_before_creating_directories() {
        let project = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), project.path().join("tests")).unwrap();
        let store = SnapshotStore::new(
            project.path(),
            &project.path().join("artifacts"),
            "case",
            true,
            Arc::new(super::super::FileEvidenceStore),
        )
        .unwrap();
        let failure = store
            .compare(
                "nested/state",
                &Value::Null,
                SnapshotTolerance::default(),
                &mut Vec::new(),
            )
            .unwrap_err();
        assert_eq!(failure.kind, FailureKind::Infrastructure);
        assert!(!outside.path().join("baselines").exists());
    }
}
