use alloc::sync::Arc;
use std::fs::{File, OpenOptions};
use std::path::Path;

use acacia_file_lock::{FileLock, TryLockError};

use crate::AssetRegistryError;

use super::layout::{StoreLayout, optional_metadata, sync_directory};
use super::process_gate::{GateReadGuard, GateWriteGuard, gate_for_root};
use super::read::read_head;
use super::{ProjectImportStore, ProjectImportWrite};

pub struct ProjectImportWriteFence {
    inner: Arc<ExclusiveFenceInner>,
    pending: bool,
    recovery_write_blocked: bool,
}

pub(super) struct ExclusiveFenceInner {
    pub(super) layout: StoreLayout,
    _lease: FileLock,
    _process_gate: GateWriteGuard,
}

pub(super) enum ProjectImportFenceGuard {
    Shared {
        _lease: FileLock,
        _process_gate: GateReadGuard,
    },
    Writer {
        _lease: FileLock,
        _process_gate: GateWriteGuard,
    },
    Fenced {
        _lease: Arc<ExclusiveFenceInner>,
    },
}

impl ProjectImportWriteFence {
    pub(super) fn acquire(project_root: &Path) -> Result<Self, AssetRegistryError> {
        let layout = StoreLayout::resolve(project_root)?;
        layout.create_root()?;
        let lock_path = layout.lock();
        let process_gate = gate_for_root(&layout.live_root).write(&lock_path)?;
        let lease = match FileLock::try_lock(open_lock_file(&layout)?) {
            Ok(lease) => lease,
            Err(TryLockError::WouldBlock(_)) => {
                return Err(AssetRegistryError::ImportWriteFenceBusy { path: lock_path });
            }
            Err(TryLockError::Error(source)) => {
                return Err(AssetRegistryError::ImportWriteFenceAcquire {
                    path: lock_path,
                    source,
                });
            }
        };
        validate_open_lock_identity(&lock_path, lease.file())?;
        read_head(&layout)?;
        let pending = marker_exists(&layout)?;
        Ok(Self {
            inner: Arc::new(ExclusiveFenceInner {
                layout,
                _lease: lease,
                _process_gate: process_gate,
            }),
            pending,
            recovery_write_blocked: pending,
        })
    }

    pub fn mark_pending(&mut self) -> Result<(), AssetRegistryError> {
        if !self.pending {
            ensure_marker(&self.inner.layout)?;
            self.pending = true;
        }
        Ok(())
    }

    pub fn recovery_pending(&self) -> bool {
        self.pending
    }

    pub fn authorize_pending_recovery(&mut self) -> Result<(), AssetRegistryError> {
        if !self.pending {
            return Err(AssetRegistryError::Import(
                "project import recovery cannot be authorized without a pending marker".to_string(),
            ));
        }
        self.recovery_write_blocked = false;
        Ok(())
    }

    pub fn begin_write(&self) -> Result<ProjectImportWrite, AssetRegistryError> {
        if self.recovery_write_blocked {
            return Err(AssetRegistryError::ImportRecoveryPending {
                path: self.inner.layout.write_fence_marker(),
            });
        }
        ProjectImportWrite::begin_fenced(Arc::clone(&self.inner))
    }

    pub fn open(&self) -> Result<ProjectImportStore, AssetRegistryError> {
        super::read::load_current(&self.inner.layout)
    }

    pub fn open_generation(
        &self,
        generation_sha256: &crate::Sha256Digest,
    ) -> Result<ProjectImportStore, AssetRegistryError> {
        super::read::load_exact(&self.inner.layout, generation_sha256)
    }

    pub fn clear(&mut self) -> Result<(), AssetRegistryError> {
        self.clear_inner(false)
    }

