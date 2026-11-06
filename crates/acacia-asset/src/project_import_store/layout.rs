use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

use crate::{AssetRegistryError, Sha256Digest};

pub(super) const MACHINE_LOCAL_DIR: &str = "caches";
pub(super) const STORE_DIR: &str = "imports";
pub(super) const HEAD_FILE: &str = "assets.registry";
pub(super) const LOCK_FILE: &str = ".writer.lock";
pub(super) const WRITE_FENCE_MARKER_FILE: &str = ".write-fence";
pub(super) const IGNORABLE_OS_METADATA_FILES: &[&str] = &[".DS_Store", "Thumbs.db", ".localized"];
pub(super) const GENERATIONS_DIR: &str = "generations";
pub(super) const MANIFESTS_DIR: &str = "manifests";
pub(super) const OBJECTS_DIR: &str = "objects";
pub(super) const SHA256_DIR: &str = "sha256";
pub(super) const STAGING_DIR: &str = "staging";
pub(super) const GENERATION_FILE: &str = "generation.toml";
pub(super) const REGISTRY_FILE: &str = "registry.toml";

pub(super) fn is_ignorable_os_metadata(entry: &std::fs::DirEntry) -> std::io::Result<bool> {
    let file_name = entry.file_name();
    if !IGNORABLE_OS_METADATA_FILES
        .iter()
        .any(|name| file_name == OsStr::new(name))
    {
        return Ok(false);
    }
    Ok(entry.file_type()?.is_file())
}

/// The two import trees a project keeps.
///
/// `live_root` is the machine-local store every write lands in, and nothing
/// under it is tracked. `baseline_root` is the tracked baseline a checkout
/// ships, which the store only ever reads: a project that has never been
/// imported on this machine boots from it, so merely running the editor cannot
/// rewrite a tracked file.
///
/// `root` says which of the two the current generation is read from, and that
/// alone. Objects, staging, the writer lock and the write fence are rebuildable
/// per machine and so are never tracked and never published: they exist under
/// `live_root` only. Addressing them through `root` is what sent a
/// baseline-loaded store looking for objects in a tree that by design never
/// receives any.
#[derive(Debug, Clone)]
pub(super) struct StoreLayout {
    pub(super) project_root: PathBuf,
    /// The tree the current generation is read from: `live_root`, or
    /// `baseline_root` when this machine has never imported the project.
    pub(super) root: PathBuf,
    /// The machine-local store. Every write, object, staging entry and lock
    /// resolves here, whichever tree `root` names.
    pub(super) live_root: PathBuf,
    pub(super) baseline_root: PathBuf,
}

impl StoreLayout {
    pub(super) fn resolve(project_root: &Path) -> Result<Self, AssetRegistryError> {
        let metadata = std::fs::symlink_metadata(project_root).map_err(|source| {
            AssetRegistryError::ImportWriterLeaseResolve {
                project_root: project_root.to_path_buf(),
                source,
            }
        })?;
        if !metadata.file_type().is_dir() {
            return Err(AssetRegistryError::Import(format!(
                "project root {} is not a regular directory",
                project_root.display()
            )));
        }
        let project_root = std::fs::canonicalize(project_root).map_err(|source| {
            AssetRegistryError::ImportWriterLeaseResolve {
                project_root: project_root.to_path_buf(),
                source,
            }
        })?;
        let live_root = project_root.join(MACHINE_LOCAL_DIR).join(STORE_DIR);
        let baseline_root = project_root.join(STORE_DIR);
        validate_optional_directory(&live_root, "project import store")?;
        validate_optional_directory(&baseline_root, "project import baseline")?;
        Ok(Self {
            project_root,
            root: live_root.clone(),
            live_root,
            baseline_root,
        })
    }

    /// The tracked baseline addressed as if it were the store.
    ///
    /// Reads resolve against whichever tree holds the current state, so this is
    /// how a project never imported on this machine loads its generation. No
    /// write path takes it: the baseline is payload, not a store to mutate.
    ///
    /// `live_root` is carried through unchanged. The objects the baseline's
    /// records name were only ever written to the machine-local tree, so they
    /// keep resolving there even while the generation naming them is read from
    /// the baseline.
    pub(super) fn baseline(&self) -> Self {
        Self {
            project_root: self.project_root.clone(),
            root: self.baseline_root.clone(),
            live_root: self.live_root.clone(),
            baseline_root: self.baseline_root.clone(),
        }
    }

    pub(super) fn create_root(&self) -> Result<(), AssetRegistryError> {
        create_confined_directory(&self.project_root, &self.live_root)?;
        Ok(())
    }

