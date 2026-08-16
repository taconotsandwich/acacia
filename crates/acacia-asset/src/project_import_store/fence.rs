use std::collections::BTreeMap;
use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::thread::{self, ThreadId};

use crate::AssetRegistryError;

use super::layout::{optional_metadata, sync_directory, StoreLayout};
use super::{ProjectImportStore, ProjectImportWrite};

// The non-blocking file lock must reject other processes, but cannot distinguish
// them from threads here, so ordinary in-process writers queue at this gate first.
static WRITE_GATES: LazyLock<Mutex<BTreeMap<PathBuf, Arc<WriteGate>>>> =
    LazyLock::new(|| Mutex::new(BTreeMap::new()));

#[derive(Default)]
struct WriteGate {
    state: Mutex<Option<ThreadId>>,
    released: Condvar,
}

pub(super) struct WriteGateGuard {
    gate: Arc<WriteGate>,
}

pub struct ProjectImportWriteFence {
    inner: Arc<ExclusiveFenceInner>,
    pending: bool,
    recovery_write_blocked: bool,
}

pub(super) struct ExclusiveFenceInner {
    pub(super) layout: StoreLayout,
    _lease: File,
}

pub(super) enum ProjectImportFenceGuard {
    Shared { _lease: File },
    Writer { _lease: File, _gate: WriteGateGuard },
    Fenced { _lease: Arc<ExclusiveFenceInner> },
}

impl ProjectImportWriteFence {
    pub(super) fn acquire(project_root: &Path) -> Result<Self, AssetRegistryError> {
        let layout = StoreLayout::resolve(project_root)?;
        layout.create_root()?;
        let lock_path = layout.lock();
        let lease = open_lock_file(&lock_path)?;
        match lease.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err(AssetRegistryError::ImportWriteFenceBusy { path: lock_path })
            }
            Err(TryLockError::Error(source)) => {
                return Err(AssetRegistryError::ImportWriteFenceAcquire {
                    path: lock_path,
                    source,
                })
            }
        }
        validate_open_lock_identity(&lock_path, &lease)?;
        let pending = marker_exists(&layout)?;
        Ok(Self {
            inner: Arc::new(ExclusiveFenceInner {
                layout,
                _lease: lease,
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
                )))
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
        sync_directory(&self.inner.layout.root)?;
        self.pending = false;
        self.recovery_write_blocked = false;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn clear_after_removal_fault(&mut self) -> Result<(), AssetRegistryError> {
        self.clear_inner(true)
    }
}

impl WriteGateGuard {
    fn acquire(layout: &StoreLayout) -> Result<Self, AssetRegistryError> {
        let gate = {
            let mut gates = WRITE_GATES
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            Arc::clone(
                gates
                    .entry(layout.root.clone())
                    .or_insert_with(|| Arc::new(WriteGate::default())),
            )
        };
        let current = thread::current().id();
        let mut owner = gate
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        loop {
            if owner.is_none() {
                *owner = Some(current);
                drop(owner);
                return Ok(Self { gate });
            }
            if owner.as_ref() == Some(&current) {
                return Err(AssetRegistryError::ImportWriteFenceBusy {
                    path: layout.lock(),
                });
            }
            owner = gate
                .released
                .wait(owner)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
    }
}

impl Drop for WriteGateGuard {
    fn drop(&mut self) {
        let mut owner = self
            .gate
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *owner = None;
        drop(owner);
        self.gate.released.notify_one();
    }
}

impl ProjectImportFenceGuard {
    pub(super) fn acquire_shared(layout: &StoreLayout) -> Result<Option<Self>, AssetRegistryError> {
        if optional_metadata(&layout.root)?.is_none() {
            return Ok(None);
        }
        let lock_path = layout.lock();
        let lease = open_lock_file(&lock_path)?;
        match lease.try_lock_shared() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err(AssetRegistryError::ImportWriteFenceBusy { path: lock_path })
            }
            Err(TryLockError::Error(source)) => {
                return Err(AssetRegistryError::ImportWriteFenceAcquire {
                    path: lock_path,
                    source,
                })
            }
        }
        validate_open_lock_identity(&lock_path, &lease)?;
        let marker = layout.write_fence_marker();
        match std::fs::symlink_metadata(&marker) {
            Ok(metadata) if metadata.file_type().is_file() => {
                return Err(AssetRegistryError::ImportRecoveryPending { path: marker })
            }
            Ok(_) => {
                return Err(AssetRegistryError::Import(format!(
                    "project import write fence marker {} is not a regular file",
                    marker.display()
                )))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        Ok(Some(Self::Shared { _lease: lease }))
    }

    pub(super) fn acquire_writer(layout: &StoreLayout) -> Result<Self, AssetRegistryError> {
        let gate = WriteGateGuard::acquire(layout)?;
        let lock_path = layout.lock();
        let lease = open_lock_file(&lock_path)?;
        match lease.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err(AssetRegistryError::ImportWriteFenceBusy { path: lock_path })
            }
            Err(TryLockError::Error(source)) => {
                return Err(AssetRegistryError::ImportWriterLeaseAcquire {
                    path: lock_path,
                    source,
                })
            }
        }
        validate_open_lock_identity(&lock_path, &lease)?;
        reject_pending_marker(layout)?;
        Ok(Self::Writer {
            _lease: lease,
            _gate: gate,
        })
    }

    pub(super) fn fenced(inner: Arc<ExclusiveFenceInner>) -> Self {
        Self::Fenced { _lease: inner }
    }
}

