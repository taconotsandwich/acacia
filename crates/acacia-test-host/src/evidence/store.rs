use std::{
    io,
    path::{Path, PathBuf},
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
