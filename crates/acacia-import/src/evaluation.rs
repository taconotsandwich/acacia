use acacia_asset::{
    AssetRegistryError, ImportActionIdentity, ImportAnalyzeRequest, ImportManifest, ImportRecord,
};
use acacia_core::AssetId;
use acacia_import_protocol::{ImportFailure, ImportFailureKind, ImportFailurePhase};

use crate::pipeline::failure::{action_failure, source_materialization_failure};
use crate::ImporterRegistry;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImportEvaluationStatus {
    Current,
    Required,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImportEvaluation {
    status: ImportEvaluationStatus,
    action: ImportActionIdentity,
}

impl ImportEvaluation {
    pub fn status(&self) -> ImportEvaluationStatus {
        self.status
    }

    pub fn is_current(&self) -> bool {
        self.status == ImportEvaluationStatus::Current
    }

    pub fn action(&self) -> &ImportActionIdentity {
        &self.action
    }

    pub fn into_action(self) -> ImportActionIdentity {
        self.action
    }
}

impl ImporterRegistry {
    pub fn evaluate_action(
        &self,
        importer_id: &str,
        request: &ImportAnalyzeRequest,
        manifest: &ImportManifest,
        validate_outputs: impl FnOnce(&ImportRecord) -> Result<bool, AssetRegistryError>,
    ) -> Result<ImportEvaluation, ImportFailure> {
        let source_path = std::path::Path::new(request.source_path());
        let action = self
            .materialize_action(importer_id, request, manifest)
            .map_err(|failure| {
                source_materialization_failure(
                    source_path,
                    request.target(),
                    request.source_key(),
                    request.asset_id(),
                    importer_id,
                    failure,
                )
            })?;
        let status = match manifest.get(action.primary().source_key()) {
            Some(record)
                if record.action == action
                    && primary_output_matches(record, request.asset_id())
                    && validate_outputs(record).map_err(|error| {
                        action_failure(
                            source_path,
                            request.target(),
                            &action,
                            ImportFailurePhase::Evaluation,
                            ImportFailureKind::StoreRejected,
                            error,
                        )
                    })? =>
            {
                ImportEvaluationStatus::Current
            }
            _ => ImportEvaluationStatus::Required,
        };
        Ok(ImportEvaluation { status, action })
    }
}

fn primary_output_matches(record: &ImportRecord, primary_asset_id: AssetId) -> bool {
    let mut primary_outputs = record
        .outputs
        .iter()
        .filter(|output| output.subasset.is_none());
    let primary = primary_outputs.next();
    primary_outputs.next().is_none()
        && primary.is_some_and(|output| output.asset_id == primary_asset_id)
}
