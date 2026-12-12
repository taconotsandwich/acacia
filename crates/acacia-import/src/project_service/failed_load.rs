use acacia_asset::{AssetKey, AssetRegistryError};
use acacia_project::manifest::ImportCacheRetry;

use crate::pipeline::current_source_key;
use crate::pipeline::failure::{FailingSource, source_failure};

use super::*;

/// A published import output that failed to load: the asset, the object its
/// bytes came from and what the loader reported.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FailedLoad {
    pub asset_id: AssetId,
    pub object_sha256: Sha256Digest,
    pub message: String,
}

/// What `ProjectImportService::retry_failed_load` did about a failed load.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FailedLoadRetry {
    /// `[assets] import_cache_retry` is `off`, so nothing was cleared.
    Off,
    /// The published import no longer holds that object for the asset, so
    /// the current output is the one to load.
    Changed,
    /// This service already imported the object's source again for an
    /// earlier failure of the same object, so the failure is not a stale
    /// cache entry.
    AlreadyRetried,
    /// The source whose import holds the object was imported again from
    /// source, with the sources that depend on it, and published.
    Reimported { outcomes: Vec<ImportOutcome> },
}

impl ProjectImportService {
    /// Clears the import cache entry behind a published output that failed to
    /// load and imports its source again from source, once per object.
    ///
    /// Until release the engine keeps action identities when compiled data
    /// changes shape, so a published output can hold bytes an older engine
    /// wrote. The import runs in one transaction and publishes only when it
    /// succeeds; its failure carries the load failure as its first attempt.
    /// The objects the import writes count as retried too, so a fresh object
    /// that fails to load is reported rather than imported again.
    pub fn retry_failed_load(&self, failed: &FailedLoad) -> Result<FailedLoadRetry, ImportFailure> {
        let mut transaction = self.begin()?;
        if transaction.cache_retry() == ImportCacheRetry::Off {
            return Ok(FailedLoadRetry::Off);
        }
        let Some(record) = transaction
            .manifest()
            .record_for_output(failed.asset_id)
            .filter(|record| {
                record
                    .outputs
                    .iter()
                    .any(|output| output.asset_id == failed.asset_id && output.object_sha256 == failed.object_sha256)
            })
        else {
            return Ok(FailedLoadRetry::Changed);
        };
        let source = current_source_key(record, transaction.registry());
        let importer_id = record.action.importer().importer_id().to_string();
        let newly_retried = self
            .inner
            .retried_loads
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(failed.object_sha256.clone());
        if !newly_retried {
            return Ok(FailedLoadRetry::AlreadyRetried);
        }
        let failure = self.failed_load_failure(failed, &source, &importer_id);
        let outcomes = transaction.reimport_failed_load(source, failure)?;
        let fresh = outcomes
            .iter()
            .filter(|outcome| outcome.executed)
            .filter_map(|outcome| transaction.manifest().record_for_output(outcome.asset_id))
            .flat_map(|record| record.outputs.iter().map(|output| output.object_sha256.clone()))
            .collect::<Vec<_>>();
        transaction.commit()?;
        self.inner
            .retried_loads
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend(fresh);
        Ok(FailedLoadRetry::Reimported { outcomes })
    }

    fn failed_load_failure(&self, failed: &FailedLoad, source: &AssetKey, importer_id: &str) -> ImportFailure {
        source_failure(
            FailingSource {
                path: &self.inner.project_root.join(source.path_without_scheme()),
                key: Some(source),
                asset_id: Some(failed.asset_id),
                importer_id: Some(importer_id),
            },
            &self.inner.target,
            ImportFailurePhase::Evaluation,
            ImportFailureKind::InvalidOutput,
            AssetRegistryError::Import(format!(
                "published output {} (object {}) failed to load: {}",
                failed.asset_id, failed.object_sha256, failed.message
            )),
        )
    }
}
