use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

use acacia_asset::{project_import_cache_dir, AssetRegistryError};

use super::ImportPipeline;

const WRITER_LEASE_FILE: &str = ".writer.lock";

#[derive(Debug)]
pub(super) struct ProjectImportWriterLease {
    path: PathBuf,
    _file: File,
}

impl ProjectImportWriterLease {
    fn acquire(project_root: &Path) -> Result<Self, AssetRegistryError> {
        let path = writer_lease_path(project_root)?;
        let parent = path
            .parent()
            .expect("project import writer lease has a parent directory");
        std::fs::create_dir_all(parent).map_err(|source| {
            AssetRegistryError::ImportWriterLeaseOpen {
                path: path.clone(),
                source,
            }
        })?;
        // The lease file is only an advisory-lock handle (`_file`); its bytes are
        // never read or written, so preserve the existing open behaviour of
        // creating-or-opening without disturbing any existing file.
        let file = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&path)
            .map_err(|source| AssetRegistryError::ImportWriterLeaseOpen {
                path: path.clone(),
                source,
            })?;

        match file.try_lock() {
            Ok(()) => Ok(Self { path, _file: file }),
            Err(TryLockError::WouldBlock) => {
                Err(AssetRegistryError::ImportWriterContended { path })
            }
            Err(TryLockError::Error(source)) => {
                Err(AssetRegistryError::ImportWriterLeaseAcquire { path, source })
            }
        }
    }
}

impl ImportPipeline {
    pub(crate) fn ensure_writer_lease(&mut self) -> Result<(), AssetRegistryError> {
        let project_root = project_root_for_store_path(&self.asset_dir)?;
        self.ensure_writer_lease_for_project(&project_root)
    }

    pub(super) fn ensure_writer_lease_for_registry(
        &mut self,
        registry_path: &Path,
    ) -> Result<(), AssetRegistryError> {
        let project_root = project_root_for_store_path(registry_path)?;
        self.ensure_writer_lease_for_project(&project_root)
    }

    fn ensure_writer_lease_for_project(
        &mut self,
        project_root: &Path,
    ) -> Result<(), AssetRegistryError> {
        let requested_path = writer_lease_path(project_root)?;
        if let Some(lease) = &self.writer_lease {
            if lease.path == requested_path {
                return Ok(());
            }
            return Err(AssetRegistryError::ImportWriterLeaseScope {
                held_path: lease.path.clone(),
                requested_path,
            });
        }
        self.writer_lease = Some(ProjectImportWriterLease::acquire(project_root)?);
        Ok(())
    }

    pub(super) fn finish_writer_batch(&mut self) {
        self.writer_lease = None;
    }
}

pub(super) fn with_writer_lease<T>(
    project_root: &Path,
    operation: impl FnOnce() -> Result<T, AssetRegistryError>,
) -> Result<T, AssetRegistryError> {
    let _lease = ProjectImportWriterLease::acquire(project_root)?;
    operation()
}

fn writer_lease_path(project_root: &Path) -> Result<PathBuf, AssetRegistryError> {
    let project_root = std::fs::canonicalize(project_root).map_err(|source| {
        AssetRegistryError::ImportWriterLeaseResolve {
            project_root: project_root.to_path_buf(),
            source,
        }
    })?;
    Ok(project_import_cache_dir(&project_root).join(WRITER_LEASE_FILE))
}

fn project_root_for_store_path(path: &Path) -> Result<PathBuf, AssetRegistryError> {
    match path.parent() {
        Some(parent) if parent.as_os_str().is_empty() => Ok(PathBuf::from(".")),
        Some(parent) => Ok(parent.to_path_buf()),
        None => Err(AssetRegistryError::ImportWriterLeaseResolve {
            project_root: path.to_path_buf(),
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "import store path has no project parent",
            ),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_pipeline(
        asset_dir: impl Into<PathBuf>,
        cache_dir: impl Into<PathBuf>,
    ) -> ImportPipeline {
        crate::ImporterRegistry::new().into_pipeline(asset_dir, cache_dir)
    }

    fn copy_pipeline(
        asset_dir: impl Into<PathBuf>,
        cache_dir: impl Into<PathBuf>,
    ) -> ImportPipeline {
        let mut registry = crate::ImporterRegistry::new();
        registry
            .register(crate::CopyImporter)
            .expect("register copy importer");
        registry.into_pipeline(asset_dir, cache_dir)
    }

    #[test]
    fn independent_descriptors_contend_until_the_writer_releases() {
        let project = tempfile::tempdir().expect("create project directory");
        let first = ProjectImportWriterLease::acquire(project.path()).expect("acquire first lease");

        let error = ProjectImportWriterLease::acquire(project.path())
            .expect_err("second lease must contend");
        match error {
            AssetRegistryError::ImportWriterContended { path } => {
                assert_eq!(
                    path,
                    writer_lease_path(project.path()).expect("resolve writer lease path")
                );
            }
            other => panic!("expected explicit writer contention, got {other}"),
        }

        drop(first);
        ProjectImportWriterLease::acquire(project.path())
            .expect("released lease must be acquirable");
    }

    #[test]
    fn pipeline_holds_the_lease_from_load_through_save() {
        let project = tempfile::tempdir().expect("create project directory");
        let asset_dir = project.path().join("assets");
        let cache_dir = project.path().join(".acacia-cache/imports");
        std::fs::create_dir_all(&asset_dir).expect("create asset directory");

        let mut first = empty_pipeline(&asset_dir, &cache_dir);
        first.load_state().expect("first pipeline loads state");

        let mut second = empty_pipeline(&asset_dir, &cache_dir);
        assert!(matches!(
            second.load_state(),
            Err(AssetRegistryError::ImportWriterContended { .. })
        ));

        first.save_state().expect("first pipeline saves state");
        second
            .load_state()
            .expect("second pipeline acquires released lease");
    }

    #[test]
    fn pipelines_with_distinct_cache_dirs_contend_on_the_project_writer() {
        let project = tempfile::tempdir().expect("create project directory");
        let asset_dir = project.path().join("assets");
        std::fs::create_dir_all(&asset_dir).expect("create asset directory");
        let source = asset_dir.join("item.txt");
        std::fs::write(&source, b"content").expect("write source");
        let mut client = copy_pipeline(&asset_dir, project.path().join(".acacia-cache"));
        let mut server = copy_pipeline(&asset_dir, project.path().join(".acacia-cache/server"));

        client.import_file(&source).expect("client imports source");
        assert!(matches!(
            server.import_file(&source),
            Err(AssetRegistryError::ImportWriterContended { .. })
        ));
    }

    #[test]
    fn empty_manifest_writer_uses_the_project_writer_lease() {
        let project = tempfile::tempdir().expect("create project directory");
        let asset_dir = project.path().join("assets");
        let client_cache = project.path().join(".acacia-cache");
        let server_cache = project.path().join(".acacia-cache/server");
        std::fs::create_dir_all(&asset_dir).expect("create asset directory");
        let mut client = empty_pipeline(&asset_dir, &client_cache);
        client.load_state().expect("client pipeline loads state");

        assert!(matches!(
            crate::write_empty_import_manifest(
                project.path(),
                &server_cache,
                &acacia_asset::ImportTarget::default(),
            ),
            Err(AssetRegistryError::ImportWriterContended { .. })
        ));
    }

    #[test]
    fn relative_store_path_uses_the_current_project_root() {
        assert_eq!(
            project_root_for_store_path(Path::new("assets")).expect("resolve relative asset root"),
            Path::new(".")
        );
    }
}
