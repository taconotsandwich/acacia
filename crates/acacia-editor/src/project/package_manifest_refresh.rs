use std::path::{Path, PathBuf};

use acacia_asset::{ProjectImportStore, ProjectImportWrite, ProjectImportWriteFence, Sha256Digest};

use super::write_project_file_atomically;

#[path = "package_manifest_refresh/journal_io.rs"]
mod journal_io;
use journal_io::*;
#[path = "package_manifest_refresh/pending_recovery.rs"]
mod pending_recovery;
pub(crate) use pending_recovery::PendingPackageRefreshRecovery;
use pending_recovery::PendingRecoveryAction;
#[path = "package_manifest_refresh/recovery.rs"]
mod recovery;
#[cfg(test)]
use recovery::recover_interrupted_with_fault;
use recovery::recover_pending_locked;
pub(crate) use recovery::{PackageRefreshRecoveryOutcome, recover_interrupted_package_refresh};

const JOURNAL_DIRECTORY_NAME: &str = "package-refresh";
const STAGING_DIRECTORY_NAME: &str = "package-refresh.staging";
const RETIRED_PREFIX: &str = "package-refresh.retired.";
const ORIGINAL_MANIFEST_FILE: &str = "original-acacia.toml";
const CANDIDATE_MANIFEST_FILE: &str = "candidate-acacia.toml";
const ORIGINAL_HEAD_FILE: &str = "original-head";
const CANDIDATE_HEAD_FILE: &str = "candidate-head";
const COMMITTED_FILE: &str = "COMMITTED";
const COMMITTED_STAGING_FILE: &str = "COMMITTED.staging";
const COMMITTED_BYTES: &[u8] = b"package-refresh-committed\n";
const ABSENT_HEAD: &str = "none\n";

/// The journal directory a refresh commits through, under the project's build
/// cache: it is machine-local state a rebuild can discard, not project payload.
fn journal_directory(project_root: &Path) -> PathBuf {
    acacia_paths::project_cache_dir(project_root).join(JOURNAL_DIRECTORY_NAME)
}

/// Where a refresh assembles the journal before renaming it into place, so an
/// interrupted `begin` never leaves a half-written journal behind.
fn staging_directory(project_root: &Path) -> PathBuf {
    acacia_paths::project_cache_dir(project_root).join(STAGING_DIRECTORY_NAME)
}

pub(crate) struct PackageManifestRefresh {
    project_root: PathBuf,
    journal_root: PathBuf,
    original_manifest: Vec<u8>,
    candidate_manifest: Vec<u8>,
    original_head: Option<Sha256Digest>,
    write_fence: ProjectImportWriteFence,
    journal_retired: bool,
}

impl PackageManifestRefresh {
    pub(crate) fn begin(
        project_root: &Path,
        transform: impl FnOnce(&[u8]) -> Result<Vec<u8>, String>,
    ) -> Result<Self, String> {
        Self::begin_impl(project_root, transform, BeginFault::None)
    }

