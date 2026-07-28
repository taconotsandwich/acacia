use super::*;

pub(crate) struct PendingPackageRefreshRecovery {
    pub(super) refresh: Box<PackageManifestRefresh>,
    pub(super) import_lease: Box<acacia_asset::ProjectImportCommitLease>,
    pub(super) action: PendingRecoveryAction,
    pub(super) last_error: String,
}

pub(super) enum PendingRecoveryAction {
    Rollback { cause: String },
    RetireCommitted,
}

impl std::fmt::Debug for PendingPackageRefreshRecovery {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PendingPackageRefreshRecovery")
            .field("journal_root", &self.refresh.journal_root)
            .field("last_error", &self.last_error)
            .finish_non_exhaustive()
    }
}

impl PendingPackageRefreshRecovery {
    pub(crate) fn message(&self) -> String {
        let operation = match &self.action {
            PendingRecoveryAction::Rollback { cause } => {
                format!("{cause}; package refresh rollback remains pending")
            }
            PendingRecoveryAction::RetireCommitted => {
                if self.refresh.journal_retired {
                    "package refresh committed and its journal retired, but durable write-fence \
                     clearing remains pending"
                        .to_string()
                } else {
                    "package refresh committed, but journal retirement remains pending".to_string()
                }
            }
        };
        format!(
            "{operation} at {}: {}; project import writes remain blocked until recovery succeeds",
            self.refresh.journal_root.display(),
            self.last_error
        )
    }

    pub(crate) fn retry(self) -> Result<(), Self> {
        let Self {
            refresh,
            import_lease,
            action,
            last_error: _,
        } = self;
        match action {
            PendingRecoveryAction::Rollback { cause } => refresh
                .rollback_with_import_lease(cause, *import_lease)
                .map(|_| ()),
            PendingRecoveryAction::RetireCommitted => {
                match refresh.finish_with_import_lease(*import_lease) {
                    Ok(_lease) => Ok(()),
                    Err(pending) => Err(pending),
                }
            }
        }
    }
}
