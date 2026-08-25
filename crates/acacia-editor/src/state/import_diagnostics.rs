use std::collections::BTreeSet;

use acacia_import::{ImportFailure, ImportOutcome};

use super::{AssetEntry, EditorDiagnostic, EditorState};

impl EditorState {
    pub(crate) fn set_asset_import_diagnostic(
        &mut self,
        asset: &AssetEntry,
        failure: &ImportFailure,
    ) {
        self.asset_import_diagnostics.insert(
            asset.id.clone(),
            EditorDiagnostic::asset_import_failure(asset, failure),
        );
    }

    pub(crate) fn clear_asset_import_diagnostics<'a>(
        &mut self,
        asset_ids: impl IntoIterator<Item = &'a str>,
    ) -> bool {
        let before = self.asset_import_diagnostics.len();
        for asset_id in asset_ids {
            self.asset_import_diagnostics.remove(asset_id);
        }
        self.asset_import_diagnostics.len() != before
    }

    pub(crate) fn clear_asset_import_diagnostics_for_outcomes(
        &mut self,
        outcomes: &[ImportOutcome],
    ) -> bool {
        // A pass that only revalidated up-to-date assets changed nothing on
        // disk, so a failure already reported once is still true. Clearing the
        // once-reported keys there would let it re-emit on the next rebuild,
        // which is the retry storm the dedup exists to stop. Only a pass that
        // actually produced work resets them.
        let produced_work = outcomes
            .iter()
            .any(|outcome| !outcome.is_skipped() || outcome.changed_asset_ids().next().is_some());
        if produced_work {
            self.clear_reported_errors();
        }

        let asset_ids = outcomes
            .iter()
            .flat_map(|outcome| {
                std::iter::once(outcome.asset_id)
                    .chain(outcome.artifacts.iter().map(|artifact| artifact.asset_id))
            })
            .map(|asset_id| asset_id.to_string())
            .collect::<BTreeSet<_>>();
        self.clear_asset_import_diagnostics(asset_ids.iter().map(String::as_str))
    }

    pub(crate) fn clear_asset_import_diagnostics_for_paths(
        &mut self,
        source_paths: &[String],
    ) -> bool {
        let asset_ids = self
            .assets
            .iter()
            .filter(|asset| source_paths.iter().any(|path| path == &asset.path))
            .map(|asset| asset.id.clone())
            .collect::<Vec<_>>();
        self.clear_asset_import_diagnostics(asset_ids.iter().map(String::as_str))
    }

    pub(crate) fn prune_asset_import_diagnostics(&mut self) -> bool {
        let asset_ids = self
            .assets
            .iter()
            .map(|asset| asset.id.as_str())
            .collect::<BTreeSet<_>>();
        let before = self.asset_import_diagnostics.len();
        self.asset_import_diagnostics
            .retain(|asset_id, _| asset_ids.contains(asset_id.as_str()));
        self.asset_import_diagnostics.len() != before
    }

    pub(crate) fn clear_all_asset_import_diagnostics(&mut self) {
        self.asset_import_diagnostics.clear();
    }

    pub(crate) fn asset_import_diagnostics(&self) -> impl Iterator<Item = &EditorDiagnostic> {
        self.asset_import_diagnostics.values()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_asset::Sha256Digest;
    use acacia_core::AssetId;
    use acacia_import::{ArtifactChange, ArtifactChangeKind};

    fn outcome(executed: bool, artifact_kinds: &[ArtifactChangeKind]) -> ImportOutcome {
        let asset_id = AssetId::from_uuid(uuid::Uuid::from_u128(0x51));
        ImportOutcome {
            asset_id,
            importer_id: "test".to_string(),
            source_path: "assets/model.gltf".to_string(),
            executed,
            artifacts: artifact_kinds
                .iter()
                .map(|kind| ArtifactChange {
                    kind: *kind,
                    asset_id,
                    subasset: None,
                    type_name: "acacia.mesh".to_string(),
                    output_path: std::path::PathBuf::from("artifacts/model.acacia"),
                    object_sha256: Sha256Digest::from_bytes([0u8; 32]),
                    dependencies: Vec::new(),
                })
                .collect(),
        }
    }

    #[test]
    fn an_executed_import_lets_a_reported_error_report_again() {
        let mut state = EditorState::default();
        state.report_error_once("expansion:lapwing", "Expansion failed.", "node-instance");

        state.clear_asset_import_diagnostics_for_outcomes(&[outcome(true, &[])]);
        state.report_error_once("expansion:lapwing", "Expansion failed.", "node-instance");

        assert_eq!(state.console_entries.len(), 2);
    }

    #[test]
    fn an_import_that_changed_an_artifact_lets_a_reported_error_report_again() {
        let mut state = EditorState::default();
        state.report_error_once("expansion:lapwing", "Expansion failed.", "node-instance");

        state.clear_asset_import_diagnostics_for_outcomes(&[outcome(
            false,
            &[ArtifactChangeKind::Updated],
        )]);
        state.report_error_once("expansion:lapwing", "Expansion failed.", "node-instance");

        assert_eq!(state.console_entries.len(), 2);
    }

    #[test]
    fn a_revalidation_only_pass_keeps_a_reported_error_collapsed() {
        let mut state = EditorState::default();
        state.report_error_once("expansion:lapwing", "Expansion failed.", "node-instance");

        state.clear_asset_import_diagnostics_for_outcomes(&[outcome(
            false,
            &[ArtifactChangeKind::Unchanged],
        )]);
        state.report_error_once("expansion:lapwing", "Expansion failed.", "node-instance");

        assert_eq!(state.console_entries.len(), 1);
    }

    #[test]
    fn an_empty_outcome_list_keeps_a_reported_error_collapsed() {
        let mut state = EditorState::default();
        state.report_error_once("expansion:lapwing", "Expansion failed.", "node-instance");

        state.clear_asset_import_diagnostics_for_outcomes(&[]);
        state.report_error_once("expansion:lapwing", "Expansion failed.", "node-instance");

        assert_eq!(state.console_entries.len(), 1);
    }
}
