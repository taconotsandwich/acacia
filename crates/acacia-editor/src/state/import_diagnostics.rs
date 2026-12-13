use std::collections::{BTreeSet, HashMap, HashSet};

use acacia_asset::ImportManifest;
use acacia_import::{CompiledAssetDiagnostic, ImportFailure, ImportOutcome};

use super::{AssetEntry, ConsoleEntry, EditorDiagnostic, EditorState};

impl EditorState {
    pub(crate) fn set_asset_import_diagnostic(&mut self, asset: &AssetEntry, failure: &ImportFailure) {
        self.asset_import_diagnostics
            .insert(asset.id.clone(), EditorDiagnostic::asset_import_failure(asset, failure));
    }

    pub(crate) fn set_compiled_asset_diagnostic(
        &mut self,
        asset: &AssetEntry,
        diagnostic: &CompiledAssetDiagnostic,
    ) -> bool {
        let next = EditorDiagnostic::compiled_asset_failure(asset, diagnostic);
        if self.asset_import_diagnostics.get(&asset.id) == Some(&next) {
            return false;
        }
        self.asset_import_diagnostics.insert(asset.id.clone(), next);
        true
    }

    pub(crate) fn sync_compiled_asset_diagnostics(
        &mut self,
        manifest: &ImportManifest,
        emitted: &[CompiledAssetDiagnostic],
    ) -> bool {
        let mut changed = false;
        let root_by_id: HashMap<String, CompiledAssetDiagnostic> =
            acacia_import::root_compiled_asset_diagnostics(manifest)
                .into_iter()
                .map(|diagnostic| (diagnostic.asset_id.to_string(), diagnostic))
                .collect();

        let to_clear: Vec<String> = manifest
            .compiled_outputs()
            .map(|compiled| compiled.asset_id.to_string())
            .filter(|id| !root_by_id.contains_key(id))
            .collect();
        changed |= self.clear_asset_import_diagnostics(to_clear.iter().map(String::as_str));

        let mut attached_ids = HashSet::new();
        for (asset_id, diagnostic) in &root_by_id {
            if let Some(asset) = self
                .assets
                .iter()
                .find(|asset| asset.id == *asset_id || asset.path == diagnostic.source_path)
                .cloned()
            {
                changed |= self.set_compiled_asset_diagnostic(&asset, diagnostic);
                attached_ids.insert(diagnostic.asset_id);
            }
        }
        for diagnostic in emitted {
            if !attached_ids.contains(&diagnostic.asset_id) {
                let message = if diagnostic.message.contains(&diagnostic.source_path) {
                    diagnostic.message.clone()
                } else {
                    format!("{}: {}", diagnostic.source_path, diagnostic.message)
                };
                self.push_console_entry(ConsoleEntry::error(message, "assets"));
                changed = true;
            }
        }
        changed
    }

    pub(crate) fn clear_asset_import_diagnostics<'a>(&mut self, asset_ids: impl IntoIterator<Item = &'a str>) -> bool {
        let before = self.asset_import_diagnostics.len();
        for asset_id in asset_ids {
            self.asset_import_diagnostics.remove(asset_id);
        }
        self.asset_import_diagnostics.len() != before
    }

    pub(crate) fn clear_asset_import_diagnostics_for_outcomes(&mut self, outcomes: &[ImportOutcome]) -> bool {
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
                std::iter::once(outcome.asset_id).chain(outcome.artifacts.iter().map(|artifact| artifact.asset_id))
            })
            .map(|asset_id| asset_id.to_string())
            .collect::<BTreeSet<_>>();
        self.clear_asset_import_diagnostics(asset_ids.iter().map(String::as_str))
    }

    pub(crate) fn clear_asset_import_diagnostics_for_paths(&mut self, source_paths: &[String]) -> bool {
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
#[path = "../tests/state/import_diagnostics/mod.rs"]
mod tests;
