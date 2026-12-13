use std::ops::Deref;
use std::path::{Path, PathBuf};

/// A canonical directory under the system temp directory that the test owns:
/// the whole tree is removed when the value drops, whether the test passed or
/// failed. It dereferences to the directory's path.
pub(crate) struct TestDir {
    path: PathBuf,
    _root: tempfile::TempDir,
}

impl TestDir {
    /// A fresh directory whose name starts with `prefix`.
    pub(crate) fn new(prefix: &str) -> Self {
        Self::create(prefix, None)
    }

    /// A fresh `subdirectory` inside a fresh directory whose name starts with
    /// `prefix`; the path is the subdirectory, the removal covers both.
    #[cfg(feature = "import-worker-fixtures")]
    pub(crate) fn with_subdirectory(prefix: &str, subdirectory: &str) -> Self {
        Self::create(prefix, Some(subdirectory))
    }

    fn create(prefix: &str, subdirectory: Option<&str>) -> Self {
        let root = tempfile::Builder::new()
            .prefix(prefix)
            .tempdir()
            .expect("create temp dir");
        let mut path = root.path().to_path_buf();
        if let Some(subdirectory) = subdirectory {
            path.push(subdirectory);
            std::fs::create_dir_all(&path).expect("create temp subdirectory");
        }
        // Resolve symlinks such as /var -> /private/var on macOS.
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        Self { path, _root: root }
    }
}

impl Deref for TestDir {
    type Target = PathBuf;

    fn deref(&self) -> &PathBuf {
        &self.path
    }
}

impl AsRef<Path> for TestDir {
    fn as_ref(&self) -> &Path {
        &self.path
    }
}

impl From<&TestDir> for PathBuf {
    fn from(directory: &TestDir) -> PathBuf {
        directory.path.clone()
    }
}
