use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::{Component, Path, PathBuf},
    sync::Mutex,
};

/// Storage supplied by the execution platform. Comparison and naming policy
/// remain in Evidence; this interface only reads and retains bytes.
pub trait EvidenceStore: Send + Sync {
    fn read(&self, path: &Path) -> io::Result<Vec<u8>>;
    fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()>;
    fn exists(&self, path: &Path) -> bool;
    fn create_dir_all(&self, path: &Path) -> io::Result<()>;
    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf>;
    fn is_symlink(&self, path: &Path) -> bool;
}

pub struct FileEvidenceStore;
impl EvidenceStore for FileEvidenceStore {
    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        std::fs::read(path)
    }
    fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        std::fs::write(path, bytes)
    }
    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }
    fn create_dir_all(&self, path: &Path) -> io::Result<()> {
        std::fs::create_dir_all(path)
    }
    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        path.canonicalize()
    }
    fn is_symlink(&self, path: &Path) -> bool {
        path.is_symlink()
    }
}

#[derive(Default)]
struct MemoryFiles {
    files: BTreeMap<PathBuf, Vec<u8>>,
    directories: BTreeSet<PathBuf>,
}

/// Browser files preloaded by the platform adapter, including reviewed
/// baselines. The adapter retrieves retained artifacts after finishing a case.
#[derive(Default)]
pub struct MemoryEvidenceStore(Mutex<MemoryFiles>);

impl MemoryEvidenceStore {
    pub fn new(files: BTreeMap<PathBuf, Vec<u8>>) -> io::Result<Self> {
        let store = Self::default();
        store.create_dir_all(Path::new("/"))?;
        for (path, bytes) in files {
            store.create_dir_all(path.parent().ok_or_else(|| invalid("file has no parent"))?)?;
            store.write(&path, &bytes)?;
        }
        Ok(store)
    }

    pub fn snapshot(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        self.0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .files
            .clone()
    }
}

impl EvidenceStore for MemoryEvidenceStore {
    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .files
            .get(&absolute(path)?)
            .cloned()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "evidence file not found"))
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        let path = absolute(path)?;
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        if state.directories.contains(&path) {
            return Err(invalid("evidence path is a directory"));
        }
        if !path
            .parent()
            .is_some_and(|parent| state.directories.contains(parent))
        {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "evidence parent not found",
            ));
        }
        state.files.insert(path, bytes.to_vec());
        Ok(())
    }

    fn exists(&self, path: &Path) -> bool {
        let Ok(path) = absolute(path) else {
            return false;
        };
        let state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        state.files.contains_key(&path) || state.directories.contains(&path)
    }

    fn create_dir_all(&self, path: &Path) -> io::Result<()> {
        let path = absolute(path)?;
        let mut state = self.0.lock().unwrap_or_else(|error| error.into_inner());
        if path
            .ancestors()
            .any(|parent| state.files.contains_key(parent))
        {
            return Err(invalid("evidence parent is a file"));
        }
        state
            .directories
            .extend(path.ancestors().map(Path::to_owned));
        Ok(())
    }

    fn canonicalize(&self, path: &Path) -> io::Result<PathBuf> {
        let path = absolute(path)?;
        if self.exists(&path) {
            Ok(path)
        } else {
            Err(io::Error::new(
                io::ErrorKind::NotFound,
                "evidence path not found",
            ))
        }
    }

    fn is_symlink(&self, _: &Path) -> bool {
        false
    }
}

fn absolute(path: &Path) -> io::Result<PathBuf> {
    // Virtual paths have a lexical root even on targets without a filesystem.
    if !path.has_root()
        || path
            .components()
            .any(|part| !matches!(part, Component::Normal(_) | Component::RootDir))
    {
        return Err(invalid(
            "memory evidence paths must be absolute without parent components",
        ));
    }
    Ok(path.to_owned())
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evidence::Evidence;
    use acacia_test::{FailureKind, SnapshotTolerance, TestCommand};
    use std::sync::Arc;

    #[test]
    fn portable_evidence_compares_reviewed_bytes_and_retains_source_clock_and_diff() {
        let store = Arc::new(MemoryEvidenceStore::new(BTreeMap::new()).unwrap());
        store.create_dir_all(Path::new("/project")).unwrap();
        let command = |value| TestCommand::MatchSnapshot {
            name: "score".into(),
            value,
            tolerance: SnapshotTolerance::default(),
            source: Some(acacia_test::SourceLocation {
                file: "Cases.cs".into(),
                line: 42,
            }),
        };
        let mut baseline = Evidence::with_store(
            "/update".into(),
            Path::new("/project"),
            "case",
            true,
            store.clone(),
        )
        .unwrap();
        baseline.accept(command(10.into()), 1, 0).unwrap();
        assert!(baseline.validate().is_empty());
        let reviewed = store
            .snapshot()
            .into_iter()
            .filter(|(path, _)| path.starts_with("/project"))
            .collect();
        let isolated = Arc::new(MemoryEvidenceStore::new(reviewed).unwrap());
        let mut actual = Evidence::with_store(
            "/artifacts".into(),
            Path::new("/project"),
            "case",
            false,
            isolated.clone(),
        )
        .unwrap();
        actual.accept(command(9.into()), 4, 2).unwrap();
        let failures = actual.validate();
        assert_eq!(failures.len(), 1);
        assert_eq!(failures[0].kind, FailureKind::Assertion);
        assert_eq!(failures[0].source.as_ref().unwrap().line, 42);
        assert_eq!(failures[0].frame, Some(4));
        assert_eq!(failures[0].fixed_tick, Some(2));
        let diff = isolated
            .read(Path::new("/artifacts/snapshots/score.diff.json"))
            .unwrap();
        let diff: serde_json::Value = serde_json::from_slice(&diff).unwrap();
        assert_eq!(diff[0]["expected"], 10);
        assert_eq!(diff[0]["actual"], 9);
        assert!(isolated.exists(Path::new("/artifacts/logs.json")));
    }

    #[test]
    fn memory_storage_refuses_traversal_and_file_directory_collisions() {
        let store = MemoryEvidenceStore::new(BTreeMap::new()).unwrap();
        for invalid in ["relative", "/root/../escape"] {
            assert!(store.create_dir_all(Path::new(invalid)).is_err());
            assert!(store.write(Path::new(invalid), b"bytes").is_err());
        }
        store.write(Path::new("/file"), b"original").unwrap();
        assert!(store.create_dir_all(Path::new("/file/child")).is_err());
        assert!(store.write(Path::new("/missing/child"), b"bytes").is_err());
        assert!(store.write(Path::new("/"), b"bytes").is_err());
        assert_eq!(store.read(Path::new("/file")).unwrap(), b"original");
    }
}