    pub(super) fn head(&self) -> PathBuf {
        self.root.join(HEAD_FILE)
    }

    pub(super) fn lock(&self) -> PathBuf {
        self.live_root.join(LOCK_FILE)
    }

    pub(super) fn write_fence_marker(&self) -> PathBuf {
        self.live_root.join(WRITE_FENCE_MARKER_FILE)
    }

    pub(super) fn generations(&self) -> PathBuf {
        self.root.join(GENERATIONS_DIR)
    }

    pub(super) fn generation(&self, sha256: &Sha256Digest) -> PathBuf {
        self.generations().join(sha256.as_str())
    }

    pub(super) fn objects(&self) -> PathBuf {
        self.live_root.join(OBJECTS_DIR)
    }

    pub(super) fn sha256_objects(&self) -> PathBuf {
        self.objects().join(SHA256_DIR)
    }

    pub(super) fn object(&self, sha256: &Sha256Digest) -> PathBuf {
        object_path(&self.live_root, sha256)
    }

    pub(super) fn staging(&self) -> PathBuf {
        self.live_root.join(STAGING_DIR)
    }
}

pub(super) fn object_path(root: &Path, sha256: &Sha256Digest) -> PathBuf {
    root.join(OBJECTS_DIR)
        .join(SHA256_DIR)
        .join(&sha256.as_str()[..2])
        .join(sha256.as_str())
}

pub(super) fn validate_optional_directory(
    path: &Path,
    name: &str,
) -> Result<(), AssetRegistryError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_dir() => Ok(()),
        Ok(_) => Err(AssetRegistryError::Import(format!(
            "{name} {} is not a regular directory",
            path.display()
        ))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn optional_metadata(
    path: &Path,
) -> Result<Option<std::fs::Metadata>, AssetRegistryError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub(super) fn require_directory(path: &Path, name: &str) -> Result<(), AssetRegistryError> {
    let metadata = std::fs::symlink_metadata(path)?;
    if !metadata.file_type().is_dir() {
        return Err(AssetRegistryError::Import(format!(
            "{name} {} is not a regular directory",
            path.display()
        )));
    }
    Ok(())
}

pub(super) fn require_file(path: &Path, name: &str) -> Result<(), AssetRegistryError> {
    let metadata = std::fs::symlink_metadata(path)?;
    if !metadata.file_type().is_file() {
        return Err(AssetRegistryError::Import(format!(
            "{name} {} is not a regular file",
            path.display()
        )));
    }
    Ok(())
}

pub(super) fn create_confined_directory(
    root: &Path,
    path: &Path,
) -> Result<(), AssetRegistryError> {
    if path == root {
        require_directory(root, "confinement root")?;
        return Ok(());
    }
    let relative = path.strip_prefix(root).map_err(|_| {
        AssetRegistryError::Import(format!(
            "directory {} escapes confinement root {}",
            path.display(),
            root.display()
        ))
    })?;
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(component) = component else {
            return Err(AssetRegistryError::Import(format!(
                "directory {} is not canonical",
                path.display()
            )));
        };
        current.push(component);
        match std::fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_dir() => {}
            Ok(_) => {
                return Err(AssetRegistryError::Import(format!(
                    "directory {} is not a regular directory",
                    current.display()
                )));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                match std::fs::create_dir(&current) {
                    Ok(()) => {}
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                        let metadata = std::fs::symlink_metadata(&current)?;
                        if !metadata.file_type().is_dir() {
                            return Err(AssetRegistryError::Import(format!(
                                "directory {} is not a regular directory",
                                current.display()
                            )));
                        }
                    }
                    Err(error) => return Err(error.into()),
                }
            }
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

pub(super) fn require_confined_directory(
    root: &Path,
    path: &Path,
) -> Result<(), AssetRegistryError> {
    if path == root {
        return require_directory(root, "confinement root");
    }
    let relative = path.strip_prefix(root).map_err(|_| {
        AssetRegistryError::Import(format!(
            "directory {} escapes confinement root {}",
            path.display(),
            root.display()
        ))
    })?;
    let mut current = root.to_path_buf();
    require_directory(&current, "confinement root")?;
    for component in relative.components() {
        let Component::Normal(component) = component else {
            return Err(AssetRegistryError::Import(format!(
                "directory {} is not canonical",
                path.display()
            )));
        };
        current.push(component);
        require_directory(&current, "confined directory")?;
    }
    Ok(())
}

pub(super) fn sync_directory(path: &Path) -> Result<(), AssetRegistryError> {
    crate::durable_fs::sync_directory(path)?;
    Ok(())
}