    fn begin_impl(
        project_root: &Path,
        transform: impl FnOnce(&[u8]) -> Result<Vec<u8>, String>,
        fault: BeginFault,
    ) -> Result<Self, String> {
        #[cfg(not(test))]
        let _ = fault;
        let project_root = canonical_project_root(project_root)?;
        package_cache_root(&project_root)?;
        let mut write_fence = ProjectImportStore::acquire_write_fence(&project_root)
            .map_err(|error| format!("failed to acquire project import write fence: {error}"))?;
        let _ = recover_pending_locked(&project_root, &mut write_fence, RecoveryFault::None)?;
        let journal_root = journal_directory(&project_root);
        let staging_root = staging_directory(&project_root);
        let prepared = (|| {
            let manifest_path = project_root.join("acacia.toml");
            let original_manifest = read_file(&manifest_path, "read current project manifest")?;
            let candidate_manifest = transform(&original_manifest)?;
            let original_head = write_fence
                .open()
                .map_err(|error| format!("failed to open project import store: {error}"))?
                .generation_sha256()
                .cloned();
            if entry_exists(&staging_root)? {
                remove_incomplete_directory(
                    &staging_root,
                    "remove incomplete package refresh journal",
                )?;
            }
            ensure_package_cache_root(&project_root)?;
            Ok::<_, String>((original_manifest, candidate_manifest, original_head))
        })();
        let (original_manifest, candidate_manifest, original_head) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                return Err(clear_pre_wal_failure(
                    &mut write_fence,
                    &journal_root,
                    &staging_root,
                    error,
                ));
            }
        };
        if let Err(error) = write_fence.mark_pending() {
            return Err(clear_pre_wal_failure(
                &mut write_fence,
                &journal_root,
                &staging_root,
                format!("failed to publish project import write fence marker: {error}"),
            ));
        }
        let staged = (|| {
            std::fs::create_dir(&staging_root).map_err(|error| {
                format!(
                    "failed to create package refresh journal {}: {error}",
                    staging_root.display()
                )
            })?;
            write_new_synced(
                &staging_root.join(ORIGINAL_MANIFEST_FILE),
                &original_manifest,
            )?;
            sync_directory(&staging_root)?;
            #[cfg(test)]
            if fault == BeginFault::AfterOriginalManifestStaged {
                return Err(
                    "injected failure after staging the original package manifest".to_string(),
                );
            }
            write_new_synced(
                &staging_root.join(CANDIDATE_MANIFEST_FILE),
                &candidate_manifest,
            )?;
            write_new_synced(
                &staging_root.join(ORIGINAL_HEAD_FILE),
                head_bytes(original_head.as_ref()).as_bytes(),
            )?;
            sync_directory(&staging_root)?;
            acacia_asset::durable_fs::rename(&staging_root, &journal_root).map_err(|error| {
                format!(
                    "failed to publish package refresh journal {}: {error}",
                    journal_root.display()
                )
            })?;
            Ok(())
        })();
        if let Err(error) = staged {
            return Err(clear_pre_wal_failure(
                &mut write_fence,
                &journal_root,
                &staging_root,
                error,
            ));
        }
        Ok(Self {
            project_root,
            journal_root,
            original_manifest,
            candidate_manifest,
            original_head,
            write_fence,
            journal_retired: false,
        })
    }

    #[cfg(test)]
    fn begin_with_partial_staging_fault(
        project_root: &Path,
        transform: impl FnOnce(&[u8]) -> Result<Vec<u8>, String>,
    ) -> Result<Self, String> {
        Self::begin_impl(
            project_root,
            transform,
            BeginFault::AfterOriginalManifestStaged,
        )
    }

    pub(crate) fn begin_import_write(&self) -> Result<ProjectImportWrite, String> {
        self.write_fence
            .begin_write()
            .map_err(|error| format!("failed to begin fenced project import write: {error}"))
    }

    pub(crate) fn publish_candidate(&self) -> Result<(), String> {
        let manifest_path = self.project_root.join("acacia.toml");
        require_file_bytes(
            &manifest_path,
            &self.original_manifest,
            "project manifest changed before package refresh publication",
        )?;
        write_project_file_atomically(&manifest_path, &self.candidate_manifest)
            .map_err(|error| format!("failed to publish candidate project manifest: {error}"))
    }

    pub(crate) fn require_import_base(
        &self,
        base_generation_sha256: Option<&Sha256Digest>,
    ) -> Result<(), String> {
        if self.original_head.as_ref() == base_generation_sha256 {
            Ok(())
        } else {
            Err(format!(
                "project import HEAD changed before package refresh preparation: \
                 expected {}, found {}",
                display_head(self.original_head.as_ref()),
                display_head(base_generation_sha256)
            ))
        }
    }

    pub(crate) fn record_candidate_head(
        &self,
        candidate_head: Option<&Sha256Digest>,
    ) -> Result<(), String> {
        let manifest_path = self.project_root.join("acacia.toml");
        require_file_bytes(
            &manifest_path,
            &self.candidate_manifest,
            "project manifest changed before package refresh persistence",
        )?;
        require_current_head(&self.write_fence, self.original_head.as_ref())?;
        self.record_candidate_head_file(candidate_head)
    }

    pub(crate) fn mark_committed(
        &self,
        candidate_head: Option<&Sha256Digest>,
    ) -> Result<Option<String>, String> {
        self.mark_committed_impl(candidate_head, MarkFault::None)
    }

    pub(crate) fn rollback_manifest_only(
        mut self,
        cause: impl Into<String>,
    ) -> Result<String, String> {
        let cause = cause.into();
        match restore_manifest_and_retire(
            &self.project_root,
            &self.original_manifest,
            &self.candidate_manifest,
            &self.journal_root,
        ) {
            Ok(()) => {
                self.journal_retired = true;
                self.clear_write_fence().map(|()| cause)
            }
            Err(recovery) => Err(format!(
                "{cause}; package refresh recovery is required at {}: {recovery}",
                self.journal_root.display()
            )),
        }
    }

    pub(crate) fn rollback_with_import_lease(
        self,
        cause: impl Into<String>,
        import_lease: acacia_asset::ProjectImportCommitLease,
    ) -> Result<String, PendingPackageRefreshRecovery> {
        self.rollback_with_import_lease_impl(cause.into(), import_lease, RollbackFault::None)
    }

    fn rollback_with_import_lease_impl(
        mut self,
        cause: String,
        import_lease: acacia_asset::ProjectImportCommitLease,
        fault: RollbackFault,
    ) -> Result<String, PendingPackageRefreshRecovery> {
        #[cfg(not(test))]
        let _ = fault;
        match self.try_rollback(import_lease, fault) {
            Ok(()) => Ok(cause),
            Err((last_error, import_lease)) => Err(PendingPackageRefreshRecovery {
                refresh: Box::new(self),
                import_lease,
                action: PendingRecoveryAction::Rollback { cause },
                last_error,
            }),
        }
    }

    pub(crate) fn finish_with_import_lease(
        self,
        import_lease: acacia_asset::ProjectImportCommitLease,
    ) -> Result<acacia_asset::ProjectImportCommitLease, PendingPackageRefreshRecovery> {
        self.finish_with_import_lease_impl(import_lease, FinishFault::None)
    }

    fn finish_with_import_lease_impl(
        mut self,
        import_lease: acacia_asset::ProjectImportCommitLease,
        fault: FinishFault,
    ) -> Result<acacia_asset::ProjectImportCommitLease, PendingPackageRefreshRecovery> {
        #[cfg(not(test))]
        let _ = fault;
        #[cfg(test)]
        if fault == FinishFault::BeforeRetirement {
            return Err(PendingPackageRefreshRecovery {
                refresh: Box::new(self),
                import_lease: Box::new(import_lease),
                action: PendingRecoveryAction::RetireCommitted,
                last_error: "injected failure before package refresh journal retirement"
                    .to_string(),
            });
        }
        if !self.journal_retired {
            match retire_directory(&self.journal_root) {
                Ok(()) => self.journal_retired = true,
                Err(last_error) => {
                    return Err(PendingPackageRefreshRecovery {
                        refresh: Box::new(self),
                        import_lease: Box::new(import_lease),
                        action: PendingRecoveryAction::RetireCommitted,
                        last_error,
                    });
                }
            }
        }
        match self.clear_write_fence() {
            Ok(()) => Ok(import_lease),
            Err(last_error) => Err(PendingPackageRefreshRecovery {
                refresh: Box::new(self),
                import_lease: Box::new(import_lease),
                action: PendingRecoveryAction::RetireCommitted,
                last_error,
            }),
        }
    }

    #[cfg(test)]
    pub(crate) fn finish_with_import_lease_before_retirement_fault(
        self,
        import_lease: acacia_asset::ProjectImportCommitLease,
    ) -> Result<acacia_asset::ProjectImportCommitLease, PendingPackageRefreshRecovery> {
        self.finish_with_import_lease_impl(import_lease, FinishFault::BeforeRetirement)
    }

    fn try_rollback(
        &mut self,
        import_lease: acacia_asset::ProjectImportCommitLease,
        fault: RollbackFault,
    ) -> Result<(), (String, Box<acacia_asset::ProjectImportCommitLease>)> {
        #[cfg(not(test))]
        let _ = fault;
        if self.journal_retired {
            return match self.clear_write_fence() {
                Ok(()) => {
                    drop(import_lease);
                    Ok(())
                }
                Err(error) => Err((error, Box::new(import_lease))),
            };
        }
        if let Err(error) = require_manifest_owned(
            &self.project_root.join("acacia.toml"),
            &self.original_manifest,
            &self.candidate_manifest,
        ) {
            return Err((error, Box::new(import_lease)));
        }
        let current_head = match self.write_fence.open() {
            Ok(store) => store.generation_sha256().cloned(),
            Err(error) => {
                return Err((
                    format!("failed to inspect project import HEAD: {error}"),
                    Box::new(import_lease),
                ));
            }
        };
        if current_head != self.original_head {
            if let Err(error) = self.record_candidate_head_file(current_head.as_ref()) {
                return Err((error, Box::new(import_lease)));
            }
        }
        let import_lease = match import_lease
            .rollback_published_generation_retaining_lease(self.original_head.as_ref())
        {
            Ok((_store, lease)) => lease,
            Err(failure) => {
                let (error, lease) = failure.into_error_and_lease();
                return Err((
                    format!("failed to roll back project import generation: {error}"),
                    Box::new(lease),
                ));
            }
        };
        #[cfg(test)]
        if fault == RollbackFault::AfterHeadRestore {
            return Err((
                "injected failure after package refresh HEAD restore".to_string(),
                Box::new(import_lease),
            ));
        }
        if let Err(error) = write_project_file_atomically(
            &self.project_root.join("acacia.toml"),
            &self.original_manifest,
        ) {
            return Err((
                format!("failed to restore project manifest: {error}"),
                Box::new(import_lease),
            ));
        }
        if let Err(error) = retire_directory(&self.journal_root) {
            return Err((error, Box::new(import_lease)));
        }
        self.journal_retired = true;
        if let Err(error) = self.clear_write_fence() {
            return Err((error, Box::new(import_lease)));
        }
        drop(import_lease);
        Ok(())
    }

    fn clear_write_fence(&mut self) -> Result<(), String> {
        self.write_fence
            .clear()
            .map_err(|error| format!("failed to clear project import write fence: {error}"))
    }

    #[cfg(test)]
    fn rollback_with_import_lease_after_head_fault(
        self,
        cause: impl Into<String>,
        import_lease: acacia_asset::ProjectImportCommitLease,
    ) -> Result<String, PendingPackageRefreshRecovery> {
        self.rollback_with_import_lease_impl(
            cause.into(),
            import_lease,
            RollbackFault::AfterHeadRestore,
        )
    }

    fn mark_committed_impl(
        &self,
        candidate_head: Option<&Sha256Digest>,
        fault: MarkFault,
    ) -> Result<Option<String>, String> {
        #[cfg(not(test))]
        let _ = fault;
        let manifest_path = self.project_root.join("acacia.toml");
        require_file_bytes(
            &manifest_path,
            &self.candidate_manifest,
            "project manifest changed before package refresh commit",
        )?;
        let current_head = self
            .write_fence
            .open()
            .map_err(|error| format!("failed to verify candidate project import HEAD: {error}"))?
            .generation_sha256()
            .cloned();
        if current_head.as_ref() != candidate_head {
            return Err(format!(
                "candidate project import HEAD changed before package refresh commit: \
                 expected {}, found {}",
                display_head(candidate_head),
                display_head(current_head.as_ref())
            ));
        }
        self.record_candidate_head_file(candidate_head)?;
        #[cfg(test)]
        if fault == MarkFault::BeforeMarker {
            return Err("injected failure before package refresh commit marker".to_string());
        }
        let staging = self.journal_root.join(COMMITTED_STAGING_FILE);
        let committed = self.journal_root.join(COMMITTED_FILE);
        write_new_synced(&staging, COMMITTED_BYTES)?;
        acacia_asset::durable_fs::replace(&staging, &committed).map_err(|error| {
            format!(
                "failed to publish package refresh commit marker {}: {error}",
                committed.display()
            )
        })?;
        #[cfg(test)]
        if fault == MarkFault::AfterMarkerBeforeSync {
            return Ok(Some(
                "injected package refresh commit marker directory sync failure".to_string(),
            ));
        }
        Ok(sync_directory(&self.journal_root).err().map(|error| {
            format!(
                "package refresh commit marker is visible but its directory sync failed: {error}"
            )
        }))
    }

    fn record_candidate_head_file(
        &self,
        candidate_head: Option<&Sha256Digest>,
    ) -> Result<(), String> {
        let path = self.journal_root.join(CANDIDATE_HEAD_FILE);
        if entry_exists(&path)? {
            let recorded = read_head(&path)?;
            if recorded.as_ref() == candidate_head {
                return Ok(());
            }
            return Err(format!(
                "candidate project import HEAD changed after package refresh preparation: \
                 expected {}, found {}",
                display_head(recorded.as_ref()),
                display_head(candidate_head)
            ));
        }
        write_new_synced(&path, head_bytes(candidate_head).as_bytes())?;
        sync_directory(&self.journal_root)
    }

    #[cfg(test)]
    pub(crate) fn mark_committed_with_fault(
        &self,
        candidate_head: Option<&Sha256Digest>,
    ) -> Result<Option<String>, String> {
        self.mark_committed_impl(candidate_head, MarkFault::BeforeMarker)
    }

    #[cfg(test)]
    pub(crate) fn mark_committed_with_sync_fault(
        &self,
        candidate_head: Option<&Sha256Digest>,
    ) -> Result<Option<String>, String> {
        self.mark_committed_impl(candidate_head, MarkFault::AfterMarkerBeforeSync)
    }
}

