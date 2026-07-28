use super::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PackageRefreshRecoveryOutcome {
    None,
    RolledBack,
    CommittedRestored,
}

pub(crate) fn recover_interrupted_package_refresh(
    project_root: &Path,
) -> Result<PackageRefreshRecoveryOutcome, String> {
    let project_root = canonical_project_root(project_root)?;
    package_cache_root(&project_root)?;
    let mut write_fence = ProjectImportStore::acquire_write_fence(&project_root)
        .map_err(|error| format!("failed to acquire project import write fence: {error}"))?;
    let outcome = recover_pending_locked(&project_root, &mut write_fence, RecoveryFault::None)?;
    write_fence
        .clear()
        .map_err(|error| format!("failed to clear project import write fence: {error}"))?;
    Ok(outcome)
}

#[cfg(test)]
pub(super) fn recover_interrupted_with_fault(
    project_root: &Path,
    fault: RecoveryFault,
) -> Result<PackageRefreshRecoveryOutcome, String> {
    let project_root = canonical_project_root(project_root)?;
    package_cache_root(&project_root)?;
    let mut write_fence = ProjectImportStore::acquire_write_fence(&project_root)
        .map_err(|error| format!("failed to acquire project import write fence: {error}"))?;
    let outcome = recover_pending_locked(&project_root, &mut write_fence, fault)?;
    write_fence
        .clear()
        .map_err(|error| format!("failed to clear project import write fence: {error}"))?;
    Ok(outcome)
}

pub(super) fn recover_pending_locked(
    project_root: &Path,
    write_fence: &mut ProjectImportWriteFence,
    fault: RecoveryFault,
) -> Result<PackageRefreshRecoveryOutcome, String> {
    package_cache_root(project_root)?;
    let journal_root = project_root.join(JOURNAL_DIRECTORY);
    let staging_root = project_root.join(STAGING_DIRECTORY);
    if entry_exists(&journal_root)? || entry_exists(&staging_root)? {
        write_fence.mark_pending().map_err(|error| {
            format!("failed to publish project import recovery marker: {error}")
        })?;
    }
    cleanup_retired_directories(project_root)?;
    if entry_exists(&staging_root)? {
        remove_incomplete_directory(&staging_root, "remove incomplete package refresh journal")?;
    }
    if !entry_exists(&journal_root)? {
        if write_fence.recovery_pending() {
            write_fence.authorize_pending_recovery().map_err(|error| {
                format!("failed to authorize marker-only package recovery: {error}")
            })?;
        }
        return Ok(PackageRefreshRecoveryOutcome::None);
    }
    require_directory(&journal_root)?;
    let original_manifest = read_file(
        &journal_root.join(ORIGINAL_MANIFEST_FILE),
        "read original package refresh manifest",
    )?;
    let candidate_manifest = read_file(
        &journal_root.join(CANDIDATE_MANIFEST_FILE),
        "read candidate package refresh manifest",
    )?;
    let original_head = read_head(&journal_root.join(ORIGINAL_HEAD_FILE))?;
    let manifest_path = project_root.join("acacia.toml");
    let committed_path = journal_root.join(COMMITTED_FILE);
    if entry_exists(&committed_path)? {
        require_file_bytes(
            &committed_path,
            COMMITTED_BYTES,
            "package refresh commit marker is malformed",
        )?;
        let candidate_head = read_head(&journal_root.join(CANDIDATE_HEAD_FILE))?;
        require_file_bytes(
            &manifest_path,
            &candidate_manifest,
            "committed package refresh manifest no longer matches its journal",
        )?;
        if let Some(candidate_head) = candidate_head.as_ref() {
            write_fence
                .open_generation(candidate_head)
                .map_err(|error| {
                    format!("failed to validate committed project import generation: {error}")
                })?;
        }
        write_fence
            .authorize_pending_recovery()
            .map_err(|error| format!("failed to authorize committed package recovery: {error}"))?;
        let import_write = write_fence
            .begin_write()
            .map_err(|error| format!("failed to lease project import store: {error}"))?;
        let current_head = import_write.base_generation_sha256().cloned();
        let import_lease = import_write.into_commit_lease();
        let import_lease = if current_head == candidate_head {
            import_lease
        } else if current_head == original_head {
            match import_lease.restore_head_for_recovery_retaining_lease(candidate_head.as_ref()) {
                Ok((_store, lease)) => lease,
                Err(failure) => {
                    let (error, _lease) = failure.into_error_and_lease();
                    return Err(format!(
                        "failed to restore committed project import HEAD: {error}"
                    ));
                }
            }
        } else {
            return Err(format!(
                "project import HEAD changed after a committed package refresh: \
                 original {}, candidate {}, current {}",
                display_head(original_head.as_ref()),
                display_head(candidate_head.as_ref()),
                display_head(current_head.as_ref())
            ));
        };
        let retired = retire_directory(&journal_root);
        drop(import_lease);
        retired?;
        return Ok(PackageRefreshRecoveryOutcome::CommittedRestored);
    }
    recover_uncommitted(
        project_root,
        write_fence,
        fault,
        &journal_root,
        &original_manifest,
        &candidate_manifest,
        original_head,
    )
}