    fn clear_inner(&mut self, inject_after_removal: bool) -> Result<(), AssetRegistryError> {
        let marker = self.inner.layout.write_fence_marker();
        match std::fs::symlink_metadata(&marker) {
            Ok(metadata) if metadata.file_type().is_file() => {
                std::fs::remove_file(&marker)?;
            }
            Ok(_) => {
                return Err(AssetRegistryError::Import(format!(
                    "project import write fence marker {} is not a regular file",
                    marker.display()
                )));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        #[cfg(not(test))]
        let _ = inject_after_removal;
        #[cfg(test)]
        if inject_after_removal {
            return Err(AssetRegistryError::Import(
                "injected failure after project import fence marker removal".to_string(),
            ));
        }
        sync_directory(&self.inner.layout.live_root)?;
        self.pending = false;
        self.recovery_write_blocked = false;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn clear_after_removal_fault(&mut self) -> Result<(), AssetRegistryError> {
        self.clear_inner(true)
    }
}

impl ProjectImportFenceGuard {
    pub(super) fn acquire_shared(layout: &StoreLayout) -> Result<Option<Self>, AssetRegistryError> {
        let process_gate = gate_for_root(&layout.live_root).read(&layout.lock())?;
        if optional_metadata(&layout.live_root)?.is_none() {
            return Ok(None);
        }
        let lock_path = layout.lock();
        let lease = match FileLock::try_lock_shared(open_lock_file(layout)?) {
            Ok(lease) => lease,
            Err(TryLockError::WouldBlock(_)) => {
                return Err(AssetRegistryError::ImportWriteFenceBusy { path: lock_path });
            }
            Err(TryLockError::Error(source)) => {
                return Err(AssetRegistryError::ImportWriteFenceAcquire {
                    path: lock_path,
                    source,
                });
            }
        };
        validate_open_lock_identity(&lock_path, lease.file())?;
        let marker = layout.write_fence_marker();
        match std::fs::symlink_metadata(&marker) {
            Ok(metadata) if metadata.file_type().is_file() => {
                return Err(AssetRegistryError::ImportRecoveryPending { path: marker });
            }
            Ok(_) => {
                return Err(AssetRegistryError::Import(format!(
                    "project import write fence marker {} is not a regular file",
                    marker.display()
                )));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        Ok(Some(Self::Shared {
            _lease: lease,
            _process_gate: process_gate,
        }))
    }

    pub(super) fn acquire_writer(layout: &StoreLayout) -> Result<Self, AssetRegistryError> {
        let process_gate = gate_for_root(&layout.live_root).write(&layout.lock())?;
        let lock_path = layout.lock();
        let lease = match FileLock::try_lock(open_lock_file(layout)?) {
            Ok(lease) => lease,
            Err(TryLockError::WouldBlock(_)) => {
                return Err(AssetRegistryError::ImportWriteFenceBusy { path: lock_path });
            }
            Err(TryLockError::Error(source)) => {
                return Err(AssetRegistryError::ImportWriterLeaseAcquire {
                    path: lock_path,
                    source,
                });
            }
        };
        validate_open_lock_identity(&lock_path, lease.file())?;
        reject_pending_marker(layout)?;
        Ok(Self::Writer {
            _lease: lease,
            _process_gate: process_gate,
        })
    }

    pub(super) fn fenced(inner: Arc<ExclusiveFenceInner>) -> Self {
        Self::Fenced { _lease: inner }
    }
}

fn open_lock_file(layout: &StoreLayout) -> Result<File, AssetRegistryError> {
    let path = layout.lock();
    if optional_metadata(&path)?.is_none() {
        // Refuse a foreign store before creating a lock file in it.
        read_head(layout)?;
    }
    open_lock_file_with_hook(&path, || {})
}

fn open_lock_file_with_hook(path: &Path, after_open: impl FnOnce()) -> Result<File, AssetRegistryError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() => {}
        Ok(_) => {
            return Err(AssetRegistryError::Import(format!(
                "project import write fence {} is not a regular file",
                path.display()
            )));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let mut options = OpenOptions::new();
    options.create(true).read(true).write(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options
        .open(path)
        .map_err(|source| AssetRegistryError::ImportWriteFenceOpen {
            path: path.to_path_buf(),
            source,
        })?;
    after_open();
    validate_open_lock_identity(path, &file)?;
    Ok(file)
}

fn validate_open_lock_identity(path: &Path, file: &File) -> Result<(), AssetRegistryError> {
    let opened = file
        .metadata()
        .map_err(|source| AssetRegistryError::ImportWriteFenceOpen {
            path: path.to_path_buf(),
            source,
        })?;
    let named = std::fs::symlink_metadata(path).map_err(|source| AssetRegistryError::ImportWriteFenceOpen {
        path: path.to_path_buf(),
        source,
    })?;
    if !opened.file_type().is_file() || !named.file_type().is_file() {
        return Err(AssetRegistryError::Import(format!(
            "project import write fence {} is not a regular file",
            path.display()
        )));
    }
    if !same_file_identity(file, &opened, path, &named) {
        return Err(AssetRegistryError::Import(format!(
            "project import write fence {} changed while it was opened",
            path.display()
        )));
    }
    Ok(())
}

#[cfg(unix)]
pub fn same_file_identity(_file: &File, opened: &std::fs::Metadata, _path: &Path, named: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;

    opened.dev() == named.dev() && opened.ino() == named.ino()
}

// Stable Rust exposes no file ID in Windows metadata, so this compares
// handles. The path is reopened the way symlink_metadata opens it, without
// following a reparse point.
#[cfg(windows)]
pub fn same_file_identity(file: &File, _opened: &std::fs::Metadata, path: &Path, _named: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;

    let named = OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path);
    let handle = |file: std::io::Result<File>| file.and_then(same_file::Handle::from_file);
    match (handle(file.try_clone()), handle(named)) {
        (Ok(opened), Ok(named)) => opened == named,
        _ => false,
    }
}

#[cfg(not(any(unix, windows)))]
pub fn same_file_identity(_file: &File, _opened: &std::fs::Metadata, _path: &Path, _named: &std::fs::Metadata) -> bool {
    false
}

pub(super) fn reject_pending_marker(layout: &StoreLayout) -> Result<(), AssetRegistryError> {
    let marker = layout.write_fence_marker();
    match std::fs::symlink_metadata(&marker) {
        Ok(metadata) if metadata.file_type().is_file() => {
            Err(AssetRegistryError::ImportRecoveryPending { path: marker })
        }
        Ok(_) => Err(AssetRegistryError::Import(format!(
            "project import write fence marker {} is not a regular file",
            marker.display()
        ))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn ensure_marker(layout: &StoreLayout) -> Result<(), AssetRegistryError> {
    let marker = layout.write_fence_marker();
    match std::fs::symlink_metadata(&marker) {
        Ok(metadata) if metadata.file_type().is_file() => return Ok(()),
        Ok(_) => {
            return Err(AssetRegistryError::Import(format!(
                "project import write fence marker {} is not a regular file",
                marker.display()
            )));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let marker_file = OpenOptions::new().write(true).create_new(true).open(&marker)?;
    marker_file.sync_all()?;
    sync_directory(&layout.live_root)
}

fn marker_exists(layout: &StoreLayout) -> Result<bool, AssetRegistryError> {
    let marker = layout.write_fence_marker();
    match std::fs::symlink_metadata(&marker) {
        Ok(metadata) if metadata.file_type().is_file() => Ok(true),
        Ok(_) => Err(AssetRegistryError::Import(format!(
            "project import write fence marker {} is not a regular file",
            marker.display()
        ))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
#[path = "../tests/project_import_store/fence/mod.rs"]
mod tests;