fn require_current_head(
    write_fence: &ProjectImportWriteFence,
    expected: Option<&Sha256Digest>,
) -> Result<(), String> {
    let current = write_fence
        .open()
        .map_err(|error| format!("failed to open project import store: {error}"))?
        .generation_sha256()
        .cloned();
    if current.as_ref() == expected {
        Ok(())
    } else {
        Err(format!(
            "committed project import HEAD no longer matches its journal: expected {}, found {}",
            display_head(expected),
            display_head(current.as_ref())
        ))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RecoveryFault {
    None,
    RestoreHead,
    RestoreManifest,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BeginFault {
    None,
    #[cfg(test)]
    AfterOriginalManifestStaged,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RollbackFault {
    None,
    #[cfg(test)]
    AfterHeadRestore,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FinishFault {
    None,
    #[cfg(test)]
    BeforeRetirement,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum MarkFault {
    None,
    #[cfg(test)]
    BeforeMarker,
    #[cfg(test)]
    AfterMarkerBeforeSync,
}

#[cfg(test)]
#[path = "../tests/project/package_manifest_refresh/fence_recovery_tests/mod.rs"]
mod fence_recovery_tests;
#[cfg(test)]
#[path = "../tests/project/package_manifest_refresh/pre_wal_tests/mod.rs"]
mod pre_wal_tests;
#[cfg(test)]
#[path = "../tests/project/package_manifest_refresh/process_tests/mod.rs"]
mod process_tests;
#[cfg(test)]
#[path = "../tests/project/package_manifest_refresh/mod.rs"]
mod tests;