fn open_lock_file(path: &Path) -> Result<File, AssetRegistryError> {
    open_lock_file_with_hook(path, || {})
}

fn open_lock_file_with_hook(
    path: &Path,
    after_open: impl FnOnce(),
) -> Result<File, AssetRegistryError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() => {}
        Ok(_) => {
            return Err(AssetRegistryError::Import(format!(
                "project import write fence {} is not a regular file",
                path.display()
            )))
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
    let named = std::fs::symlink_metadata(path).map_err(|source| {
        AssetRegistryError::ImportWriteFenceOpen {
            path: path.to_path_buf(),
            source,
        }
    })?;
    if !opened.file_type().is_file() || !named.file_type().is_file() {
        return Err(AssetRegistryError::Import(format!(
            "project import write fence {} is not a regular file",
            path.display()
        )));
    }
    if !same_file_identity(&opened, &named) {
        return Err(AssetRegistryError::Import(format!(
            "project import write fence {} changed while it was opened",
            path.display()
        )));
    }
    Ok(())
}

#[cfg(unix)]
fn same_file_identity(opened: &std::fs::Metadata, named: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;

    opened.dev() == named.dev() && opened.ino() == named.ino()
}

#[cfg(windows)]
fn same_file_identity(opened: &std::fs::Metadata, named: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;

    match (
        opened.volume_serial_number(),
        opened.file_index(),
        named.volume_serial_number(),
        named.file_index(),
    ) {
        (Some(opened_volume), Some(opened_index), Some(named_volume), Some(named_index)) => {
            opened_volume == named_volume && opened_index == named_index
        }
        _ => false,
    }
}

#[cfg(not(any(unix, windows)))]
fn same_file_identity(_opened: &std::fs::Metadata, _named: &std::fs::Metadata) -> bool {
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
            )))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let marker_file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&marker)?;
    marker_file.sync_all()?;
    sync_directory(&layout.root)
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
mod tests {
    use super::*;

    #[test]
    fn lock_path_replacement_after_open_fails_identity_validation() {
        let directory = tempfile::tempdir().expect("lock directory");
        let lock = directory.path().join(".writer.lock");
        let opened_name = directory.path().join("opened-lock");
        let replacement = directory.path().join("replacement-lock");
        std::fs::write(&lock, b"opened").expect("write opened lock");
        std::fs::write(&replacement, b"replacement").expect("write replacement lock");

        let error = open_lock_file_with_hook(&lock, || {
            std::fs::rename(&lock, &opened_name).expect("retain opened inode");
            std::fs::rename(&replacement, &lock).expect("replace lock pathname");
        })
        .expect_err("different pathname inode must fail closed");

        assert!(error.to_string().contains("changed while it was opened"));
        assert_eq!(
            std::fs::read(&opened_name).expect("opened inode bytes"),
            b"opened"
        );
        assert_eq!(
            std::fs::read(&lock).expect("replacement bytes"),
            b"replacement"
        );
    }
}
