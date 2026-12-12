use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportActionIdentity, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportRecord,
};
use acacia_core::AssetId;
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};

use super::ImportPipeline;
use super::failure::action_failure;
use super::resolution::{LocalCurrentImport, PendingImportExecution};

pub(super) struct ImportExecution {
    pub(super) asset_id: AssetId,
    pub(super) importer_id: String,
    pub(super) relative_path: String,
    pub(super) analyze_request: ImportAnalyzeRequest,
    pub(super) analysis: ImportAnalysis,
    pub(super) action: ImportActionIdentity,
    pub(super) previous_record: Option<ImportRecord>,
    pub(super) local_current: bool,
}

impl ImportPipeline {
    pub(super) fn prepare_import_execution(
        &self,
        path: &Path,
        execution: ImportExecution,
        force: bool,
        cleared: bool,
    ) -> Result<PendingImportExecution, ImportFailure> {
        let action = &execution.action;
        let write = self
            .write
            .as_ref()
            .expect("ensure_write installed a project import transaction");
        let local_current = execution.local_current.then(|| {
            let record = execution
                .previous_record
                .clone()
                .expect("a current local action has an import record");
            let object_paths = record
                .outputs
                .iter()
                .map(|output| write.object_path(&output.object_sha256))
                .collect();
            LocalCurrentImport { record, object_paths }
        });
        let savepoint = write.begin_savepoint().map_err(|error| {
            action_failure(
                path,
                &self.target,
                action,
                ImportFailurePhase::Publication,
                ImportFailureKind::StoreRejected,
                error,
            )
        })?;
        let savepoint_output_dir = savepoint.output_dir().to_str().ok_or_else(|| {
            action_failure(
                path,
                &self.target,
                action,
                ImportFailurePhase::Publication,
                ImportFailureKind::StoreRejected,
                AssetRegistryError::Import(format!(
                    "import savepoint path {} is not UTF-8",
                    savepoint.output_dir().display()
                )),
            )
        })?;
        let request = ImportExecuteRequest::new(
            action.clone(),
            execution.analyze_request.source_path(),
            savepoint_output_dir,
            execution.analyze_request.asset_root(),
        )
        .and_then(|request| {
            request.with_dependency_objects(
                action
                    .asset_dependencies()
                    .iter()
                    .filter_map(|dependency| {
                        dependency
                            .object_sha256()
                            .map(|digest| (dependency.asset_id(), write.object_path(digest)))
                    })
                    .collect(),
            )
        })
        .map_err(AssetRegistryError::from)
        .map_err(|error| {
            action_failure(
                path,
                &self.target,
                action,
                ImportFailurePhase::Analysis,
                ImportFailureKind::InvalidAction,
                error,
            )
        })?;

        // A cleared source imports from source: a shared entry is immutable, so
        // fetching it would read the stale content again and storing beside it
        // would be refused.
        let action_cache = if cleared {
            if self.action_cache.is_some() {
                tracing::warn!(
                    target: "acacia::import",
                    source = %execution.relative_path,
                    "importing from source without the shared action cache, because its import cache was cleared"
                );
            }
            None
        } else {
            self.action_cache.clone()
        };
        Ok(PendingImportExecution {
            source_path: path.to_path_buf(),
            execution,
            request,
            savepoint,
            manifest: self.manifest.clone(),
            registry: self.registry.clone(),
            action_cache,
            local_current,
            force: force || cleared,
        })
    }
}