fn recover_uncommitted(
    project_root: &Path,
    write_fence: &mut ProjectImportWriteFence,
    fault: RecoveryFault,
    journal_root: &Path,
    original_manifest: &[u8],
    candidate_manifest: &[u8],
    original_head: Option<Sha256Digest>,
) -> Result<PackageRefreshRecoveryOutcome, String> {
    let manifest_path = project_root.join("acacia.toml");
    let current_manifest = read_file(&manifest_path, "read package refresh manifest")?;
    if current_manifest != original_manifest && current_manifest != candidate_manifest {
        return Err(format!(
            "project manifest {} was edited outside the pending package refresh",
            manifest_path.display()
        ));
    }
    write_fence
        .authorize_pending_recovery()
        .map_err(|error| format!("failed to authorize uncommitted package recovery: {error}"))?;
    let import_write = write_fence
        .begin_write()
        .map_err(|error| format!("failed to lease project import store: {error}"))?;
    let current_head = import_write.base_generation_sha256().cloned();
    let candidate_head_path = journal_root.join(CANDIDATE_HEAD_FILE);
    let candidate_head = if entry_exists(&candidate_head_path)? {
        Some(read_head(&candidate_head_path)?)
    } else {
        None
    };
    let head_is_original = current_head == original_head;
    let head_is_candidate = candidate_head.as_ref() == Some(&current_head);
    if !head_is_original
        && candidate_head.is_some()
        && !head_is_candidate
        && current_manifest != original_manifest
    {
        return Err(format!(
            "project import HEAD changed outside the pending package refresh: \
             original {}, candidate {}, current {}",
            display_head(original_head.as_ref()),
            candidate_head
                .as_ref()
                .map_or("unknown", |head| display_head(head.as_ref())),
            display_head(current_head.as_ref())
        ));
    }
    if fault == RecoveryFault::RestoreHead {
        return Err("injected failure while restoring project import HEAD".to_string());
    }
    let import_lease = import_write.into_commit_lease();
    let import_lease = if !head_is_original && head_is_candidate {
        match import_lease.restore_head_for_recovery_retaining_lease(original_head.as_ref()) {
            Ok((_store, lease)) => lease,
            Err(failure) => {
                let (error, _lease) = failure.into_error_and_lease();
                return Err(format!("failed to restore project import HEAD: {error}"));
            }
        }
    } else {
        import_lease
    };
    if fault == RecoveryFault::RestoreManifest {
        return Err("injected failure while restoring project manifest".to_string());
    }
    write_project_file_atomically(&manifest_path, original_manifest)
        .map_err(|error| format!("failed to restore project manifest: {error}"))?;
    let retired = retire_directory(journal_root);
    drop(import_lease);
    retired?;
    Ok(PackageRefreshRecoveryOutcome::RolledBack)
}
